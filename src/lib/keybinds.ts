export type ActionId =
  | "new_tab"
  | "close_pane"
  | "new_window"
  | "split_right"
  | "split_down"
  | "focus_left"
  | "focus_right"
  | "focus_up"
  | "focus_down"
  | "toggle_tab_overview"
  | "next_tab"
  | "prev_tab"
  | "move_tab_left"
  | "move_tab_right"
  | "find"
  | "select_all"
  | "copy"
  | "paste"
  | "clear_screen"
  | "zoom_in"
  | "zoom_out"
  | "zoom_reset"
  | "toggle_fullscreen"
  | "open_settings"
  | "open_about";

export interface ActionMeta {
  id: ActionId;
  label: string;
  defaultCombo: string;
}

export const ACTIONS: ActionMeta[] = [
  { id: "new_tab", label: "New tab", defaultCombo: "ctrl+shift+t" },
  { id: "close_pane", label: "Close pane / tab", defaultCombo: "ctrl+shift+w" },
  { id: "new_window", label: "New window", defaultCombo: "ctrl+shift+n" },
  { id: "split_right", label: "Split right", defaultCombo: "ctrl+shift+d" },
  { id: "split_down", label: "Split down", defaultCombo: "ctrl+shift+e" },
  { id: "focus_left", label: "Focus pane left", defaultCombo: "ctrl+shift+arrowleft" },
  { id: "focus_right", label: "Focus pane right", defaultCombo: "ctrl+shift+arrowright" },
  { id: "focus_up", label: "Focus pane up", defaultCombo: "ctrl+shift+arrowup" },
  { id: "focus_down", label: "Focus pane down", defaultCombo: "ctrl+shift+arrowdown" },
  { id: "toggle_tab_overview", label: "Show all tabs", defaultCombo: "ctrl+shift+o" },
  { id: "next_tab", label: "Next tab", defaultCombo: "ctrl+tab" },
  { id: "prev_tab", label: "Previous tab", defaultCombo: "ctrl+shift+tab" },
  { id: "move_tab_left", label: "Move tab left", defaultCombo: "ctrl+shift+pageup" },
  { id: "move_tab_right", label: "Move tab right", defaultCombo: "ctrl+shift+pagedown" },
  { id: "find", label: "Find in output", defaultCombo: "ctrl+shift+f" },
  { id: "select_all", label: "Select all", defaultCombo: "ctrl+shift+a" },
  { id: "copy", label: "Copy", defaultCombo: "ctrl+shift+c" },
  { id: "paste", label: "Paste", defaultCombo: "ctrl+shift+v" },
  { id: "clear_screen", label: "Clear screen", defaultCombo: "ctrl+shift+k" },
  { id: "zoom_in", label: "Zoom in", defaultCombo: "ctrl+=" },
  { id: "zoom_out", label: "Zoom out", defaultCombo: "ctrl+-" },
  { id: "zoom_reset", label: "Reset zoom", defaultCombo: "ctrl+0" },
  { id: "toggle_fullscreen", label: "Toggle full screen", defaultCombo: "f11" },
  { id: "open_settings", label: "Open settings", defaultCombo: "ctrl+," },
  { id: "open_about", label: "About Soplos Terminal", defaultCombo: "f1" },
];

export const DEFAULT_KEYBINDS: Record<ActionId, string> = Object.fromEntries(
  ACTIONS.map((a) => [a.id, a.defaultCombo]),
) as Record<ActionId, string>;

const ACTION_SET = new Set<string>(ACTIONS.map((a) => a.id));

export function normalizeCombo(raw: string): string {
  const parts = raw
    .toLowerCase()
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return "";
  const key = parts[parts.length - 1];
  const mods = new Set(parts.slice(0, -1));
  const ordered: string[] = [];
  if (mods.has("ctrl") || mods.has("control")) ordered.push("ctrl");
  if (mods.has("alt")) ordered.push("alt");
  if (mods.has("shift")) ordered.push("shift");
  if (mods.has("super") || mods.has("meta")) ordered.push("super");
  ordered.push(key === "plus" ? "+" : key);
  return ordered.join("+");
}

export function resolveKeybinds(overrides: string[] | undefined): Record<ActionId, string> {
  const map: Record<ActionId, string> = { ...DEFAULT_KEYBINDS };
  if (!overrides) return map;
  for (const entry of overrides) {
    const eq = entry.indexOf("=");
    if (eq < 0) continue;
    const combo = normalizeCombo(entry.slice(0, eq));
    const action = entry.slice(eq + 1).trim();
    if (ACTION_SET.has(action)) {
      map[action as ActionId] = combo;
    }
  }
  return map;
}

export function encodeOverrides(map: Record<ActionId, string>): string[] {
  const out: string[] = [];
  for (const a of ACTIONS) {
    const current = normalizeCombo(map[a.id] ?? "");
    if (current !== a.defaultCombo) {
      out.push(`${current}=${a.id}`);
    }
  }
  return out;
}

export function eventToCombo(e: KeyboardEvent): string | null {
  const k = e.key.toLowerCase();
  if (["control", "shift", "alt", "meta"].includes(k)) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("ctrl");
  if (e.altKey) mods.push("alt");
  if (e.shiftKey) mods.push("shift");
  if (e.metaKey) mods.push("super");
  const normalizedKey = k === " " ? "space" : k;
  return [...mods, normalizedKey].join("+");
}

export function matchAction(e: KeyboardEvent, map: Record<ActionId, string>): ActionId | null {
  const combo = eventToCombo(e);
  if (!combo) return null;
  // Treat `ctrl++` (with or without shift) as `ctrl+=` for zoom_in convenience.
  const altCombo = combo === "ctrl+shift++" || combo === "ctrl++" ? "ctrl+=" : null;
  for (const a of ACTIONS) {
    const bound = map[a.id];
    if (!bound) continue;
    if (bound === combo || (altCombo && bound === altCombo)) return a.id;
  }
  return null;
}

const KEY_LABELS: Record<string, string> = {
  ctrl: "Ctrl",
  alt: "Alt",
  shift: "Shift",
  super: "Super",
  arrowleft: "←",
  arrowright: "→",
  arrowup: "↑",
  arrowdown: "↓",
  pageup: "PgUp",
  pagedown: "PgDn",
  tab: "Tab",
  space: "Space",
};

export function formatCombo(combo: string): string {
  if (!combo) return "Unassigned";
  return combo
    .split("+")
    .map((p) => KEY_LABELS[p] ?? (p.length === 1 ? p.toUpperCase() : p[0].toUpperCase() + p.slice(1)))
    .join("+");
}
