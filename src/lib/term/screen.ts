// The page's copy of a terminal screen. The emulator in the backend (src-tauri/src/vt) is the
// source of truth; after each read of the shell it sends the lines that changed, and this
// module keeps them, together with the cursor and the modes, for drawing, selecting,
// searching and scrolling without asking the backend.

/** Six numbers per cell: character, width and flags, foreground, background, underline colour, link. */
export const CELL = 6;

export const BOLD = 1 << 0;
export const DIM = 1 << 1;
export const ITALIC = 1 << 2;
export const UNDERLINE_SHIFT = 3;
export const UNDERLINE_MASK = 0b111 << UNDERLINE_SHIFT;
export const BLINK = 1 << 6;
export const INVERSE = 1 << 7;
export const INVISIBLE = 1 << 8;
export const STRIKE = 1 << 9;
export const OVERLINE = 1 << 10;

/** Colours as the backend sends them: 0 default, PALETTE | index, RGB | 0xRRGGBB. */
export const PALETTE = 0x0100_0000;
export const RGB = 0x0200_0000;

export interface Line {
  /** CELL numbers per cell (see `cellAt`). */
  data: Uint32Array;
  /** Text of the cells that carry more than one code point (combining marks), by column. */
  text?: Map<number, string>;
  wrapped: boolean;
}

export const EMPTY: Line = { data: new Uint32Array(0), wrapped: false };

export enum Mouse {
  Off = 0,
  Press = 1,
  Normal = 2,
  Button = 3,
  Any = 4,
}

export enum MouseEncoding {
  Default = 0,
  Sgr = 1,
  Utf8 = 2,
  Urxvt = 3,
}

export interface Changes {
  /** Lines dropped from the top of the normal buffer. */
  trimmed: number;
  /** The normal or alternate screen was switched. */
  switched: boolean;
  title: string | null;
  bell: boolean;
}

const decoder = new TextDecoder();

export class Screen {
  cols = 80;
  rows = 24;
  normal: Line[] = [];
  alt: Line[] = [];
  altActive = false;
  cursorX = 0;
  /** Index of the cursor line in the active buffer. */
  cursorLine = 0;
  cursorVisible = true;
  cursorStyle = 0;
  appCursor = false;
  appKeypad = false;
  bracketedPaste = false;
  focusEvents = false;
  reverse = false;
  altScroll = true;
  mouse = Mouse.Off;
  mouseEncoding = MouseEncoding.Default;
  links = new Map<number, string>();

  get lines(): Line[] {
    return this.altActive ? this.alt : this.normal;
  }

  /** Apply an update of the backend (the frame without its type byte). */
  apply(view: DataView): Changes {
    let o = 0;
    const u8 = () => view.getUint8(o++);
    const u16 = () => {
      const v = view.getUint16(o, true);
      o += 2;
      return v;
    };
    const u32 = () => {
      const v = view.getUint32(o, true);
      o += 4;
      return v;
    };
    const bytes = (n: number) => {
      const b = new Uint8Array(view.buffer, view.byteOffset + o, n);
      o += n;
      return decoder.decode(b);
    };

    this.cols = u16();
    this.rows = u16();
    const flags = u8();
    const wasAlt = this.altActive;
    this.altActive = !!(flags & 1);
    this.cursorVisible = !!(flags & 2);
    this.appCursor = !!(flags & 4);
    this.bracketedPaste = !!(flags & 8);
    this.focusEvents = !!(flags & 16);
    this.appKeypad = !!(flags & 32);
    this.reverse = !!(flags & 64);
    const bell = !!(flags & 128);
    this.mouse = u8();
    this.mouseEncoding = u8();
    this.cursorStyle = u8();
    const more = u8();
    const switched = !!(more & 1) || wasAlt !== this.altActive;
    this.altScroll = !!(more & 2);
    const total = u32();
    const trimmed = u32();
    this.cursorX = u32();
    this.cursorLine = u32();
    const titleLength = u16();
    const title = titleLength === 0xffff ? null : bytes(titleLength);
    const linkCount = u32();
    for (let i = 0; i < linkCount; i++) {
      const id = u32();
      this.links.set(id, bytes(u16()));
    }

    // The alternate screen starts empty each time it is entered.
    if (switched && this.altActive) this.alt = [];
    const lines = this.lines;
    if (trimmed) lines.splice(0, Math.min(trimmed, lines.length));
    if (lines.length > total) lines.length = total;
    while (lines.length < total) lines.push(EMPTY);

    const count = u32();
    const pending: { line: Line; marks: [number, number][] }[] = [];
    for (let i = 0; i < count; i++) {
      const index = u32();
      const wrapped = !!u8();
      const n = u16();
      const data = new Uint32Array(n * CELL);
      let marks: [number, number][] | undefined;
      for (let x = 0; x < n; x++) {
        const ch = u32();
        const width = u8();
        const cellFlags = u16();
        const base = x * CELL;
        if (ch & 0x8000_0000) (marks ??= []).push([x, ch & 0x7fff_ffff]);
        data[base] = ch;
        data[base + 1] = width | (cellFlags << 8);
        data[base + 2] = u32();
        data[base + 3] = u32();
        data[base + 4] = u32();
        data[base + 5] = u32();
      }
      const line: Line = { data, wrapped };
      if (index < lines.length) lines[index] = line;
      if (marks) pending.push({ line, marks });
    }
    const stringCount = u32();
    const strings: string[] = [];
    for (let i = 0; i < stringCount; i++) strings.push(bytes(u16()));
    for (const { line, marks } of pending) {
      line.text = new Map(marks.map(([x, s]) => [x, strings[s] ?? " "]));
    }
    return { trimmed: this.altActive ? 0 : trimmed, switched, title, bell };
  }
}

// --- Reading cells --------------------------------------------------------------------------

export const cellWidth = (l: Line, x: number) => (x * CELL < l.data.length ? l.data[x * CELL + 1] & 0xff : 1);
export const cellFlags = (l: Line, x: number) => (x * CELL < l.data.length ? l.data[x * CELL + 1] >>> 8 : 0);

/** The text of a cell ("" for the second half of a wide character, " " for an empty one). */
export function cellText(l: Line, x: number): string {
  if (x * CELL >= l.data.length) return " ";
  const ch = l.data[x * CELL];
  if (cellWidth(l, x) === 0) return "";
  if (ch & 0x8000_0000) return l.text?.get(x) ?? " ";
  return String.fromCodePoint(ch);
}

/** The text of a line from `from` to `to` (columns), trailing blanks kept. */
export function lineText(l: Line, from = 0, to = Infinity): string {
  const cols = l.data.length / CELL;
  let s = "";
  for (let x = from; x < Math.min(to, cols); x++) s += cellText(l, x);
  return s;
}
