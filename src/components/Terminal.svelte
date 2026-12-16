<script lang="ts">
  import { onMount, onDestroy, createEventDispatcher } from "svelte";
  import { invoke, Channel } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { open as openUrl } from "@tauri-apps/plugin-shell";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { WebglAddon } from "@xterm/addon-webgl";
  import { CanvasAddon } from "@xterm/addon-canvas";
  import { SearchAddon } from "@xterm/addon-search";
  import { WebLinksAddon } from "@xterm/addon-web-links";
  import { Unicode11Addon } from "@xterm/addon-unicode11";
  import "@xterm/xterm/css/xterm.css";
  import { get } from "svelte/store";
  import { settings, activeScheme, activeKeybinds, t, DEFAULTS, toPx, type Settings } from "../lib/settings";
  import { toXtermTheme } from "../lib/themes";
  import { formatCombo, matchAction } from "../lib/keybinds";
  import { advice, chooseRenderer, detectVm, rendererInUse, scheduleBenchmark, type RendererKind } from "../lib/gpu";
  import { showToast } from "../lib/toast";
  import { Kitty, type Command } from "../lib/kitty";

  /** Directory the shell starts in. */
  export let cwd: string | null = null;
  /** Command to run instead of the shell (`soplos-terminal -e htop`). */
  export let run: string[] | null = null;
  /** The tab holding this pane is the one shown. */
  export let visible = false;
  /** This pane has the keyboard. */
  export let focused = false;

  const dispatch = createEventDispatcher<{ title: string; exit: void; cwd: string; ready: { cellW: number; cellH: number } }>();

  let host: HTMLDivElement;
  let term: Terminal;
  let fit: FitAddon;
  let search: SearchAddon;
  let searchBox: HTMLInputElement;
  let searching = false;
  let query = "";
  let notFound = false;
  let menu: { x: number; y: number } | null = null;
  /** The last text selected here: the middle button pastes it, as the primary selection does elsewhere. */
  let lastSelection = "";
  let lastAutoCopied = "";
  let copyTimer: number | undefined;
  /** A command run with -e has ended and the pane waits for Enter, so its output can be read. */
  let held = false;
  let id = 0;
  let oscTitle = "";
  let closed = false;
  let unlistenExit: UnlistenFn | undefined;
  let observer: ResizeObserver | undefined;
  let infoTimer: number | undefined;
  let frame = 0;
  let current: Settings;
  let renderAddon: { dispose(): void } | undefined;
  let renderChoice = "";
  let foundGpu: "unknown" | RendererKind = "unknown";
  const unsubscribeAdvice = advice.subscribe((value) => {
    const changed = value !== foundGpu;
    foundGpu = value;
    // The speed test finished after the terminal opened: switch only if it says so.
    if (changed && term && current?.renderer === "auto") useRenderer();
  });
  let kitty: Kitty | undefined;
  // What arrives from the shell, kept in order: text and graphics commands.
  type Frame = { text: Uint8Array } | { cmd: Command; pixels: Uint8Array };
  const inbox: Frame[] = [];
  let pumping = false;

  const unsubscribe = settings.subscribe((value) => {
    const prevPadding = current?.padding;
    current = value;
    if (!term) return;
    term.options.fontSize = toPx(value.fontSize);
    term.options.fontFamily = value.fontFamily;
    term.options.cursorStyle = value.cursor;
    term.options.cursorBlink = value.cursorBlink;
    term.options.scrollback = value.scrollback;
    if (value.renderer !== renderChoice) useRenderer();
    if (prevPadding !== value.padding || true) refit();
  });

  const unsubscribeScheme = activeScheme.subscribe((scheme) => {
    if (!term) return;
    term.options.theme = toXtermTheme(scheme);
  });

  /** Draw with WebGL where the machine has a GPU, with a 2D canvas where it has not. */
  function useRenderer(force?: RendererKind) {
    renderAddon?.dispose();
    renderAddon = undefined;
    renderChoice = current.renderer;
    let kind = force ?? chooseRenderer(current.renderer, foundGpu);
    if (kind === "webgl") {
      try {
        const webgl = new WebglAddon();
        // A GPU that fails later (driver reset, no memory) must not leave a blank terminal.
        webgl.onContextLoss(() => useRenderer("canvas"));
        term.loadAddon(webgl);
        renderAddon = webgl;
      } catch {
        kind = "canvas";
      }
    }
    if (kind === "canvas") {
      try {
        const canvas = new CanvasAddon();
        term.loadAddon(canvas);
        renderAddon = canvas;
      } catch {
        // Neither: the DOM renderer is slow but always works.
      }
    }
    rendererInUse.set(kind);
  }

  /**
   * Write the output of the shell. A graphics command waits until the text before it
   * has been parsed, because the image goes where the cursor is by then.
   */
  async function pump() {
    if (pumping) return;
    pumping = true;
    while (inbox.length && !closed) {
      const frame = inbox.shift()!;
      if ("text" in frame) {
        term.write(frame.text);
      } else {
        await new Promise<void>((done) => term.write("", done));
        kitty?.handle(frame.cmd, frame.pixels);
      }
    }
    pumping = false;
  }

  function receive(data: ArrayBuffer | number[]) {
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : Uint8Array.from(data);
    if (bytes[0] === 0) {
      inbox.push({ text: bytes.subarray(1) });
    } else {
      const length = new DataView(bytes.buffer, bytes.byteOffset).getUint32(1);
      const header = new TextDecoder().decode(bytes.subarray(5, 5 + length));
      inbox.push({ cmd: JSON.parse(header) as Command, pixels: bytes.subarray(5 + length) });
    }
    void pump();
  }

  function refit() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      if (!visible || !host || host.clientWidth < 10 || host.clientHeight < 10) return;
      try {
        fit.fit();
      } catch {
        // Not laid out yet.
      }
    });
  }

  export function focus() {
    term?.focus();
  }

  export async function copy() {
    const text = term?.getSelection();
    if (!text) return;
    await writeClipboard(text);
    showToast(get(t).copiedToast);
  }

  /**
   * Put text on the CLIPBOARD selection. The webview's own clipboard goes through GDK, which
   * is the Wayland client that has the keyboard focus, so the compositor accepts it. The
   * native plugin (data-control / X11 through Xwayland) is the fallback: on a VM it can lose
   * the selection to the guest agent that watches the clipboard.
   */
  async function writeClipboard(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Not allowed without a user gesture, or not available: try the next way.
    }
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.style.cssText = "position:fixed;opacity:0;pointer-events:none";
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      term?.focus();
      if (ok) return;
    } catch {
      // Fall through to the plugin.
    }
    await writeText(text);
  }

  export async function paste() {
    const text = await readText();
    if (text) term.paste(text);
  }

  export function zoom(delta: number) {
    const size = Math.min(40, Math.max(6, current.fontSize + delta));
    settings.update((s) => ({ ...s, fontSize: size }));
  }

  export function resetZoom() {
    settings.update((s) => ({ ...s, fontSize: DEFAULTS.fontSize }));
  }

  /** Type text at the prompt as if pasted (a file dropped on the window). */
  export function insert(text: string) {
    term?.paste(text);
  }

  /** Select everything up to the last line with text, not the empty rows below the prompt. */
  export function selectAll() {
    if (!term) return;
    const buffer = term.buffer.active;
    let last = buffer.length - 1;
    while (last >= 0 && !(buffer.getLine(last)?.translateToString(true).trim())) last--;
    if (last < 0) term.clearSelection();
    else term.selectLines(0, last);
  }

  /** Is a program (not the shell) running here? Closing would end it. */
  export async function busy(): Promise<boolean> {
    if (!id || held) return false;
    const info = await invoke<{ busy: boolean } | null>("pty_info", { id }).catch(() => null);
    return !!info?.busy;
  }

  export function openSearch() {
    searching = true;
    menu = null;
    requestAnimationFrame(() => {
      searchBox?.focus();
      searchBox?.select();
    });
  }

  function closeSearch() {
    searching = false;
    search?.clearDecorations();
    term?.focus();
  }

  function find(forward: boolean) {
    if (!query) {
      notFound = false;
      search.clearDecorations();
      return;
    }
    const options = { caseSensitive: false, decorations: { matchOverviewRuler: "#ff7d2e", activeMatchColorOverviewRuler: "#ff7d2e", matchBackground: "#ff7d2e44", activeMatchBackground: "#ff7d2e99" } };
    notFound = !(forward ? search.findNext(query, options) : search.findPrevious(query, options));
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeSearch();
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      find(!e.shiftKey);
    }
  }

  function openMenu(e: MouseEvent) {
    e.preventDefault();
    menu = { x: Math.min(e.clientX, window.innerWidth - 180), y: Math.min(e.clientY, window.innerHeight - 140) };
  }

  async function menuDo(action: "copy" | "paste" | "all" | "find" | "clear") {
    menu = null;
    if (action === "copy") await copy();
    else if (action === "paste") await paste();
    else if (action === "all") selectAll();
    else if (action === "clear") clear();
    else openSearch();
    if (action !== "find") term?.focus();
  }

  function middleClick(e: MouseEvent) {
    if (e.button !== 1 || !lastSelection) return;
    e.preventDefault();
    term.paste(lastSelection);
  }

  export function clear() {
    term?.clear();
  }

  // A canvas that was hidden may come back blank: draw every row again.
  $: if (visible && term) {
    refit();
    requestAnimationFrame(() => term?.refresh(0, term.rows - 1));
  }
  // Wait for the pane to be shown: an element that is still hidden cannot take the keyboard.
  $: if (visible && focused && term) requestAnimationFrame(() => term?.focus());

  onMount(async () => {
    await detectVm();
    term = new Terminal({
      allowTransparency: true,
      allowProposedApi: true,
      fontSize: toPx(current.fontSize),
      fontFamily: current.fontFamily,
      cursorStyle: current.cursor,
      cursorBlink: current.cursorBlink,
      scrollback: current.scrollback,
      theme: toXtermTheme(get(activeScheme)),
      macOptionIsMeta: true,
      // Programs ask the size of the window in cells and pixels (CSI 14/16/18 t)
      // to scale an image; without an answer fastfetch prints "PNG" instead of its logo.
      windowOptions: { getWinSizePixels: true, getCellSizePixels: true, getWinSizeChars: true },
      drawBoldTextInBrightColors: false,
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    search = new SearchAddon();
    term.loadAddon(search);
    term.loadAddon(new WebLinksAddon((_e, uri) => void openUrl(uri).catch(() => {})));
    const unicode = new Unicode11Addon();
    term.loadAddon(unicode);
    term.unicode.activeVersion = "11";

    term.open(host);
    useRenderer();
    // Fonts are loaded lazily: a cell measured with the fallback font leaves the glyphs off the
    // grid once the real one arrives. Measure again when they are ready.
    void document.fonts?.ready.then(() => {
      if (!term) return;
      const family = current.fontFamily;
      term.options.fontFamily = family + ", monospace";
      term.options.fontFamily = family;
      refit();
    });
    scheduleBenchmark();
    kitty = new Kitty(term);
    fit.fit();
    const screen = term.element?.querySelector(".xterm-screen") as HTMLElement | null;
    if (screen && term.cols > 0 && term.rows > 0) {
      dispatch("ready", { cellW: screen.clientWidth / term.cols, cellH: screen.clientHeight / term.rows });
    }

    term.attachCustomKeyEventHandler((e) => {
      // Shortcuts of the app are handled in App.svelte; keep them out of the shell.
      if (matchAction(e, get(activeKeybinds)) !== null) return false;
      return true;
    });

    term.onData((data) => {
      if (held) {
        // The command has ended: Enter closes the pane, the rest is ignored.
        if (data.includes("\r")) dispatch("exit");
        return;
      }
      void invoke("pty_write", { id, data }).catch(() => {});
    });
    term.onBinary((data) => void invoke("pty_write", { id, data }).catch(() => {}));
    term.onResize(({ cols, rows }) => void invoke("pty_resize", { id, cols, rows }).catch(() => {}));
    term.onTitleChange((title) => {
      oscTitle = title;
      dispatch("title", title);
    });
    term.onSelectionChange(() => {
      if (!term.hasSelection()) {
        clearTimeout(copyTimer);
        lastAutoCopied = "";
        return;
      }
      const sel = term.getSelection();
      lastSelection = sel;
      if (current.copyOnSelect && sel && sel !== lastAutoCopied) {
        clearTimeout(copyTimer);
        copyTimer = window.setTimeout(() => {
          if (term.hasSelection()) {
            const currentSel = term.getSelection();
            if (currentSel && currentSel !== lastAutoCopied) {
              lastAutoCopied = currentSel;
              void copy();
            }
          }
        }, 180);
      }
    });

    const channel = new Channel<ArrayBuffer | number[]>();
    channel.onmessage = receive;

    try {
      id = await invoke<number>("pty_open", {
        onData: channel,
        cols: term.cols,
        rows: term.rows,
        cwd,
        shell: current.shell || null,
        run,
      });
    } catch (e) {
      term.write(`\r\n\x1b[31mCould not start the shell: ${e}\x1b[0m\r\n`);
      return;
    }

    unlistenExit = await listen<number>("pty-exit", (event) => {
      if (event.payload !== id || closed) return;
      if (run && !held) {
        held = true;
        term.write(`\r\n\x1b[2m[${get(t).processFinished}]\x1b[0m\r\n`);
        term.focus();
      } else {
        dispatch("exit");
      }
    });

    observer = new ResizeObserver(refit);
    observer.observe(host);

    // The title of the tab follows the program in the foreground, unless the
    // program sets one itself.
    const poll = async () => {
      const info = await invoke<{ process: string | null; cwd: string | null } | null>("pty_info", { id }).catch(() => null);
      if (!info) return;
      if (!oscTitle && info.process) dispatch("title", info.process);
      if (info.cwd) dispatch("cwd", info.cwd);
    };
    void poll();
    infoTimer = window.setInterval(poll, 1500);

    if (visible && focused) term.focus();
  });

  onDestroy(() => {
    closed = true;
    unsubscribe();
    unsubscribeScheme();
    unsubscribeAdvice();
    unlistenExit?.();
    observer?.disconnect();
    clearInterval(infoTimer);
    clearTimeout(copyTimer);
    cancelAnimationFrame(frame);
    if (id) void invoke("pty_close", { id });
    renderAddon = undefined;
    kitty?.dispose();
    term?.dispose();
  });
</script>

<div class="absolute inset-0" class:hidden={!visible} on:contextmenu={openMenu} on:auxclick={middleClick} role="presentation">
  <div bind:this={host} class="term-host" style="inset:{$settings.padding}px"></div>
</div>

{#if searching && visible}
  <div class="absolute right-4 top-2 z-10 flex items-center gap-1 rounded-lg border border-border bg-panel px-2 py-1 shadow-lg">
    <input
      bind:this={searchBox}
      bind:value={query}
      on:input={() => find(true)}
      on:keydown={onSearchKey}
      class="w-44 bg-transparent text-[12px] text-text-bright outline-none placeholder:text-text-muted {notFound ? 'text-danger' : ''}"
      placeholder={$t.findPlaceholder}
      spellcheck="false"
    />
    <button class="px-1 text-[12px] text-text-muted hover:text-text-bright" title={$t.prevMatch} on:click={() => find(false)}>↑</button>
    <button class="px-1 text-[12px] text-text-muted hover:text-text-bright" title={$t.nextMatch} on:click={() => find(true)}>↓</button>
    <button class="px-1 text-[12px] text-text-muted hover:text-text-bright" title={$t.closeSearch} on:click={closeSearch}>✕</button>
  </div>
{/if}

{#if menu}
  <div class="fixed inset-0 z-[60]" on:pointerdown={() => (menu = null)} on:contextmenu|preventDefault={() => (menu = null)} role="presentation"></div>
  <div class="fixed z-[61] w-52 overflow-hidden rounded-lg border border-border bg-panel py-1 text-[12px] text-text shadow-xl" style="left:{menu.x}px;top:{menu.y}px" role="menu">
    <button class="flex w-full items-center justify-between px-3 py-1.5 text-left hover:bg-primary/15" on:click={() => menuDo("copy")}>{$t.copy} <span class="text-text-muted">{formatCombo($activeKeybinds.copy)}</span></button>
    <button class="flex w-full items-center justify-between px-3 py-1.5 text-left hover:bg-primary/15" on:click={() => menuDo("paste")}>{$t.paste} <span class="text-text-muted">{formatCombo($activeKeybinds.paste)}</span></button>
    <button class="flex w-full items-center justify-between px-3 py-1.5 text-left hover:bg-primary/15" on:click={() => menuDo("all")}>{$t.selectAll} <span class="text-text-muted">{formatCombo($activeKeybinds.select_all)}</span></button>
    <button class="flex w-full items-center justify-between px-3 py-1.5 text-left hover:bg-primary/15" on:click={() => menuDo("find")}>{$t.find} <span class="text-text-muted">{formatCombo($activeKeybinds.find)}</span></button>
    <button class="flex w-full items-center justify-between px-3 py-1.5 text-left hover:bg-primary/15" on:click={() => menuDo("clear")}>{$t.clear} <span class="text-text-muted">{formatCombo($activeKeybinds.clear_screen)}</span></button>
  </div>
{/if}

<style>
  .term-host {
    position: absolute;
    inset: 6px;
  }
  .hidden {
    visibility: hidden;
    pointer-events: none;
  }
  .term-host :global(.xterm),
  .term-host :global(.xterm-viewport) {
    background-color: transparent !important;
  }
  .term-host :global(.xterm-viewport) {
    scrollbar-width: thin;
    scrollbar-color: rgb(var(--color-border)) transparent;
  }
</style>
