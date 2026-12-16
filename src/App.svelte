<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  // One import per icon: the whole library is almost 9 MB for the browser while developing.
  import Plus from "lucide-svelte/icons/plus";
  import X from "lucide-svelte/icons/x";
  import SettingsIcon from "lucide-svelte/icons/settings";
  import Columns2 from "lucide-svelte/icons/columns-2";
  import Rows2 from "lucide-svelte/icons/rows-2";
  import LayoutGrid from "lucide-svelte/icons/layout-grid";
  import Info from "lucide-svelte/icons/info";
  import Terminal from "./components/Terminal.svelte";
  import WindowControls from "./components/WindowControls.svelte";
  import SettingsPanel from "./components/SettingsPanel.svelte";
  import AboutDialog from "./components/AboutDialog.svelte";
  import { frameless, maximized } from "./lib/window";
  import { toast } from "./lib/toast";
  import { initSettings, settings, activeKeybinds, t } from "./lib/settings";
  import { formatCombo, matchAction } from "./lib/keybinds";
  import { FULL, layout, leaves, neighbor, removeLeaf, splitLeaf, type Leaf, type Node, type Rect, type Split } from "./lib/panes";

  interface Tab {
    id: number;
    root: Node;
    /** Id of the pane that has the keyboard. */
    focus: number;
    /** Name given by the user; empty: the title of the program. */
    name?: string;
  }

  let tabs: Tab[] = [];
  let activeId = 0;
  let nextTab = 1;
  let nextPane = 1;
  let showSettings = false;
  let showAbout = false;
  let area: HTMLElement;
  let overview = false;
  let overviewIndex = 0;
  let W = 0;
  let H = 0;
  const views: Record<number, Terminal> = {};

  $: activeTab = tabs.find((t) => t.id === activeId);
  $: focusedLeaf = activeTab ? leaves(activeTab.root).find((l) => l.id === activeTab!.focus) : undefined;
  $: document.title = focusedLeaf ? `${focusedLeaf.title} — Soplos Terminal` : "Soplos Terminal";

  interface Card {
    x: number;
    y: number;
    w: number;
    h: number;
    /** Scale of the live tab to fit the card. */
    s: number;
  }
  const CARD_TITLE = 24;
  const CARD_GAP = 18;

  /** Where the cards of the overview go: a centred grid, each with the shape of the window. */
  function cardLayout(n: number, W: number, H: number): Card[] {
    if (!n || W < 100 || H < 100) return [];
    const padX = 28;
    const top = 64;
    const bottom = 84;
    const availW = W - padX * 2;
    const availH = H - top - bottom;
    const cols = Math.min(n, W > 760 ? 3 : 2);
    const rows = Math.ceil(n / cols);
    let cw = Math.min(460, (availW - CARD_GAP * (cols - 1)) / cols);
    const ch = (availH - CARD_GAP * (rows - 1)) / rows - CARD_TITLE;
    cw = Math.max(80, Math.min(cw, (ch * W) / H));
    const th = (cw * H) / W;
    const gridW = cols * cw + CARD_GAP * (cols - 1);
    const gridH = rows * (th + CARD_TITLE) + CARD_GAP * (rows - 1);
    const x0 = (W - gridW) / 2;
    const y0 = top + (availH - gridH) / 2;
    return Array.from({ length: n }, (_, i) => {
      const c = i % cols;
      const r = Math.floor(i / cols);
      return { x: x0 + c * (cw + CARD_GAP), y: y0 + r * (th + CARD_TITLE + CARD_GAP) + CARD_TITLE, w: cw, h: th, s: cw / W };
    });
  }

  $: cards = overview ? cardLayout(tabs.length, W, H) : [];

  function openOverview() {
    overview = true;
    overviewIndex = Math.max(0, tabs.findIndex((t) => t.id === activeId));
    // The keyboard must not stay in a shell behind the cards.
    (document.activeElement as HTMLElement | null)?.blur();
  }

  function closeOverview() {
    if (!overview) return;
    overview = false;
    void tick().then(() => activeTab && views[activeTab.focus]?.focus());
  }

  function toggleOverview() {
    if (overview) closeOverview();
    else openOverview();
  }

  function pick(id: number) {
    activeId = id;
    closeOverview();
  }

  async function newTabFromOverview() {
    overview = false;
    await newTab();
  }

  function tabTitle(tab: Tab): string {
    if (tab.name) return tab.name;
    return (leaves(tab.root).find((l) => l.id === tab.focus) ?? leaves(tab.root)[0]).title;
  }

  /** What to ask before closing something that has a program running. */
  let confirm: { text: string; run: () => void } | null = null;
  let renaming: number | null = null;
  let renameText = "";

  async function anyBusy(ids: number[]): Promise<boolean> {
    const answers = await Promise.all(ids.map((i) => views[i]?.busy() ?? false));
    return answers.some(Boolean);
  }

  async function askCloseTab(id: number) {
    const tab = tabs.find((t) => t.id === id);
    if (!tab) return;
    if ($settings.confirmCloseRunning && (await anyBusy(leaves(tab.root).map((l) => l.id)))) {
      confirm = { text: $t.confirmCloseTab, run: () => closeTab(id) };
    } else closeTab(id);
  }

  async function askClosePane(tabId: number, paneId: number) {
    if ($settings.confirmCloseRunning && (await anyBusy([paneId]))) {
      confirm = { text: $t.confirmClosePane, run: () => closePane(tabId, paneId) };
    } else closePane(tabId, paneId);
  }

  function answer(yes: boolean) {
    const pending = confirm;
    confirm = null;
    if (yes) pending?.run();
    else void tick().then(() => activeTab && views[activeTab.focus]?.focus());
  }

  function startRename(tab: Tab) {
    renaming = tab.id;
    renameText = tabTitle(tab);
  }

  function finishRename(save: boolean) {
    const tab = tabs.find((t) => t.id === renaming);
    renaming = null;
    if (tab && save) {
      tab.name = renameText.trim() || undefined;
      tabs = tabs;
    }
    void tick().then(() => activeTab && views[activeTab.focus]?.focus());
  }

  /** Move the active tab one place; the order of the tab bar changes with it. */
  function moveTab(step: number) {
    const i = tabs.findIndex((t) => t.id === activeId);
    const j = i + step;
    if (i < 0 || j < 0 || j >= tabs.length) return;
    const next = [...tabs];
    [next[i], next[j]] = [next[j], next[i]];
    tabs = next;
  }

  function leaf(start: string | null): Leaf {
    return { kind: "leaf", id: nextPane++, start, cwd: start, title: "shell" };
  }

  async function newTab(inherit = true) {
    const start = inherit && focusedLeaf?.cwd ? focusedLeaf.cwd : await invoke<string | null>("home_dir");
    const root = leaf(start);
    // `soplos-terminal -e COMMAND`: the first tab runs it instead of the shell.
    if (!inherit) root.run = await invoke<string[] | null>("startup_command");
    tabs = [...tabs, { id: nextTab++, root, focus: root.id }];
    activeId = tabs[tabs.length - 1].id;
  }

  function closeTab(id: number) {
    const index = tabs.findIndex((t) => t.id === id);
    if (index < 0) return;
    for (const l of leaves(tabs[index].root)) delete views[l.id];
    tabs = tabs.filter((t) => t.id !== id);
    if (tabs.length === 0) {
      void getCurrentWindow().close();
      return;
    }
    if (activeId === id) {
      activeId = tabs[Math.min(index, tabs.length - 1)].id;
      // The tab that comes back must have the keyboard without a click.
      void tick().then(() => requestAnimationFrame(() => activeTab && views[activeTab.focus]?.focus()));
    }
  }

  /** Split the focused pane; the new shell starts where the old one is. */
  function split(dir: "row" | "col") {
    const tab = activeTab;
    if (!tab || !focusedLeaf) return;
    const fresh = leaf(focusedLeaf.cwd ?? focusedLeaf.start);
    tab.root = splitLeaf(tab.root, focusedLeaf.id, dir, fresh);
    tab.focus = fresh.id;
    tabs = tabs;
  }

  /** Close one pane; the last pane of a tab closes the tab. */
  function closePane(tabId: number, paneId: number) {
    const tab = tabs.find((t) => t.id === tabId);
    if (!tab) return;
    const rest = removeLeaf(tab.root, paneId);
    if (!rest) return closeTab(tabId);
    const order = leaves(tab.root);
    delete views[paneId];
    tab.root = rest;
    if (tab.focus === paneId) {
      const i = order.findIndex((l) => l.id === paneId);
      const left = leaves(rest);
      tab.focus = (left.find((l) => l.id === order[i + 1]?.id) ?? left.find((l) => l.id === order[i - 1]?.id) ?? left[0]).id;
    }
    tabs = tabs;
    void tick().then(() => views[tab.focus]?.focus());
  }

  function focusPane(tab: Tab, id: number) {
    if (tab.focus === id) return;
    tab.focus = id;
    tabs = tabs;
  }

  function move(dx: number, dy: number) {
    const tab = activeTab;
    if (!tab) return;
    const next = neighbor(layout(tab.root).panes, tab.focus, dx, dy);
    if (next !== null) {
      tab.focus = next;
      tabs = tabs;
    }
  }

  function cycle(step: number) {
    if (tabs.length < 2) return;
    const index = tabs.findIndex((t) => t.id === activeId);
    activeId = tabs[(index + step + tabs.length) % tabs.length].id;
  }

  function select(id: number) {
    activeId = id;
    void tick().then(() => activeTab && views[activeTab.focus]?.focus());
  }

  let sizedOnce = false;

  async function applyInitialSize(cellW: number, cellH: number) {
    if (sizedOnce) return;
    sizedOnce = true;
    try {
      const win = getCurrentWindow();
      if ((await win.isMaximized()) || (await win.isFullscreen())) return;
      const w = Math.max(360, Math.round($settings.columns * cellW + $settings.padding * 2 + 2));
      const h = Math.max(240, Math.round($settings.rows * cellH + $settings.padding * 2 + 36));
      await win.setSize(new LogicalSize(w, h));
    } catch {
      // Not inside Tauri or resize unsupported.
    }
  }

  function onKey(e: KeyboardEvent) {
    const key = e.key;
    if (confirm) {
      if (key === "Escape") return stop(e, () => answer(false));
      if (key === "Enter") return stop(e, () => answer(true));
      return;
    }
    if (showSettings) return;
    if (showAbout) {
      if (key === "Escape") return stop(e, () => closeAbout());
      return;
    }
    if (overview) {
      if (key === "Escape") return stop(e, closeOverview);
      if (key === "Enter" || key === " ") {
        const target = tabs[overviewIndex];
        if (target) return stop(e, () => pick(target.id));
        return;
      }
      if (!e.ctrlKey && !e.altKey && !e.metaKey) {
        const cols = Math.min(tabs.length, W > 760 ? 3 : 2);
        if (key === "ArrowRight" || (key === "Tab" && !e.shiftKey)) {
          return stop(e, () => (overviewIndex = (overviewIndex + 1) % tabs.length));
        }
        if (key === "ArrowLeft" || (key === "Tab" && e.shiftKey)) {
          return stop(e, () => (overviewIndex = (overviewIndex - 1 + tabs.length) % tabs.length));
        }
        if (key === "ArrowDown") {
          return stop(e, () => (overviewIndex = Math.min(tabs.length - 1, overviewIndex + cols)));
        }
        if (key === "ArrowUp") {
          return stop(e, () => (overviewIndex = Math.max(0, overviewIndex - cols)));
        }
        if (/^[1-9]$/.test(key)) {
          const tab = tabs[Number(key) - 1];
          if (tab) return stop(e, () => pick(tab.id));
        }
      }
    }
    const view = activeTab ? views[activeTab.focus] : undefined;
    const action = matchAction(e, $activeKeybinds);
    if (action) {
      if (action === "toggle_fullscreen") return stop(e, toggleFullscreen);
      if (action === "open_settings") return stop(e, () => (showSettings = !showSettings));
      if (action === "open_about") return stop(e, () => (showAbout = !showAbout));
      if (action === "new_tab") return stop(e, () => newTab());
      if (action === "new_window") return stop(e, () => invoke("new_window", { cwd: focusedLeaf?.cwd ?? null }));
      if (action === "find") return stop(e, () => view?.openSearch());
      if (action === "move_tab_left") return stop(e, () => moveTab(-1));
      if (action === "move_tab_right") return stop(e, () => moveTab(1));
      if (action === "toggle_tab_overview") return stop(e, toggleOverview);
      if (action === "split_right") return stop(e, () => split("row"));
      if (action === "split_down") return stop(e, () => split("col"));
      if (action === "close_pane") return stop(e, () => activeTab && askClosePane(activeTab.id, activeTab.focus));
      if (action === "select_all") return stop(e, () => view?.selectAll());
      if (action === "copy") return stop(e, () => view?.copy());
      if (action === "paste") return stop(e, () => view?.paste());
      if (action === "clear_screen") return stop(e, () => view?.clear());
      if (action === "prev_tab") return stop(e, () => cycle(-1));
      if (action === "next_tab") return stop(e, () => cycle(1));
      if (action === "focus_left") return stop(e, () => move(-1, 0));
      if (action === "focus_right") return stop(e, () => move(1, 0));
      if (action === "focus_up") return stop(e, () => move(0, -1));
      if (action === "focus_down") return stop(e, () => move(0, 1));
      if (action === "zoom_in") return stop(e, () => view?.zoom(1));
      if (action === "zoom_out") return stop(e, () => view?.zoom(-1));
      if (action === "zoom_reset") return stop(e, () => view?.resetZoom());
    }
    if (e.altKey && !e.ctrlKey && /^[1-9]$/.test(key)) {
      const tab = tabs[Number(key) - 1];
      if (tab) return stop(e, () => select(tab.id));
    }
  }

  async function toggleFullscreen() {
    const win = getCurrentWindow();
    await win.setFullscreen(!(await win.isFullscreen()));
  }

  /** A path as the shell takes it: in single quotes, so spaces and symbols stay as they are. */
  const quote = (path: string) => `'${path.replace(/'/g, `'\\''`)}'`;

  function closeAbout() {
    showAbout = false;
    void tick().then(() => activeTab && views[activeTab.focus]?.focus());
  }

  /** Give the keyboard back to the shell whenever something else took it. */
  function restoreFocus() {
    if (showSettings || showAbout || overview) return;
    void tick().then(() => {
      const active = document.activeElement as HTMLElement | null;
      const typing = active && (active.tagName === "INPUT" || active.tagName === "SELECT" || active.tagName === "TEXTAREA") && !active.classList.contains("soplos-term-input");
      if (!typing && activeTab) views[activeTab.focus]?.focus();
    });
  }

  function stop(e: KeyboardEvent, action: () => unknown) {
    e.preventDefault();
    e.stopPropagation();
    void action();
  }

  /** Drag the line between two panes. `rect` is the area the split divides. */
  function dragDivider(e: PointerEvent, s: Split, rect: Rect) {
    e.preventDefault();
    const box = area.getBoundingClientRect();
    const row = s.dir === "row";
    const previous = document.body.style.userSelect;
    document.body.style.userSelect = "none";
    const onMove = (ev: PointerEvent) => {
      const at = row ? (ev.clientX - box.left) / box.width : (ev.clientY - box.top) / box.height;
      const from = row ? rect.x : rect.y;
      const size = row ? rect.w : rect.h;
      s.ratio = Math.min(0.9, Math.max(0.1, (at - from) / size));
      tabs = tabs;
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      document.body.style.userSelect = previous;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  const pct = (v: number) => `${(v * 100).toFixed(4)}%`;

  onMount(() => {
    // Capture phase: these keys must not reach the shell.
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("focus", restoreFocus);
    window.addEventListener("pointerup", restoreFocus);
    // Files dragged from the file manager: their paths are typed at the prompt.
    let unlistenDrop: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;
    // Closing the window with a program running asks first.
    void getCurrentWindow()
      .onCloseRequested(async (event) => {
        if ($settings.confirmCloseRunning && (await anyBusy(tabs.flatMap((t) => leaves(t.root).map((l) => l.id))))) {
          event.preventDefault();
          confirm = { text: $t.confirmCloseWindow, run: () => void getCurrentWindow().destroy() };
        }
      })
      .then((un) => (unlistenClose = un));
    void initSettings();
    void invoke<boolean>("open_settings_on_start")
      .then((open) => {
        if (open) showSettings = true;
      })
      .catch(() => {});
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop" || !event.payload.paths.length || overview) return;
        const view = activeTab ? views[activeTab.focus] : undefined;
        view?.insert(event.payload.paths.map(quote).join(" ") + " ");
        void getCurrentWindow().setFocus().catch(() => {});
        view?.focus();
        requestAnimationFrame(() => view?.focus());
        setTimeout(() => view?.focus(), 60);
      })
      .then((un) => (unlistenDrop = un));
    void newTab(false);
    return () => {
      unlistenDrop?.();
      unlistenClose?.();
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("focus", restoreFocus);
      window.removeEventListener("pointerup", restoreFocus);
    };
  });
</script>

<div class="window-bg relative flex h-screen flex-col overflow-hidden {$frameless && !$maximized ? 'window-card' : ''}">
  <header class="flex h-[34px] shrink-0 items-center gap-1 border-b border-border/60 pl-2 pr-1.5" data-tauri-drag-region>
    {#if tabs.length > 1}
    <div class="flex min-w-0 items-center gap-0.5 overflow-x-auto" role="tablist">
      {#each tabs as tab (tab.id)}
        <div
          role="tab"
          tabindex="0"
          aria-selected={tab.id === activeId}
          class="group flex h-[26px] max-w-[190px] min-w-[84px] cursor-default items-center gap-1.5 rounded-md pl-2.5 pr-1 text-[12px] transition-colors
            {tab.id === activeId ? 'bg-primary/15 text-text-bright' : 'text-text-muted hover:bg-surface-2/60 hover:text-text'}"
          on:click={() => select(tab.id)}
          on:keydown={(e) => (e.key === "Enter" || e.key === " ") && select(tab.id)}
          on:auxclick={(e) => e.button === 1 && askCloseTab(tab.id)}
        >
          {#if renaming === tab.id}
            <!-- svelte-ignore a11y-autofocus -->
            <input
              class="min-w-0 flex-1 rounded bg-surface-2 px-1 text-[12px] text-text-bright outline-none"
              bind:value={renameText}
              autofocus
              on:click|stopPropagation
              on:keydown|stopPropagation={(e) => (e.key === "Enter" ? finishRename(true) : e.key === "Escape" && finishRename(false))}
              on:blur={() => renaming === tab.id && finishRename(true)}
            />
          {:else}
            <span class="min-w-0 flex-1 truncate" title="{tabTitle(tab)} ({$t.renameHint})" on:dblclick|stopPropagation={() => startRename(tab)} role="presentation">{tabTitle(tab)}</span>
          {/if}
          <button
            class="grid h-4 w-4 shrink-0 place-items-center rounded opacity-0 transition-opacity hover:bg-danger hover:text-white group-hover:opacity-100 {tab.id === activeId ? 'opacity-70' : ''}"
            title={$t.closeTab}
            aria-label={$t.closeTab}
            on:click|stopPropagation={() => askCloseTab(tab.id)}
          >
            <X size={11} />
          </button>
        </div>
      {/each}
    </div>
    {/if}
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary"
      title="{$t.newTab} ({formatCombo($activeKeybinds.new_tab)})"
      aria-label={$t.newTab}
      on:click={() => newTab()}
    >
      <Plus size={15} />
    </button>
    <div class="flex h-full min-w-0 flex-1 items-center justify-center" data-tauri-drag-region>
      {#if tabs.length === 1}
        <!-- A single tab needs no tab bar: its title, like a window title. -->
        <span class="pointer-events-none max-w-full truncate px-2 text-[12px] text-text-muted">{focusedLeaf?.title ?? ""}</span>
      {/if}
    </div>
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary
        {overview ? 'bg-primary/15 text-primary' : ''}"
      title="{$t.showAllTabs} ({formatCombo($activeKeybinds.toggle_tab_overview)})"
      aria-label={$t.showAllTabs}
      on:click={toggleOverview}
    >
      <LayoutGrid size={14} />
    </button>
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary"
      title="{$t.splitRight} ({formatCombo($activeKeybinds.split_right)})"
      aria-label={$t.splitRight}
      on:click={() => split("row")}
    >
      <Columns2 size={14} />
    </button>
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary"
      title="{$t.splitDown} ({formatCombo($activeKeybinds.split_down)})"
      aria-label={$t.splitDown}
      on:click={() => split("col")}
    >
      <Rows2 size={14} />
    </button>
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary
        {showSettings ? 'bg-primary/15 text-primary' : ''}"
      title={$t.settings}
      aria-label={$t.settings}
      on:click={() => (showSettings = !showSettings)}
    >
      <SettingsIcon size={14} />
    </button>
    <button
      class="grid h-[22px] w-7 shrink-0 place-items-center rounded text-text-muted transition-colors hover:bg-primary/15 hover:text-primary
        {showAbout ? 'bg-primary/15 text-primary' : ''}"
      title={$t.aboutTooltip}
      aria-label={$t.aboutTooltip}
      on:click={() => (showAbout = !showAbout)}
    >
      <Info size={14} />
    </button>
    {#if $frameless}<WindowControls />{/if}
  </header>

  <!--
    Every pane of every tab is a direct child here, placed by percentages, so
    splitting a tab never moves (and so never restarts) a shell that is open.
  -->
  <main class="relative min-h-0 flex-1 overflow-hidden" bind:this={area} bind:clientWidth={W} bind:clientHeight={H}>
    {#if overview}
      <div class="absolute inset-0 z-20 bg-panel" on:click={closeOverview} on:keydown={() => {}} role="presentation"></div>
      <div class="pointer-events-none absolute inset-x-0 top-5 z-30 text-center text-[13px] font-semibold text-text-bright">
        {tabs.length === 1 ? $t.oneTab : $t.nTabs.replace("{n}", String(tabs.length))}
      </div>
    {/if}

    {#each tabs as tab, ti (tab.id)}
      {@const lay = layout(tab.root, FULL)}
      {@const shown = tab.id === activeId}
      {@const live = shown && !overview}
      {@const several = lay.panes.length > 1}
      {@const card = cards[ti]}
      <!--
        Every pane is placed by percentages inside the box of its tab, so
        splitting never moves (and so never restarts) a shell that is open. In the
        overview the box of each tab is only scaled down into its card.
      -->
      <div
        class="pointer-events-none absolute left-0 top-0 h-full w-full overflow-hidden {overview ? 'z-[25] rounded-md' : shown ? '' : 'invisible'}"
        style={overview && card
          ? `transform-origin:0 0;transform:translate(${card.x}px,${card.y}px) scale(${card.s});transition:transform 160ms ease-out`
          : ""}
      >
        {#each lay.panes as { leaf: pane, rect } (pane.id)}
          <div
            class="absolute {live ? 'pointer-events-auto' : ''}"
            style="left:{pct(rect.x)};top:{pct(rect.y)};width:{pct(rect.w)};height:{pct(rect.h)}"
            on:pointerdown|capture={() => focusPane(tab, pane.id)}
            role="presentation"
          >
            <Terminal
              bind:this={views[pane.id]}
              visible={shown || overview}
              focused={live && tab.focus === pane.id}
              cwd={pane.start}
              run={pane.run ?? null}
              on:title={(e) => {
                pane.title = e.detail;
                tabs = tabs;
              }}
              on:cwd={(e) => (pane.cwd = e.detail)}
              on:ready={(e) => void applyInitialSize(e.detail.cellW, e.detail.cellH)}
              on:exit={() => closePane(tab.id, pane.id)}
            />
            {#if live && several && tab.focus === pane.id}
              <div class="pointer-events-none absolute inset-0 border border-primary/50"></div>
            {/if}
          </div>
        {/each}
        {#each lay.dividers as { split: s, rect }}
          {@const row = s.dir === "row"}
          <div
            class="absolute z-[5] {live ? 'pointer-events-auto' : ''} {row ? 'cursor-col-resize' : 'cursor-row-resize'} group/div"
            style={row
              ? `left:calc(${pct(rect.x + rect.w * s.ratio)} - 3px);top:${pct(rect.y)};width:6px;height:${pct(rect.h)}`
              : `left:${pct(rect.x)};top:calc(${pct(rect.y + rect.h * s.ratio)} - 3px);width:${pct(rect.w)};height:6px`}
            on:pointerdown={(e) => dragDivider(e, s, rect)}
            role="separator"
            aria-orientation={row ? "vertical" : "horizontal"}
          >
            <div
              class="absolute bg-border transition-colors group-hover/div:bg-primary {row ? 'left-[2px] top-0 h-full w-px' : 'left-0 top-[2px] h-px w-full'}"
            ></div>
          </div>
        {/each}
      </div>

      {#if overview && card}
        <!-- The frame of the card, over the live (scaled) tab. -->
        <div class="absolute z-30" style="left:{card.x}px;top:{card.y - CARD_TITLE}px;width:{card.w}px;height:{card.h + CARD_TITLE}px">
          <div class="flex items-center justify-between px-1" style="height:{CARD_TITLE}px">
            <span class="min-w-0 truncate text-[11px] {shown ? 'text-text-bright' : 'text-text-muted'}">{tabTitle(tab)}</span>
            <button
              class="grid h-4 w-4 shrink-0 place-items-center rounded text-text-muted hover:bg-danger hover:text-white"
              title={$t.closeTab}
              aria-label={$t.closeTab}
              on:click|stopPropagation={() => askCloseTab(tab.id)}
            >
              <X size={11} />
            </button>
          </div>
          <button
            class="absolute inset-x-0 bottom-0 rounded-md border-2 transition-colors {ti === overviewIndex ? 'border-primary ring-2 ring-primary/40' : shown ? 'border-primary/60' : 'border-border hover:border-primary/60'}"
            style="top:{CARD_TITLE}px"
            aria-label={tabTitle(tab)}
            on:click={() => pick(tab.id)}
          ></button>
        </div>
      {/if}
    {/each}

    {#if overview}
      <button
        class="absolute bottom-6 left-1/2 z-30 flex h-9 -translate-x-1/2 items-center gap-2 rounded-full bg-primary px-5 text-[12px] font-semibold text-white transition-colors hover:bg-primary-hover"
        on:click={newTabFromOverview}
      >
        <Plus size={14} /> {$t.newTabButton}
      </button>
    {/if}
  </main>

  {#if confirm}
    <div class="absolute inset-0 z-[70] grid place-items-center bg-black/50" role="presentation">
      <div class="w-[340px] rounded-xl border border-border bg-panel p-4 shadow-2xl" role="alertdialog" aria-label={$t.confirmOnClose}>
        <p class="text-[13px] text-text-bright">{confirm.text}</p>
        <div class="mt-4 flex justify-end gap-2">
          <button class="rounded-md px-3 py-1 text-[12px] text-text hover:bg-surface-2" on:click={() => answer(false)}>{$t.cancel}</button>
          <button class="rounded-md bg-danger px-3 py-1 text-[12px] text-white hover:opacity-90" on:click={() => answer(true)}>{$t.close}</button>
        </div>
      </div>
    </div>
  {/if}

  {#if $toast}
    {#key $toast.id}
      <div class="pointer-events-none absolute bottom-5 left-1/2 z-50 -translate-x-1/2 rounded-lg border border-border bg-panel px-4 py-2 text-[13px] text-text-bright shadow-lg" role="status">
        {$toast.text}
      </div>
    {/key}
  {/if}

  {#if showSettings}
    <SettingsPanel
      on:close={() => {
        showSettings = false;
        if (activeTab) views[activeTab.focus]?.focus();
      }}
    />
  {/if}

  {#if showAbout}
    <AboutDialog onClose={closeAbout} />
  {/if}
</div>
