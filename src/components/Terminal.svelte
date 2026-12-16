<script lang="ts">
  import { onMount, onDestroy, createEventDispatcher } from "svelte";
  import { invoke, Channel } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { open as openUrl } from "@tauri-apps/plugin-shell";
  import { get } from "svelte/store";
  import { settings, activeScheme, activeKeybinds, t, DEFAULTS, toPx, type Settings } from "../lib/settings";
  import { formatCombo, matchAction } from "../lib/keybinds";
  import { advice, chooseRenderer, rendererInUse, scheduleBenchmark, type RendererKind } from "../lib/gpu";
  import { showToast } from "../lib/toast";
  import { TermView, type ImageCommand } from "../lib/term/view";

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
  let view: TermView;
  let searchBox: HTMLInputElement;
  /** The shell could not be started: shown instead of the screen. */
  let startError = "";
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
  let renderChoice = "";
  let foundGpu: "unknown" | RendererKind = "unknown";
  const unsubscribeAdvice = advice.subscribe((value) => {
    const changed = value !== foundGpu;
    foundGpu = value;
    // The speed test finished after the terminal opened: switch only if it says so.
    if (changed && view && current?.renderer === "auto") useRenderer();
  });

  const unsubscribe = settings.subscribe((value) => {
    current = value;
    if (!view) return;
    view.setOptions({ fontSize: toPx(value.fontSize), fontFamily: value.fontFamily, cursorStyle: value.cursor, cursorBlink: value.cursorBlink });
    if (value.renderer !== renderChoice) useRenderer();
    refit();
  });

  const unsubscribeScheme = activeScheme.subscribe((scheme) => {
    view?.setOptions({ scheme });
  });

  /** Draw with WebGL where the machine has a GPU, with a 2D canvas where it has not. */
  function useRenderer() {
    renderChoice = current.renderer;
    view.setOptions({ backend: chooseRenderer(current.renderer, foundGpu) });
    rendererInUse.set(view.rendererInUse);
  }

  /**
   * What the backend sends, in order: `[1]` an image command, `[2]` the lines of the screen
   * that changed.
   */
  function receive(data: ArrayBuffer | number[]) {
    if (closed) return;
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : Uint8Array.from(data);
    if (bytes[0] === 2) {
      view.update(new DataView(bytes.buffer, bytes.byteOffset + 1, bytes.byteLength - 1));
    } else if (bytes[0] === 1) {
      const length = new DataView(bytes.buffer, bytes.byteOffset).getUint32(1);
      const header = new TextDecoder().decode(bytes.subarray(5, 5 + length));
      view.image(JSON.parse(header) as ImageCommand, bytes.subarray(5 + length));
    }
  }

  function refit() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      if (!visible || !host || host.clientWidth < 10 || host.clientHeight < 10) return;
      view?.fit();
    });
  }

  export function focus() {
    view?.focus();
  }

  export async function copy() {
    const text = view?.getSelection();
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
      view?.focus();
      if (ok) return;
    } catch {
      // Fall through to the plugin.
    }
    await writeText(text);
  }

  export async function paste() {
    const text = await readText();
    if (text) view?.paste(text);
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
    view?.paste(text);
  }

  /** Select everything up to the last character with text, not the empty trailing columns or rows. */
  export function selectAll() {
    view?.selectAll();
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
    view?.clearSearch();
    view?.focus();
  }

  function find(forward: boolean) {
    if (!query) {
      notFound = false;
      view.clearSearch();
      return;
    }
    notFound = !view.find(query, forward);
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
    if (action !== "find") view?.focus();
  }

  function middleClick(e: MouseEvent) {
    if (e.button !== 1 || !lastSelection) return;
    e.preventDefault();
    view?.paste(lastSelection);
  }

  /** Clear the screen and the history, keeping the prompt line. */
  export function clear() {
    if (id) void invoke("pty_clear", { id }).catch(() => {});
  }

  // A canvas that was hidden may come back blank: draw every row again.
  $: if (visible && view) {
    refit();
    requestAnimationFrame(() => view?.refresh());
  }
  // Wait for the pane to be shown: an element that is still hidden cannot take the keyboard.
  $: if (visible && focused && view) requestAnimationFrame(() => view?.focus());

  onMount(async () => {
    view = new TermView(host, {
      fontSize: toPx(current.fontSize),
      fontFamily: current.fontFamily,
      cursorStyle: current.cursor,
      cursorBlink: current.cursorBlink,
      scheme: get(activeScheme),
      backend: chooseRenderer(current.renderer, foundGpu),
    });
    renderChoice = current.renderer;
    rendererInUse.set(view.rendererInUse);
    scheduleBenchmark();
    // The view measures the cell again when the fonts finish loading; the grid follows it.
    void document.fonts?.ready.then(() => refit());
    const cell = view.cellSize();
    dispatch("ready", { cellW: cell.width, cellH: cell.height });

    // Shortcuts of the app are handled in App.svelte; keep them out of the shell.
    view.keyFilter = (e) => matchAction(e, get(activeKeybinds)) !== null;
    view.onData = (data) => {
      if (held) {
        // The command has ended: Enter closes the pane, the rest is ignored.
        if (data.includes("\r")) dispatch("exit");
        return;
      }
      if (id) void invoke("pty_write", { id, data }).catch(() => {});
    };
    view.onResize = (cols, rows, cellW, cellH) => {
      if (id) void invoke("pty_resize", { id, cols, rows, cellW, cellH }).catch(() => {});
    };
    view.onTitle = (title) => {
      oscTitle = title;
      if (title) dispatch("title", title);
    };
    view.onOpenLink = (url) => void openUrl(url).catch(() => {});
    view.onRendererFallback = (reason) => {
      console.error("soplos-terminal: GPU renderer failed:", reason);
      rendererInUse.set(view.rendererInUse);
    };
    view.onSelectionChange = () => {
      if (!view.hasSelection()) {
        clearTimeout(copyTimer);
        lastAutoCopied = "";
        return;
      }
      const sel = view.getSelection();
      lastSelection = sel;
      if (current.copyOnSelect && sel && sel !== lastAutoCopied) {
        clearTimeout(copyTimer);
        copyTimer = window.setTimeout(() => {
          const currentSel = view.getSelection();
          if (currentSel && currentSel !== lastAutoCopied) {
            lastAutoCopied = currentSel;
            void copy();
          }
        }, 180);
      }
    };

    const channel = new Channel<ArrayBuffer | number[]>();
    channel.onmessage = receive;

    try {
      const px = window.devicePixelRatio || 1;
      id = await invoke<number>("pty_open", {
        onData: channel,
        cols: view.cols || 80,
        rows: view.rows || 24,
        cwd,
        shell: current.shell || null,
        run,
        emulate: true,
        scrollback: current.scrollback,
        cellW: Math.round(cell.width * px),
        cellH: Math.round(cell.height * px),
      });
      // The window may have changed size while the shell was starting (a tiling compositor
      // such as Sway sizes it right after it opens): those resizes had no shell to go to, so
      // the shell gets the size it really has now.
      view.fit();
      void invoke("pty_resize", { id, cols: view.cols, rows: view.rows, cellW: Math.round(cell.width * px), cellH: Math.round(cell.height * px) }).catch(() => {});
    } catch (e) {
      startError = `Could not start the shell: ${e}`;
      return;
    }

    unlistenExit = await listen<number>("pty-exit", (event) => {
      if (event.payload !== id || closed) return;
      if (run && !held) {
        held = true;
        void invoke("pty_print", { id, text: `\r\n\x1b[2m[${get(t).processFinished}]\x1b[0m\r\n` }).catch(() => {});
        view.focus();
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

    if (visible && focused) view.focus();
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
    view?.dispose();
  });
</script>

<div class="absolute inset-0" class:hidden={!visible} on:contextmenu={openMenu} on:auxclick={middleClick} role="presentation">
  <div bind:this={host} class="term-host" style="inset:{$settings.padding}px"></div>
  {#if startError}
    <div class="absolute left-3 top-2 text-[12px] text-danger">{startError}</div>
  {/if}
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
  .term-host :global(.soplos-term-viewport) {
    scrollbar-width: thin;
    scrollbar-color: rgb(var(--color-border)) transparent;
  }
</style>
