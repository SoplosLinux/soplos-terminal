import { writable, derived, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { BUILTIN_SCHEMES, findScheme, hexToRgbTuple, type ColorScheme } from "./themes";
import { resolveKeybinds } from "./keybinds";
import { getStrings, normalizeLocale, type LanguageChoice, type Locale } from "./i18n";

export type Theme = "dark" | "light" | "system";
export type CursorStyle = "block" | "bar" | "underline";
/** "auto" picks by the graphics of the machine. */
export type RendererChoice = "auto" | "gpu" | "compatible";

export interface Settings {
  theme: Theme;
  colorScheme: string;
  /** Points. */
  fontSize: number;
  fontFamily: string;
  /** Opacity of the window background, 0.3 to 1. */
  opacity: number;
  /** Inner padding around the terminal text, in px. */
  padding: number;
  cursor: CursorStyle;
  cursorBlink: boolean;
  copyOnSelect: boolean;
  confirmCloseRunning: boolean;
  scrollback: number;
  renderer: RendererChoice;
  /** Empty: the shell of the user ($SHELL). */
  shell: string;
  /** Initial window size in columns and rows. */
  columns: number;
  rows: number;
  language: LanguageChoice;
  /** Ghostty-style `combo=action` overrides. */
  keybinds: string[];
}

export const DEFAULTS: Settings = {
  theme: "dark",
  colorScheme: "soplos",
  /** In points, like Ghostty and the other terminals: 11 here is 11 there. */
  fontSize: 11,
  fontFamily: '"JetBrains Mono", "Inconsolata for Powerline", "Hack", "DejaVu Sans Mono", "Liberation Mono", "Symbols Nerd Font Mono", monospace',
  opacity: 0.95,
  padding: 6,
  cursor: "block",
  cursorBlink: true,
  copyOnSelect: false,
  confirmCloseRunning: true,
  scrollback: 10000,
  renderer: "auto",
  shell: "",
  columns: 110,
  rows: 34,
  language: "system",
  keybinds: [],
};

const KEY = "soplos-terminal-settings-v3";
const OLD_KEY = "soplos-terminal-settings-v2";

/** The size is in points; a point is 4/3 of a pixel at the usual 96 dpi. */
export const toPx = (pt: number) => Math.round(pt * (4 / 3) * 10) / 10;

function loadLocal(): { settings: Settings; hadLocal: boolean } {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) return { settings: { ...DEFAULTS, ...JSON.parse(raw) }, hadLocal: true };
    // Before, the size was in pixels: keep the other choices, start from the new default size.
    const old = localStorage.getItem(OLD_KEY);
    if (old) return { settings: { ...DEFAULTS, ...JSON.parse(old), fontSize: DEFAULTS.fontSize }, hadLocal: true };
  } catch {
    // Blocked or damaged storage: the defaults apply.
  }
  return { settings: { ...DEFAULTS }, hadLocal: false };
}

const initial = loadLocal();
export const settings = writable<Settings>(initial.settings);
export const customThemes = writable<ColorScheme[]>([]);
export const configPath = writable<string>("~/.config/soplos-terminal/config");
export const allThemes = derived(customThemes, ($custom) => [...BUILTIN_SCHEMES, ...$custom]);
export const activeScheme = derived([settings, customThemes], ([$s, $custom]) => findScheme($s.colorScheme, $custom));
export const activeKeybinds = derived(settings, ($s) => resolveKeybinds($s.keybinds));
export const detectedLocale = writable<Locale>(normalizeLocale(navigator.language || "en"));
export const t = derived([settings, detectedLocale], ([$s, $loc]) => getStrings($s.language, $loc));

let systemPrefersLight = window.matchMedia?.("(prefers-color-scheme: light)").matches ?? false;
let readyToSave = false;
let saveTimer: number | undefined;

function applyDom(value: Settings, scheme: ColorScheme) {
  const isLight = value.theme === "light" || (value.theme === "system" && systemPrefersLight);
  const root = document.documentElement;
  root.classList.toggle("light", isLight);
  root.style.setProperty("--window-opacity", String(value.opacity));
  const rgb = hexToRgbTuple(scheme.background);
  if (rgb) root.style.setProperty("--window-bg-rgb", rgb);
  else root.style.removeProperty("--window-bg-rgb");
}

settings.subscribe((value) => {
  try {
    localStorage.setItem(KEY, JSON.stringify(value));
  } catch {
    // The choice still applies for this session.
  }
  applyDom(value, findScheme(value.colorScheme, get(customThemes)));
  if (readyToSave) {
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      void invoke("save_config", { cfg: value }).catch(() => {});
    }, 150);
  }
});

customThemes.subscribe(($custom) => {
  applyDom(get(settings), findScheme(get(settings).colorScheme, $custom));
});

export const theme = derived(settings, ($s) => $s.theme);

/** Load `~/.config/soplos-terminal/config` and custom themes from the backend. */
export async function initSettings(): Promise<void> {
  try {
    const [sysTheme, sysLocale, themes, payload] = await Promise.all([
      invoke<string>("system_theme").catch(() => "dark"),
      invoke<string>("system_locale").catch(() => navigator.language || "en"),
      invoke<ColorScheme[]>("list_custom_themes").catch(() => []),
      invoke<{ config: Settings; exists: boolean; path: string }>("load_config"),
    ]);
    systemPrefersLight = sysTheme === "light";
    detectedLocale.set(normalizeLocale(sysLocale));
    customThemes.set(themes);
    configPath.set(payload.path);

    if (payload.exists) {
      settings.set({ ...DEFAULTS, ...payload.config });
    } else if (initial.hadLocal) {
      // Migrate existing localStorage settings into ~/.config/soplos-terminal/config.
      const current = get(settings);
      await invoke("save_config", { cfg: current }).catch(() => {});
    }
  } catch {
    // Running outside Tauri (vite dev in browser): keep localStorage.
  } finally {
    readyToSave = true;
    applyDom(get(settings), get(activeScheme));
  }
}
