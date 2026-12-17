// Keys to the bytes a program in a terminal expects, as xterm sends them.

export interface KeyModes {
  appCursor: boolean;
  appKeypad: boolean;
}

/** xterm's modifier parameter: 1 + shift + 2 alt + 4 ctrl + 8 meta. */
function modifier(e: KeyboardEvent): number {
  return 1 + (e.shiftKey ? 1 : 0) + (e.altKey ? 2 : 0) + (e.ctrlKey ? 4 : 0) + (e.metaKey ? 8 : 0);
}

const CURSOR: Record<string, string> = { ArrowUp: "A", ArrowDown: "B", ArrowRight: "C", ArrowLeft: "D", Home: "H", End: "F" };
const TILDE: Record<string, number> = { Insert: 2, Delete: 3, PageUp: 5, PageDown: 6, F5: 15, F6: 17, F7: 18, F8: 19, F9: 20, F10: 21, F11: 23, F12: 24 };
const SS3: Record<string, string> = { F1: "P", F2: "Q", F3: "R", F4: "S" };

/** Control characters for Ctrl + a key that is not a letter. */
const CTRL: Record<string, string> = {
  "@": "\x00", " ": "\x00", "2": "\x00", "[": "\x1b", "3": "\x1b", "\\": "\x1c", "4": "\x1c",
  "]": "\x1d", "5": "\x1d", "^": "\x1e", "6": "\x1e", "_": "\x1f", "-": "\x1f", "7": "\x1f",
  "/": "\x1f", "8": "\x7f", "?": "\x7f",
};

/**
 * The bytes for a key press, or null when the key gives text that the input event will
 * deliver (plain letters, accented letters through dead keys, text from an input method).
 */
export function encodeKey(e: KeyboardEvent, modes: KeyModes): string | null {
  const mod = modifier(e);
  const key = e.key;

  if (key in CURSOR) {
    const final = CURSOR[key];
    if (mod > 1) return `\x1b[1;${mod}${final}`;
    return (modes.appCursor ? "\x1bO" : "\x1b[") + final;
  }
  if (key in TILDE) return mod > 1 ? `\x1b[${TILDE[key]};${mod}~` : `\x1b[${TILDE[key]}~`;
  if (key in SS3) return mod > 1 ? `\x1b[1;${mod}${SS3[key]}` : `\x1bO${SS3[key]}`;

  switch (key) {
    case "Enter":
      if (e.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD && modes.appKeypad) return "\x1bOM";
      return e.altKey ? "\x1b\r" : "\r";
    case "Backspace":
      if (e.ctrlKey) return e.altKey ? "\x1b\x08" : "\x08";
      return e.altKey ? "\x1b\x7f" : "\x7f";
    case "Tab":
      if (e.shiftKey) return "\x1b[Z";
      return e.altKey ? "\x1b\t" : "\t";
    case "Escape":
      return e.altKey ? "\x1b\x1b" : "\x1b";
  }

  // Keys that give no text of their own (Shift, Ctrl, CapsLock, dead keys...).
  if (key.length !== 1 && !(key.length === 2 && key.codePointAt(0)! > 0xffff)) return null;

  // AltGr gives the composed character in `key` (Ctrl and Alt may also be reported): it is text.
  const altGr = !!e.getModifierState?.("AltGraph");
  if (altGr) return key;

  if (e.ctrlKey && !e.metaKey) {
    const lower = key.toLowerCase();
    let ch: string | undefined;
    if (lower >= "a" && lower <= "z") ch = String.fromCharCode(lower.charCodeAt(0) - 96);
    else ch = CTRL[key];
    if (ch !== undefined) return (e.altKey ? "\x1b" : "") + ch;
    // Ctrl with a key that has no control code: nothing for the shell.
    return null;
  }
  if (e.metaKey) return null;
  if (e.altKey) return "\x1b" + key;
  // Plain text, sent as the key reports it. It never goes through the hidden text area, whose
  // editing rules (for instance turning a space into a no-break space) would change it.
  return key;
}

/** Text pasted into the terminal, framed when the program asked for bracketed paste. */
export function pasteText(text: string, bracketed: boolean): string {
  // Line ends as the Enter key sends them.
  let data = text.replace(/\r?\n/g, "\r");
  if (!bracketed) return data;
  // A pasted end marker would let the text out of the frame.
  data = data.replace(/\x1b\[20[01]~/g, "");
  return `\x1b[200~${data}\x1b[201~`;
}
