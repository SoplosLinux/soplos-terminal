import type { ITheme } from "@xterm/xterm";

export interface ColorScheme {
  id: string;
  label: string;
  background: string;
  foreground: string;
  cursor: string;
  cursorAccent: string;
  selectionBackground: string;
  selectionForeground?: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  brightBlack: string;
  brightRed: string;
  brightGreen: string;
  brightYellow: string;
  brightBlue: string;
  brightMagenta: string;
  brightCyan: string;
  brightWhite: string;
}

export const BUILTIN_SCHEMES: ColorScheme[] = [
  {
    id: "soplos",
    label: "Soplos (Default)",
    background: "#1a1a1a",
    foreground: "#e0e0e0",
    cursor: "#ef5a33",
    cursorAccent: "#1a1a1a",
    selectionBackground: "#4a2000",
    selectionForeground: "#e0e0e0",
    black: "#111111",
    red: "#ee5a6f",
    green: "#4caf50",
    yellow: "#fec431",
    blue: "#ef5a33",
    magenta: "#ff6b6b",
    cyan: "#f08a3a",
    white: "#c0c0c0",
    brightBlack: "#303032",
    brightRed: "#ff6060",
    brightGreen: "#5cb85c",
    brightYellow: "#ff7d2e",
    brightBlue: "#f08a3a",
    brightMagenta: "#ff6b6b",
    brightCyan: "#fec431",
    brightWhite: "#ffffff",
  },
  {
    id: "soplos-light",
    label: "Soplos Light",
    background: "#ffffff",
    foreground: "#2c3e50",
    cursor: "#e66a1f",
    cursorAccent: "#ffffff",
    selectionBackground: "#ff7d2e44",
    selectionForeground: "#2c3e50",
    black: "#2c3e50",
    red: "#c8321a",
    green: "#15803d",
    yellow: "#b45309",
    blue: "#1d6fb8",
    magenta: "#9333ea",
    cyan: "#0e7490",
    white: "#6b7280",
    brightBlack: "#4b5563",
    brightRed: "#ef4444",
    brightGreen: "#22c55e",
    brightYellow: "#d97706",
    brightBlue: "#3b82f6",
    brightMagenta: "#a855f7",
    brightCyan: "#06b6d4",
    brightWhite: "#111827",
  },
  {
    id: "soplos-classic",
    label: "Soplos Classic",
    background: "#1e1e20",
    foreground: "#d8d8d8",
    cursor: "#ff7d2e",
    cursorAccent: "#1e1e20",
    selectionBackground: "#ff7d2e55",
    black: "#2c2c2e",
    red: "#ef5a33",
    green: "#22c55e",
    yellow: "#fec431",
    blue: "#5aa9e6",
    magenta: "#c678dd",
    cyan: "#56b6c2",
    white: "#c0c0c0",
    brightBlack: "#6b6b70",
    brightRed: "#ff7a57",
    brightGreen: "#4ade80",
    brightYellow: "#ffd866",
    brightBlue: "#7cc0f2",
    brightMagenta: "#d9a0ee",
    brightCyan: "#7dd3dc",
    brightWhite: "#ffffff",
  },
  {
    id: "dracula",
    label: "Dracula",
    background: "#282a36",
    foreground: "#f8f8f2",
    cursor: "#f8f8f2",
    cursorAccent: "#282a36",
    selectionBackground: "#44475a",
    black: "#21222c",
    red: "#ff5555",
    green: "#50fa7b",
    yellow: "#f1fa8c",
    blue: "#bd93f9",
    magenta: "#ff79c6",
    cyan: "#8be9fd",
    white: "#f8f8f2",
    brightBlack: "#6272a4",
    brightRed: "#ff6e6e",
    brightGreen: "#69ff94",
    brightYellow: "#ffffa5",
    brightBlue: "#d6acff",
    brightMagenta: "#ff92df",
    brightCyan: "#a4ffff",
    brightWhite: "#ffffff",
  },
  {
    id: "nord",
    label: "Nord",
    background: "#2e3440",
    foreground: "#d8dee9",
    cursor: "#d8dee9",
    cursorAccent: "#2e3440",
    selectionBackground: "#434c5e",
    black: "#3b4252",
    red: "#bf616a",
    green: "#a3be8c",
    yellow: "#ebcb8b",
    blue: "#81a1c1",
    magenta: "#b48ead",
    cyan: "#88c0d0",
    white: "#e5e9f0",
    brightBlack: "#4c566a",
    brightRed: "#bf616a",
    brightGreen: "#a3be8c",
    brightYellow: "#ebcb8b",
    brightBlue: "#81a1c1",
    brightMagenta: "#b48ead",
    brightCyan: "#8fbcbb",
    brightWhite: "#eceff4",
  },
  {
    id: "catppuccin-mocha",
    label: "Catppuccin Mocha",
    background: "#1e1e2e",
    foreground: "#cdd6f4",
    cursor: "#f5e0dc",
    cursorAccent: "#1e1e2e",
    selectionBackground: "#585b70",
    black: "#45475a",
    red: "#f38ba8",
    green: "#a6e3a1",
    yellow: "#f9e2af",
    blue: "#89b4fa",
    magenta: "#f5c2e7",
    cyan: "#94e2d5",
    white: "#bac2de",
    brightBlack: "#585b70",
    brightRed: "#f38ba8",
    brightGreen: "#a6e3a1",
    brightYellow: "#f9e2af",
    brightBlue: "#89b4fa",
    brightMagenta: "#f5c2e7",
    brightCyan: "#94e2d5",
    brightWhite: "#a6adc8",
  },
  {
    id: "tokyo-night",
    label: "Tokyo Night",
    background: "#1a1b26",
    foreground: "#c0caf5",
    cursor: "#c0caf5",
    cursorAccent: "#1a1b26",
    selectionBackground: "#33467c",
    black: "#15161e",
    red: "#f7768e",
    green: "#9ece6a",
    yellow: "#e0af68",
    blue: "#7aa2f7",
    magenta: "#bb9af7",
    cyan: "#7dcfff",
    white: "#a9b1d6",
    brightBlack: "#414868",
    brightRed: "#f7768e",
    brightGreen: "#9ece6a",
    brightYellow: "#e0af68",
    brightBlue: "#7aa2f7",
    brightMagenta: "#bb9af7",
    brightCyan: "#7dcfff",
    brightWhite: "#c0caf5",
  },
];

export function findScheme(id: string, custom: ColorScheme[]): ColorScheme {
  return custom.find((s) => s.id === id) ?? BUILTIN_SCHEMES.find((s) => s.id === id) ?? BUILTIN_SCHEMES[0];
}

/** Convert a color scheme to an xterm.js theme with transparent background so `.window-bg` controls opacity. */
export function toXtermTheme(scheme: ColorScheme): ITheme {
  const { id: _id, label: _label, background: _bg, ...colors } = scheme;
  return {
    ...colors,
    background: "#00000000",
  };
}

/** Convert `#rrggbb` into `"r g b"` for CSS `rgb(var(--window-bg-rgb) / ...)`. */
export function hexToRgbTuple(hex: string): string | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
}
