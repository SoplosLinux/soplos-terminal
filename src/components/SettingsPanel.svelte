<script lang="ts">
  import { createEventDispatcher, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Palette from "lucide-svelte/icons/palette";
  import TypeIcon from "lucide-svelte/icons/type";
  import TerminalIcon from "lucide-svelte/icons/terminal";
  import KeyboardIcon from "lucide-svelte/icons/keyboard";
  import Cpu from "lucide-svelte/icons/cpu";
  import RotateCcw from "lucide-svelte/icons/rotate-ccw";
  import X from "lucide-svelte/icons/x";
  import { settings, allThemes, activeScheme, activeKeybinds, configPath, t, DEFAULTS, type Settings } from "../lib/settings";
  import { LANGUAGE_OPTIONS } from "../lib/i18n";
  import { ACTIONS, encodeOverrides, eventToCombo, formatCombo, type ActionId } from "../lib/keybinds";
  import { probeGpu, rendererInUse } from "../lib/gpu";

  type Section = "appearance" | "font" | "terminal" | "shortcuts" | "advanced";

  const dispatch = createEventDispatcher<{ close: void }>();
  const gpu = probeGpu();
  let defaultShell = "";
  let section: Section = "appearance";
  let recording: ActionId | null = null;

  onMount(() => void invoke<string>("default_shell").then((v) => (defaultShell = v)).catch(() => {}));

  const field =
    "h-8 w-full min-w-0 rounded-md border border-border bg-surface px-2.5 text-[12px] text-text-bright outline-none focus:border-primary";
  const label = "text-[12px] font-medium text-text";
  const hint = "text-[11px] text-text-muted";

  const FONT_PRESETS = [
    { label: "JetBrains Mono", value: '"JetBrains Mono", "Inconsolata for Powerline", "Hack", monospace' },
    { label: "Inconsolata for Powerline", value: '"Inconsolata for Powerline", "JetBrains Mono", monospace' },
    { label: "Hack", value: '"Hack", "JetBrains Mono", monospace' },
    { label: "DejaVu Sans Mono", value: '"DejaVu Sans Mono", monospace' },
  ];

  $: categories = [
    { id: "appearance" as Section, label: $t.catAppearance, icon: Palette },
    { id: "font" as Section, label: $t.catFont, icon: TypeIcon },
    { id: "terminal" as Section, label: $t.catTerminal, icon: TerminalIcon },
    { id: "shortcuts" as Section, label: $t.catShortcuts, icon: KeyboardIcon },
    { id: "advanced" as Section, label: $t.catAdvanced, icon: Cpu },
  ];

  // Svelte 4 markup takes no TypeScript, so the casts live here.
  function set(key: keyof Settings, value: unknown) {
    settings.update((s) => ({ ...s, [key]: value }));
  }
  const text = (e: Event) => (e.currentTarget as HTMLInputElement | HTMLSelectElement).value;
  const checked = (e: Event) => (e.currentTarget as HTMLInputElement).checked;
  const num = (e: Event, min: number, max: number, fallback: number) => {
    const v = Number(text(e));
    return Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
  };

  function setShortcut(id: ActionId, combo: string) {
    const next = { ...$activeKeybinds, [id]: combo };
    set("keybinds", encodeOverrides(next));
  }

  function resetShortcut(id: ActionId) {
    const def = ACTIONS.find((a) => a.id === id)?.defaultCombo ?? "";
    setShortcut(id, def);
  }

  function onKey(e: KeyboardEvent) {
    if (recording) {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        recording = null;
        return;
      }
      if (e.key === "Backspace" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        setShortcut(recording, "");
        recording = null;
        return;
      }
      const combo = eventToCombo(e);
      if (combo) {
        setShortcut(recording, combo);
        recording = null;
      }
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      dispatch("close");
    }
  }

  $: swatches = [
    $activeScheme.black,
    $activeScheme.red,
    $activeScheme.green,
    $activeScheme.yellow,
    $activeScheme.blue,
    $activeScheme.magenta,
    $activeScheme.cyan,
    $activeScheme.white,
    $activeScheme.brightBlack,
    $activeScheme.brightRed,
    $activeScheme.brightGreen,
    $activeScheme.brightYellow,
    $activeScheme.brightBlue,
    $activeScheme.brightMagenta,
    $activeScheme.brightCyan,
    $activeScheme.brightWhite,
  ];
</script>

<svelte:window on:keydown|capture={onKey} />

<div class="fixed inset-0 z-30 grid place-items-center bg-black/50 p-4" on:click|self={() => dispatch("close")} on:keydown={() => {}} role="presentation">
  <section
    class="flex h-[500px] max-h-[86vh] w-[680px] max-w-[94vw] flex-col overflow-hidden rounded-xl border border-border bg-panel shadow-2xl"
    aria-label={$t.settings}
  >
    <!-- Header -->
    <div class="flex h-11 shrink-0 items-center justify-between border-b border-border px-4">
      <h2 class="text-[13px] font-semibold text-text-bright">{$t.settings}</h2>
      <div class="flex items-center gap-3">
        <button
          class="flex items-center gap-1 rounded px-2 py-1 text-[11px] text-text-muted transition-colors hover:bg-surface-2 hover:text-primary"
          on:click={() => settings.set({ ...DEFAULTS })}
        >
          <RotateCcw size={12} />
          {$t.resetAll}
        </button>
        <button
          class="grid h-6 w-6 place-items-center rounded text-text-muted transition-colors hover:bg-surface-2 hover:text-text-bright"
          aria-label={$t.closeSettings}
          on:click={() => dispatch("close")}
        >
          <X size={14} />
        </button>
      </div>
    </div>

    <!-- Body: Sidebar + Content -->
    <div class="flex min-h-0 flex-1">
      <nav class="sidebar-scroll w-[176px] shrink-0 overflow-y-auto border-r border-border bg-dark/40 p-2">
        {#each categories as cat (cat.id)}
          <button
            class="mb-0.5 flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] transition-colors
              {section === cat.id ? 'bg-primary/15 font-medium text-primary' : 'text-text-muted hover:bg-surface-2/60 hover:text-text-bright'}"
            on:click={() => {
              recording = null;
              section = cat.id;
            }}
          >
            <svelte:component this={cat.icon} size={14} />
            <span class="truncate">{cat.label}</span>
          </button>
        {/each}
      </nav>

      <div class="content-scroll min-w-0 flex-1 overflow-y-auto p-5">
        {#if section === "appearance"}
          <div class="space-y-4">
            <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
              <span class={label}>{$t.windowTheme}</span>
              <select class={field} value={$settings.theme} on:change={(e) => set("theme", text(e))}>
                <option value="dark">{$t.themeDark}</option>
                <option value="light">{$t.themeLight}</option>
                <option value="system">{$t.themeSystem}</option>
              </select>

              <span class={label}>{$t.language}</span>
              <select class={field} value={$settings.language} on:change={(e) => set("language", text(e))}>
                {#each LANGUAGE_OPTIONS as opt (opt.id)}
                  <option value={opt.id}>{opt.id === "system" ? $t.themeSystem : opt.label}</option>
                {/each}
              </select>

              <span class={label}>{$t.colorScheme}</span>
              <select class={field} value={$settings.colorScheme} on:change={(e) => set("colorScheme", text(e))}>
                {#each $allThemes as scheme (scheme.id)}
                  <option value={scheme.id}>{scheme.label}</option>
                {/each}
              </select>
            </div>

            <!-- Palette preview -->
            <div class="rounded-lg border border-border p-3" style="background:{$activeScheme.background};color:{$activeScheme.foreground}">
              <div class="mb-2 flex items-center justify-between text-[11px]">
                <span class="font-mono">{$activeScheme.label}</span>
                <span class="flex items-center gap-1.5">
                  <span class="inline-block h-3 w-3 rounded-sm border border-white/20" style="background:{$activeScheme.cursor}" title={$t.cursorStyle}></span>
                  <span class="inline-block h-3 w-3 rounded-sm border border-white/20" style="background:{$activeScheme.selectionBackground}" title={$activeScheme.selectionBackground}></span>
                </span>
              </div>
              <div class="grid grid-cols-8 gap-1.5">
                {#each swatches as color}
                  <div class="h-4 rounded-sm border border-white/10" style="background:{color}" title={color}></div>
                {/each}
              </div>
            </div>

            <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
              <span class={label}>{$t.opacity}</span>
              <div class="flex items-center gap-2.5">
                <input
                  class="h-1.5 flex-1 accent-primary"
                  type="range"
                  min="0.3"
                  max="1"
                  step="0.01"
                  value={$settings.opacity}
                  on:input={(e) => set("opacity", Number(text(e)))}
                />
                <span class="w-10 text-right text-[11px] text-text-muted">{Math.round($settings.opacity * 100)}%</span>
              </div>

              <span class={label}>{$t.padding}</span>
              <div class="flex items-center gap-2.5">
                <input
                  class="h-1.5 flex-1 accent-primary"
                  type="range"
                  min="0"
                  max="40"
                  step="1"
                  value={$settings.padding}
                  on:input={(e) => set("padding", Number(text(e)))}
                />
                <span class="w-10 text-right text-[11px] text-text-muted">{$settings.padding} px</span>
              </div>
            </div>
          </div>

        {:else if section === "font"}
          <div class="space-y-4">
            <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
              <span class={label}>{$t.fontFamily}</span>
              <input
                class={field}
                type="text"
                value={$settings.fontFamily}
                on:change={(e) => set("fontFamily", text(e).trim() || DEFAULTS.fontFamily)}
              />

              <span class={label}>{$t.quickPresets}</span>
              <div class="flex flex-wrap gap-1.5">
                {#each FONT_PRESETS as preset}
                  <button
                    class="rounded-md border border-border bg-surface px-2 py-1 text-[11px] text-text transition-colors hover:border-primary hover:text-primary"
                    on:click={() => set("fontFamily", preset.value)}
                  >
                    {preset.label}
                  </button>
                {/each}
              </div>

              <span class={label}>{$t.fontSize}</span>
              <input
                class={field}
                type="number"
                min="6"
                max="40"
                step="0.5"
                value={$settings.fontSize}
                on:change={(e) => set("fontSize", num(e, 6, 40, $settings.fontSize))}
              />

              <span class={label}>{$t.cursorStyle}</span>
              <select class={field} value={$settings.cursor} on:change={(e) => set("cursor", text(e))}>
                <option value="block">{$t.cursorBlock}</option>
                <option value="bar">{$t.cursorBar}</option>
                <option value="underline">{$t.cursorUnderline}</option>
              </select>

              <span class={label}>{$t.blinkingCursor}</span>
              <label class="flex items-center gap-2">
                <input class="h-4 w-4 accent-primary" type="checkbox" checked={$settings.cursorBlink} on:change={(e) => set("cursorBlink", checked(e))} />
                <span class={hint}>{$t.blinkingCursorHint}</span>
              </label>
            </div>
          </div>

        {:else if section === "terminal"}
          <div class="space-y-4">
            <div class="grid grid-cols-[160px_minmax(0,1fr)] items-center gap-3">
              <span class={label}>{$t.shell}</span>
              <input
                class={field}
                type="text"
                placeholder={defaultShell || "$SHELL"}
                value={$settings.shell}
                on:change={(e) => set("shell", text(e).trim())}
              />

              <span class={label}>{$t.scrollback}</span>
              <input
                class={field}
                type="number"
                min="500"
                max="100000"
                step="500"
                value={$settings.scrollback}
                on:change={(e) => set("scrollback", Math.round(num(e, 500, 100000, $settings.scrollback)))}
              />

              <span class={label}>{$t.initialCols}</span>
              <input
                class={field}
                type="number"
                min="40"
                max="300"
                value={$settings.columns}
                on:change={(e) => set("columns", Math.round(num(e, 40, 300, $settings.columns)))}
              />

              <span class={label}>{$t.initialRows}</span>
              <input
                class={field}
                type="number"
                min="12"
                max="120"
                value={$settings.rows}
                on:change={(e) => set("rows", Math.round(num(e, 12, 120, $settings.rows)))}
              />

              <span class={label}>{$t.copyOnSelect}</span>
              <label class="flex items-center gap-2">
                <input class="h-4 w-4 accent-primary" type="checkbox" checked={$settings.copyOnSelect} on:change={(e) => set("copyOnSelect", checked(e))} />
                <span class={hint}>{$t.copyOnSelectHint}</span>
              </label>

              <span class={label}>{$t.confirmOnClose}</span>
              <label class="flex items-center gap-2">
                <input class="h-4 w-4 accent-primary" type="checkbox" checked={$settings.confirmCloseRunning} on:change={(e) => set("confirmCloseRunning", checked(e))} />
                <span class={hint}>{$t.confirmOnCloseHint}</span>
              </label>
            </div>
            <p class={hint}>{$t.terminalHint}</p>
          </div>

        {:else if section === "shortcuts"}
          <div class="space-y-2">
            <div class="mb-2 flex items-center justify-between">
              <p class={hint}>{$t.shortcutsHint}</p>
              <button
                class="shrink-0 text-[11px] text-text-muted hover:text-primary"
                on:click={() => set("keybinds", [])}
              >
                {$t.resetShortcuts}
              </button>
            </div>
            <div class="divide-y divide-border/60 rounded-lg border border-border">
              {#each ACTIONS as action (action.id)}
                {@const combo = $activeKeybinds[action.id]}
                {@const isRec = recording === action.id}
                <div class="flex items-center justify-between px-3 py-1.5 text-[12px]">
                  <span class="text-text">{$t.actions[action.id]}</span>
                  <div class="flex items-center gap-1.5">
                    <button
                      class="min-w-[110px] rounded border px-2 py-0.5 text-center font-mono text-[11px] transition-colors
                        {isRec ? 'border-primary bg-primary/15 text-primary' : 'border-border bg-surface text-text-bright hover:border-primary/60'}"
                      on:click={() => (recording = isRec ? null : action.id)}
                    >
                      {isRec ? $t.pressKeys : combo ? formatCombo(combo) : $t.unassigned}
                    </button>
                    {#if combo !== action.defaultCombo}
                      <button
                        class="grid h-5 w-5 place-items-center rounded text-text-muted hover:bg-surface-2 hover:text-primary"
                        title={$t.resetShortcut}
                        on:click={() => resetShortcut(action.id)}
                      >
                        <RotateCcw size={11} />
                      </button>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          </div>

        {:else if section === "advanced"}
          <div class="space-y-4">
            <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
              <span class={label}>{$t.renderer}</span>
              <select class={field} value={$settings.renderer} on:change={(e) => set("renderer", text(e))}>
                <option value="auto">{$t.rendererAuto}</option>
                <option value="gpu">{$t.rendererGpu}</option>
                <option value="compatible">{$t.rendererCompat}</option>
              </select>
            </div>

            <div class="rounded-lg border border-border bg-surface/60 p-3 text-[12px] text-text">
              <p>
                {$t.activeRenderer}: <strong class="text-text-bright">{$rendererInUse === "webgl" ? $t.rendererWebgl : $t.rendererCanvas}</strong>
                {gpu.webgl ? ` · ${gpu.ms < 1 ? "<1" : gpu.ms.toFixed(1)} ms/frame` : ` · ${$t.webglUnavailable}`}
                {gpu.software ? ` · ${$t.softwareGl}` : ""}
              </p>
            </div>

            <div class="rounded-lg border border-border bg-surface/60 p-3 text-[11px] text-text-muted">
              <p class="mb-1 font-medium text-text">{$t.configFileTitle}</p>
              <p class="break-all font-mono">{$configPath}</p>
              <p class="mt-1">{$t.configFileHint}</p>
            </div>
          </div>
        {/if}
      </div>
    </div>
  </section>
</div>
