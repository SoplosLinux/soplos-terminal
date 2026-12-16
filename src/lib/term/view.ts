// The terminal on the page: it draws the screen kept in `Screen` with the renderer of this
// program, and turns the keyboard, the mouse and the clipboard into input for the shell.
// Nothing here parses terminal output: that is done by the backend (src-tauri/src/vt).

import type { ColorScheme } from "../themes";
import { CanvasPainter, WebglPainter, emptyRow, type Backend, type GlyphOp, type Metrics, type Painter, type Rgba, type RowOps } from "../renderer";
import { encodeKey, pasteText } from "./keys";
import {
  CELL, DIM, EMPTY, INVERSE, INVISIBLE, ITALIC, BOLD, Mouse, MouseEncoding, OVERLINE, PALETTE, RGB, STRIKE,
  Screen, UNDERLINE_MASK, UNDERLINE_SHIFT, cellText, cellWidth, type Line,
} from "./screen";

export interface ViewOptions {
  /** Font size in CSS pixels. */
  fontSize: number;
  fontFamily: string;
  cursorStyle: "block" | "bar" | "underline";
  cursorBlink: boolean;
  scheme: ColorScheme;
  backend: Backend;
}

/** A graphics command of the kitty protocol, as the backend sends it. */
export interface ImageCommand {
  a: "t" | "T" | "p" | "d";
  i: number;
  fmt?: "png" | "rgba";
  w?: number;
  h?: number;
  p?: number;
  x?: number;
  y?: number;
  sw?: number;
  sh?: number;
  ox?: number;
  oy?: number;
  d?: string;
  line?: number;
  col?: number;
  cols?: number;
  rows?: number;
  alt?: boolean;
}

interface Pos {
  x: number;
  line: number;
}

const WORD_SEPARATORS = " \t()[]{}<>'\"`,;|│";
const URL_RE = /(?:https?|ftp|file):\/\/[^\s"'<>`]+/g;
const BLINK_MS = 600;

const hex = (s: string | undefined, fallback: Rgba): Rgba => {
  const m = /^#?([0-9a-f]{6})([0-9a-f]{2})?$/i.exec((s ?? "").trim());
  if (!m) return fallback;
  return ((parseInt(m[1], 16) << 8) | (m[2] ? parseInt(m[2], 16) : 0xff)) >>> 0;
};

function buildPalette(s: ColorScheme): Rgba[] {
  const base = [s.black, s.red, s.green, s.yellow, s.blue, s.magenta, s.cyan, s.white, s.brightBlack, s.brightRed, s.brightGreen, s.brightYellow, s.brightBlue, s.brightMagenta, s.brightCyan, s.brightWhite];
  const out = base.map((c) => hex(c, 0x808080ff));
  const steps = [0, 95, 135, 175, 215, 255];
  for (let r = 0; r < 6; r++) for (let g = 0; g < 6; g++) for (let b = 0; b < 6; b++) out.push(((steps[r] << 24) | (steps[g] << 16) | (steps[b] << 8) | 0xff) >>> 0);
  for (let i = 0; i < 24; i++) {
    const v = 8 + i * 10;
    out.push(((v << 24) | (v << 16) | (v << 8) | 0xff) >>> 0);
  }
  return out;
}

export class TermView {
  readonly root: HTMLDivElement;
  readonly screen = new Screen();
  cols = 0;
  rows = 0;

  /** Text for the shell (keys, paste, mouse reports). */
  onData: (data: string) => void = () => {};
  /** The grid changed size; cell size in device pixels. */
  onResize: (cols: number, rows: number, cellW: number, cellH: number) => void = () => {};
  onTitle: (title: string) => void = () => {};
  onSelectionChange: () => void = () => {};
  onOpenLink: (url: string) => void = () => {};
  /** Return true for a key the application handles itself (its shortcuts). */
  keyFilter: (e: KeyboardEvent) => boolean = () => false;
  /** The GPU renderer failed and the canvas took over. */
  onRendererFallback: (reason: string) => void = () => {};

  private viewport: HTMLDivElement;
  private spacer: HTMLDivElement;
  private surface: HTMLDivElement;
  private textarea: HTMLTextAreaElement;
  private imageLayer: HTMLDivElement;
  private painter!: Painter;
  private backend: Backend = "webgl";
  private m!: Metrics;
  private cssCellW = 8;
  private cssCellH = 16;
  private options: ViewOptions;

  /** First line of the buffer on the screen. */
  private top = 0;
  /** Follow the output: the screen stays at the bottom. */
  private follow = true;
  private ignoreScroll = false;

  private selection: { start: Pos; end: Pos; column: boolean } | null = null;
  private dragging: { anchor: Pos; mode: 1 | 2 | 3; column: boolean; moved: boolean } | null = null;
  private dragTimer = 0;
  private lastMouse = { x: 0, y: 0 };
  private mouseButtons = 0;
  private lastReported = "";

  private matches: { line: number; x: number; length: number }[] = [];
  private activeMatch = -1;
  private hoverLink: { line: number; x1: number; x2: number; url: string } | null = null;

  private focused = false;
  private composing = false;
  private blinkOn = true;
  private blinkTimer = 0;
  private frame = 0;
  private disposed = false;

  private palette: Rgba[] = [];
  private fg: Rgba = 0xffffffff;
  private windowBg: Rgba = 0x000000ff;
  private cursorColor: Rgba = 0xffffffff;
  private accent: Rgba = 0x000000ff;
  private selectionBg: Rgba = 0x44444480;
  private selectionFg: Rgba | null = null;

  private images = new Map<number, { source: CanvasImageSource | null; width: number; height: number; ready: Promise<void> }>();
  private placements: { image: number; id: number; line: number; col: number; cols: number; rows: number; alt: boolean; crop: [number, number, number, number]; ox: number; oy: number; el: HTMLCanvasElement }[] = [];

  private cleanups: (() => void)[] = [];

  constructor(host: HTMLElement, options: ViewOptions) {
    this.options = options;
    this.root = document.createElement("div");
    this.root.className = "soplos-term";
    this.root.style.cssText = "position:absolute;inset:0;overflow:hidden;outline:none";

    this.viewport = document.createElement("div");
    this.viewport.className = "soplos-term-viewport";
    this.viewport.style.cssText = "position:absolute;inset:0;overflow-y:auto;overflow-x:hidden;cursor:text";
    this.spacer = document.createElement("div");
    this.spacer.style.cssText = "width:1px;height:0";
    this.viewport.appendChild(this.spacer);

    this.surface = document.createElement("div");
    this.surface.style.cssText = "position:absolute;left:0;top:0;pointer-events:none;overflow:hidden";
    this.imageLayer = document.createElement("div");
    this.imageLayer.style.cssText = "position:absolute;inset:0;pointer-events:none;overflow:hidden;z-index:2";

    this.textarea = document.createElement("textarea");
    // App.svelte knows the input of a terminal by this class.
    this.textarea.className = "soplos-term-input";
    this.textarea.setAttribute("autocorrect", "off");
    this.textarea.setAttribute("autocapitalize", "off");
    this.textarea.setAttribute("spellcheck", "false");
    this.textarea.setAttribute("aria-label", "Terminal input");
    this.textarea.style.cssText = "position:absolute;left:0;top:0;width:1px;height:1px;opacity:0;padding:0;border:0;resize:none;overflow:hidden;white-space:nowrap;z-index:-1";

    this.root.append(this.viewport, this.surface, this.textarea);
    host.appendChild(this.root);

    this.applyScheme(options.scheme);
    this.measure();
    this.usePainter(options.backend);
    this.surface.appendChild(this.imageLayer);
    this.listen();
    this.fit();
  }

  // --- Options ---------------------------------------------------------------------------

  setOptions(next: Partial<ViewOptions>) {
    const before = this.options;
    this.options = { ...before, ...next };
    if (next.scheme) this.applyScheme(next.scheme);
    if (next.fontSize !== undefined && next.fontSize !== before.fontSize) this.remeasure();
    else if (next.fontFamily !== undefined && next.fontFamily !== before.fontFamily) this.remeasure();
    if (next.backend && next.backend !== this.backend) this.usePainter(next.backend);
    if (next.cursorBlink !== undefined) this.restartBlink();
    this.requestRender();
  }

  get rendererInUse(): Backend {
    return this.backend;
  }

  private applyScheme(s: ColorScheme) {
    this.palette = buildPalette(s);
    this.fg = hex(s.foreground, 0xe0e0e0ff);
    this.windowBg = hex(s.background, 0x1a1a1aff);
    this.cursorColor = hex(s.cursor, this.fg);
    this.accent = hex(s.cursorAccent, this.windowBg);
    this.selectionBg = hex(s.selectionBackground, 0x4a2000ff);
    this.selectionFg = s.selectionForeground ? hex(s.selectionForeground, this.fg) : null;
  }

  private usePainter(backend: Backend) {
    this.painter?.dispose();
    const fallback = (reason: string) => {
      if (this.disposed) return;
      setTimeout(() => {
        this.usePainter("canvas");
        this.onRendererFallback(reason);
      }, 0);
    };
    let painter: Painter;
    try {
      painter = backend === "webgl" ? new WebglPainter(this.m, () => fallback("WebGL context lost")) : new CanvasPainter(this.m);
    } catch {
      painter = new CanvasPainter(this.m);
      backend = "canvas";
    }
    this.painter = painter;
    this.backend = backend;
    painter.canvas.style.cssText = "position:absolute;left:0;top:0";
    this.surface.insertBefore(painter.canvas, this.surface.firstChild);
    this.resizeSurface();
  }

  // --- Measuring and fitting -------------------------------------------------------------

  private measure() {
    const dpr = window.devicePixelRatio || 1;
    const probe = document.createElement("span");
    probe.style.cssText = `position:absolute;visibility:hidden;white-space:pre;font-family:${this.options.fontFamily};font-size:${this.options.fontSize}px;line-height:normal`;
    probe.textContent = "W".repeat(64);
    document.body.appendChild(probe);
    const rect = probe.getBoundingClientRect();
    probe.remove();
    const charW = Math.max(1, Math.round((rect.width / 64) * dpr));
    const charH = Math.max(1, Math.ceil(rect.height * dpr));
    this.m = {
      dpr,
      cellW: charW,
      cellH: charH,
      charW,
      charH,
      charTop: 0,
      charLeft: 0,
      fontSize: this.options.fontSize,
      fontFamily: this.options.fontFamily,
      fontWeight: "normal",
      fontWeightBold: "bold",
    };
    this.cssCellW = charW / dpr;
    this.cssCellH = charH / dpr;
  }

  private remeasure() {
    this.measure();
    this.painter.reset(this.m);
    this.cols = 0;
    this.fit();
    this.relayoutImages();
  }

  /** Fit the grid to the size of the element. */
  fit() {
    if (this.disposed) return;
    const width = this.root.clientWidth;
    const height = this.root.clientHeight;
    if (width < 10 || height < 10) return;
    const scrollbar = this.viewport.offsetWidth - this.viewport.clientWidth;
    const cols = Math.max(2, Math.floor(((width - scrollbar) * this.m.dpr) / this.m.cellW));
    const rows = Math.max(1, Math.floor((height * this.m.dpr) / this.m.cellH));
    if (cols === this.cols && rows === this.rows) return;
    this.cols = cols;
    this.rows = rows;
    this.resizeSurface();
    this.onResize(cols, rows, this.m.cellW, this.m.cellH);
    this.requestRender();
  }

  private resizeSurface() {
    if (!this.cols || !this.rows) return;
    const w = this.cols * this.m.cellW;
    const h = this.rows * this.m.cellH;
    this.painter.resize(w, h, this.m);
    this.painter.canvas.style.width = `${w / this.m.dpr}px`;
    this.painter.canvas.style.height = `${h / this.m.dpr}px`;
    this.surface.style.width = `${w / this.m.dpr}px`;
    this.surface.style.height = `${h / this.m.dpr}px`;
    this.requestRender();
  }

  /** Size of a cell in CSS pixels. */
  cellSize() {
    return { width: this.cssCellW, height: this.cssCellH };
  }

  // --- Output from the backend -----------------------------------------------------------

  /** Apply an update frame of the backend (without its type byte). */
  update(view: DataView) {
    const changes = this.screen.apply(view);
    const lines = this.screen.lines;
    if (changes.trimmed) {
      this.top = Math.max(0, this.top - changes.trimmed);
      this.shiftAfterTrim(changes.trimmed);
    }
    if (changes.switched) {
      this.selection = null;
      this.matches = [];
      this.follow = true;
    }
    if (changes.title !== null) this.onTitle(changes.title);
    const maxTop = Math.max(0, lines.length - this.rows);
    this.top = this.follow ? maxTop : Math.min(this.top, maxTop);
    this.syncScroll();
    this.requestRender();
  }

  private shiftAfterTrim(n: number) {
    const shift = (p: Pos) => ({ x: p.x, line: p.line - n });
    if (this.selection) {
      const start = shift(this.selection.start);
      const end = shift(this.selection.end);
      this.selection = end.line < 0 ? null : { ...this.selection, start: start.line < 0 ? { x: 0, line: 0 } : start, end };
    }
    this.matches = this.matches.map((m) => ({ ...m, line: m.line - n })).filter((m) => m.line >= 0);
    for (const p of [...this.placements]) {
      if (p.alt) continue;
      p.line -= n;
      if (p.line + p.rows <= 0) this.dropPlacement(p);
    }
  }

  private syncScroll() {
    const height = this.screen.lines.length * this.cssCellH;
    this.spacer.style.height = `${height}px`;
    const want = this.top * this.cssCellH;
    if (Math.abs(this.viewport.scrollTop - want) > 0.5) {
      this.ignoreScroll = true;
      this.viewport.scrollTop = want;
    }
  }

  scrollToBottom() {
    this.follow = true;
    this.top = Math.max(0, this.screen.lines.length - this.rows);
    this.syncScroll();
    this.requestRender();
  }

  scrollLines(n: number) {
    const maxTop = Math.max(0, this.screen.lines.length - this.rows);
    this.top = Math.min(maxTop, Math.max(0, this.top + n));
    this.follow = this.top >= maxTop;
    this.syncScroll();
    this.requestRender();
  }

  // --- Drawing ---------------------------------------------------------------------------

  requestRender() {
    if (this.frame || this.disposed) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.render();
    });
  }

  /** Draw again everything, for a pane that was hidden. */
  refresh() {
    this.fit();
    this.requestRender();
  }

  private render() {
    if (!this.rows || !this.cols) return;
    const rows: RowOps[] = [];
    for (let y = 0; y < this.rows; y++) rows.push(this.buildRow(y));
    this.painter.paint(rows, 0, rows.length - 1);
    this.positionImages();
    this.placeTextarea();
  }

  private color(value: number, fallback: Rgba): Rgba {
    if (value === 0) return fallback;
    if ((value & 0xff00_0000) === PALETTE) return this.palette[value & 0xff] ?? fallback;
    if ((value & 0xff00_0000) === RGB) return (((value & 0xffffff) << 8) | 0xff) >>> 0;
    return fallback;
  }

  private selected(x: number, line: number): boolean {
    const s = this.selection;
    if (!s) return false;
    const [a, b] = this.ordered(s.start, s.end);
    if (line < a.line || line > b.line) return false;
    if (s.column) {
      const [l, r] = s.start.x <= s.end.x ? [s.start.x, s.end.x] : [s.end.x, s.start.x];
      return x >= l && x < r;
    }
    if (line === a.line && x < a.x) return false;
    if (line === b.line && x >= b.x) return false;
    return true;
  }

  private ordered(a: Pos, b: Pos): [Pos, Pos] {
    return a.line < b.line || (a.line === b.line && a.x <= b.x) ? [a, b] : [b, a];
  }

  private buildRow(y: number): RowOps {
    const ops = emptyRow();
    const lineIndex = this.top + y;
    const line = this.screen.lines[lineIndex] ?? EMPTY;
    const m = this.m;
    const cw = m.cellW;
    const ch = m.cellH;
    const top = y * ch;
    const lw = Math.max(1, Math.floor((this.options.fontSize * m.dpr) / 15));
    const reverse = this.screen.reverse;
    const data = line.data;
    const cells = Math.min(this.cols, data.length / CELL);

    let runColor: Rgba | null = null;
    let runStart = 0;
    const flush = (x: number) => {
      if (runColor !== null && x > runStart) ops.back.push(runStart * cw, top, (x - runStart) * cw, ch, runColor);
    };
    const matchAt = (x: number) => {
      for (let i = 0; i < this.matches.length; i++) {
        const mt = this.matches[i];
        if (mt.line === lineIndex && x >= mt.x && x < mt.x + mt.length) return i === this.activeMatch ? 0xff7d2e99 : 0xff7d2e44;
      }
      return null;
    };

    for (let x = 0; x < this.cols; x++) {
      let bg: Rgba | null = null;
      let fg = this.fg;
      let width = 1;
      let flags = 0;
      let link = 0;
      let ulValue = 0;
      if (x < cells) {
        const o = x * CELL;
        width = data[o + 1] & 0xff;
        flags = data[o + 1] >>> 8;
        fg = this.color(data[o + 2], this.fg);
        bg = data[o + 3] ? this.color(data[o + 3], this.windowBg) : null;
        ulValue = data[o + 4];
        link = data[o + 5];
      }
      if (width === 0) {
        // The second half of a wide character keeps the background run going.
        continue;
      }
      if (!!(flags & INVERSE) !== reverse) {
        const swap = fg;
        fg = bg ?? this.windowBg;
        bg = swap;
      }
      const found = this.matches.length ? matchAt(x) : null;
      if (found !== null) bg = found;
      if (this.selected(x, lineIndex)) {
        bg = this.selectionBg;
        if (this.selectionFg !== null) fg = this.selectionFg;
      }
      if (flags & DIM) fg = ((fg & 0xffffff00) | Math.round((fg & 0xff) / 2)) >>> 0;

      if (bg !== runColor) {
        flush(x);
        runColor = bg;
        runStart = x;
      }
      if (x >= cells) continue;

      const left = x * cw;
      const text = cellText(line, x);
      if (text && text !== " " && !(flags & INVISIBLE)) {
        ops.text.push({ chars: text, bold: !!(flags & BOLD), italic: !!(flags & ITALIC), cells: width, x: left, y: top, color: fg });
      }
      const span = cw * width;
      const style = (flags & UNDERLINE_MASK) >>> UNDERLINE_SHIFT;
      const hovered = this.hoverLink && this.hoverLink.line === lineIndex && x >= this.hoverLink.x1 && x < this.hoverLink.x2;
      if (style || hovered || (link && this.hoverLink?.url === this.screen.links.get(link) && this.hoverLink?.line === lineIndex)) {
        const color = ulValue ? this.color(ulValue, fg) : fg;
        this.underline(ops.front, style || 1, left, top, span, lw, color);
      }
      if (flags & STRIKE) ops.front.push(left, top + m.charTop + Math.floor(m.charH / 2) - Math.floor(lw / 2), span, lw, fg);
      if (flags & OVERLINE) ops.front.push(left, top, span, lw, fg);
    }
    flush(this.cols);

    if (lineIndex === this.screen.cursorLine) this.cursor(ops, line, top);
    return ops;
  }

  private underline(out: number[], style: number, left: number, top: number, span: number, lw: number, color: Rgba) {
    const m = this.m;
    const bottom = top + m.cellH;
    const y = Math.min(top + m.charTop + m.charH - lw, bottom - lw);
    switch (style) {
      case 2:
        out.push(left, y, span, lw, color, left, Math.max(top, y - lw * 2), span, lw, color);
        break;
      case 3: {
        const amplitude = Math.max(1, lw);
        for (let px = 0; px < span; px++) {
          const dy = Math.round(Math.sin(((left + px) / m.cellW) * Math.PI * 2) * amplitude);
          out.push(left + px, Math.min(bottom - lw, Math.max(top, y - amplitude + dy)), 1, lw, color);
        }
        break;
      }
      case 4:
        for (let px = 0; px < span; px += lw * 2) out.push(left + px, y, Math.min(lw, span - px), lw, color);
        break;
      case 5: {
        const dash = Math.max(2, Math.floor(m.cellW * 0.6));
        for (let px = 0; px < span; px += m.cellW) out.push(left + px, y, Math.min(dash, span - px), lw, color);
        break;
      }
      default:
        out.push(left, y, span, lw, color);
    }
  }

  private cursor(ops: RowOps, line: Line, top: number) {
    if (!this.screen.cursorVisible) return;
    const m = this.m;
    const x = Math.min(this.screen.cursorX, this.cols - 1);
    const width = Math.max(1, x * CELL < line.data.length ? cellWidth(line, x) : 1);
    const left = x * m.cellW;
    const span = m.cellW * width;
    const thin = Math.max(1, Math.round(m.dpr));
    const color = this.cursorColor;
    // A program may ask for its own shape (DECSCUSR); 0 keeps the one of the settings.
    const asked = this.screen.cursorStyle;
    const style = !this.focused ? "outline" : asked === 0 ? this.options.cursorStyle : asked <= 2 ? "block" : asked <= 4 ? "underline" : "bar";
    const blinks = asked === 0 ? this.options.cursorBlink : asked % 2 === 1;
    if (this.focused && blinks && !this.blinkOn) return;
    switch (style) {
      case "bar":
        ops.front.push(left, top, thin, m.cellH, color);
        return;
      case "underline":
        ops.front.push(left, top + m.cellH - thin * 2, span, thin * 2, color);
        return;
      case "outline":
        ops.front.push(left, top, span, thin, color, left, top + m.cellH - thin, span, thin, color, left, top, thin, m.cellH, color, left + span - thin, top, thin, m.cellH, color);
        return;
      default: {
        ops.front.push(left, top, span, m.cellH, color);
        const text = cellText(line, x);
        if (text && text !== " ") {
          const flags = x * CELL < line.data.length ? line.data[x * CELL + 1] >>> 8 : 0;
          const glyph: GlyphOp = { chars: text, bold: !!(flags & BOLD), italic: !!(flags & ITALIC), cells: width, x: left, y: top, color: this.accent };
          ops.over.push(glyph);
        }
      }
    }
  }

  private restartBlink() {
    clearInterval(this.blinkTimer);
    this.blinkOn = true;
    if (!this.disposed && this.focused) {
      this.blinkTimer = window.setInterval(() => {
        this.blinkOn = !this.blinkOn;
        this.requestRender();
      }, BLINK_MS);
    }
    this.requestRender();
  }

  /** The input element follows the cursor, so an input method opens its window there. */
  private placeTextarea() {
    const y = this.screen.cursorLine - this.top;
    if (y < 0 || y >= this.rows) return;
    this.textarea.style.left = `${this.screen.cursorX * this.cssCellW}px`;
    this.textarea.style.top = `${y * this.cssCellH}px`;
    this.textarea.style.height = `${this.cssCellH}px`;
  }

  // --- Input -----------------------------------------------------------------------------

  focus() {
    this.textarea.focus({ preventScroll: true });
  }

  private send(data: string) {
    if (!data) return;
    this.restartBlink();
    this.onData(data);
  }

  /** Text typed or pasted by the user: the screen goes back to the bottom. */
  private sendInput(data: string) {
    if (!this.follow) this.scrollToBottom();
    this.send(data);
  }

  paste(text: string) {
    if (!text) return;
    this.sendInput(pasteText(text, this.screen.bracketedPaste));
  }

  private listen() {
    const on = <K extends keyof HTMLElementEventMap>(el: HTMLElement | Window, type: K | string, fn: (e: any) => void, opts?: AddEventListenerOptions) => {
      el.addEventListener(type, fn, opts);
      this.cleanups.push(() => el.removeEventListener(type, fn, opts));
    };
    const ta = this.textarea;

    on(ta, "keydown", (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || this.keyFilter(e)) return;
      // Shift with the page keys scrolls the history of the normal screen.
      if (e.shiftKey && !e.ctrlKey && !e.altKey && !this.screen.altActive) {
        if (e.key === "PageUp" || e.key === "PageDown") {
          e.preventDefault();
          this.scrollLines((e.key === "PageUp" ? -1 : 1) * Math.max(1, this.rows - 1));
          return;
        }
      }
      const seq = encodeKey(e, this.screen);
      if (seq !== null) {
        e.preventDefault();
        this.sendInput(seq);
      }
    });
    on(ta, "compositionstart", () => (this.composing = true));
    on(ta, "compositionend", (e: CompositionEvent) => {
      this.composing = false;
      ta.value = "";
      if (e.data) this.sendInput(e.data);
    });
    on(ta, "input", (e: InputEvent) => {
      if (this.composing || e.isComposing) return;
      const text = ta.value;
      ta.value = "";
      if (text) this.sendInput(text.replace(/\n/g, "\r"));
    });
    on(ta, "paste", (e: ClipboardEvent) => {
      e.preventDefault();
      this.paste(e.clipboardData?.getData("text/plain") ?? "");
    });
    on(ta, "focus", () => {
      this.focused = true;
      if (this.screen.focusEvents) this.send("\x1b[I");
      this.restartBlink();
    });
    on(ta, "blur", () => {
      this.focused = false;
      if (this.screen.focusEvents) this.send("\x1b[O");
      this.restartBlink();
    });

    on(this.viewport, "scroll", () => {
      if (this.ignoreScroll) {
        this.ignoreScroll = false;
        return;
      }
      const maxTop = Math.max(0, this.screen.lines.length - this.rows);
      this.top = Math.min(maxTop, Math.round(this.viewport.scrollTop / this.cssCellH));
      this.follow = this.top >= maxTop;
      this.requestRender();
    });
    on(this.viewport, "wheel", (e: WheelEvent) => this.wheel(e), { passive: false });
    on(this.viewport, "mousedown", (e: MouseEvent) => this.mouseDown(e));
    on(this.viewport, "mousemove", (e: MouseEvent) => this.hover(e));
    on(this.viewport, "mouseleave", () => this.setHover(null));
    on(window, "mousemove", (e: MouseEvent) => this.mouseMove(e));
    on(window, "mouseup", (e: MouseEvent) => this.mouseUp(e));

    // Fonts load lazily: measure again with the real one, and on a change of screen scale.
    const fontsDone = () => this.remeasure();
    document.fonts?.addEventListener("loadingdone", fontsDone);
    this.cleanups.push(() => document.fonts?.removeEventListener("loadingdone", fontsDone));
    const watchScale = () => {
      const query = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      const changed = () => {
        query.removeEventListener("change", changed);
        this.remeasure();
        watchScale();
      };
      query.addEventListener("change", changed);
      this.cleanups.push(() => query.removeEventListener("change", changed));
    };
    watchScale();
  }

  // --- Mouse -----------------------------------------------------------------------------

  private cellAt(e: MouseEvent, clamp = true): { x: number; y: number } {
    const rect = this.root.getBoundingClientRect();
    let x = Math.floor((e.clientX - rect.left) / this.cssCellW);
    let y = Math.floor((e.clientY - rect.top) / this.cssCellH);
    if (clamp) {
      x = Math.min(this.cols - 1, Math.max(0, x));
      y = Math.min(this.rows - 1, Math.max(0, y));
    }
    return { x, y };
  }

  /** Programs that asked for the mouse get it, unless Shift is held to select. */
  private reportsMouse(e: MouseEvent): boolean {
    return this.screen.mouse !== Mouse.Off && !e.shiftKey;
  }

  private report(button: number, x: number, y: number, release: boolean, e: MouseEvent | WheelEvent) {
    let b = button;
    if (e.shiftKey) b |= 4;
    if (e.altKey || e.metaKey) b |= 8;
    if (e.ctrlKey) b |= 16;
    let seq: string;
    switch (this.screen.mouseEncoding) {
      case MouseEncoding.Sgr:
        seq = `\x1b[<${b};${x + 1};${y + 1}${release ? "m" : "M"}`;
        break;
      case MouseEncoding.Urxvt:
        seq = `\x1b[${32 + (release ? 3 : b)};${x + 1};${y + 1}M`;
        break;
      default: {
        const code = release ? 3 | (b & ~3 & ~64) : b;
        const limit = this.screen.mouseEncoding === MouseEncoding.Utf8 ? 2015 : 223;
        if (x + 1 > limit || y + 1 > limit) return;
        seq = `\x1b[M${String.fromCharCode(32 + code)}${String.fromCharCode(33 + x)}${String.fromCharCode(33 + y)}`;
      }
    }
    if (seq === this.lastReported && (button & 32)) return;
    this.lastReported = seq;
    this.send(seq);
  }

  private mouseDown(e: MouseEvent) {
    this.focus();
    e.preventDefault();
    const { x, y } = this.cellAt(e);
    if (this.reportsMouse(e)) {
      if (e.button > 2) return;
      this.mouseButtons |= 1 << e.button;
      this.report(e.button, x, y, false, e);
      return;
    }
    if (e.button !== 0) return;
    const pos = { x, line: this.top + y };
    const mode = (Math.min(3, Math.max(1, e.detail)) as 1 | 2 | 3);
    this.dragging = { anchor: pos, mode, column: e.altKey, moved: false };
    if (mode === 1) {
      if (this.selection) {
        this.selection = null;
        this.onSelectionChange();
      }
    } else {
      this.extendSelection(pos);
    }
    this.requestRender();
  }

  private mouseMove(e: MouseEvent) {
    this.lastMouse = { x: e.clientX, y: e.clientY };
    if (this.mouseButtons && this.screen.mouse >= Mouse.Button) {
      const { x, y } = this.cellAt(e);
      const button = this.mouseButtons & 1 ? 0 : this.mouseButtons & 2 ? 1 : 2;
      this.report(button | 32, x, y, false, e);
      return;
    }
    if (!this.dragging) return;
    const { x, y } = this.cellAt(e, false);
    // Dragging beyond the top or the bottom scrolls.
    if (y < 0 || y >= this.rows) {
      if (!this.dragTimer) {
        this.dragTimer = window.setInterval(() => {
          const pos = this.cellAt({ clientX: this.lastMouse.x, clientY: this.lastMouse.y } as MouseEvent, false);
          if (pos.y < 0) this.scrollLines(-1);
          else if (pos.y >= this.rows) this.scrollLines(1);
          else return;
          this.extendSelection({ x: Math.min(this.cols, Math.max(0, pos.x)), line: this.top + Math.min(this.rows - 1, Math.max(0, pos.y)) });
        }, 60);
      }
    } else if (this.dragTimer) {
      clearInterval(this.dragTimer);
      this.dragTimer = 0;
    }
    const cx = Math.min(this.cols, Math.max(0, x));
    const cy = Math.min(this.rows - 1, Math.max(0, y));
    this.dragging.moved = true;
    this.extendSelection({ x: cx, line: this.top + cy });
  }

  private mouseUp(e: MouseEvent) {
    if (this.mouseButtons) {
      const { x, y } = this.cellAt(e);
      if (this.screen.mouse !== Mouse.Press) this.report(e.button, x, y, true, e);
      this.mouseButtons &= ~(1 << e.button);
      return;
    }
    clearInterval(this.dragTimer);
    this.dragTimer = 0;
    const drag = this.dragging;
    this.dragging = null;
    if (!drag || e.button !== 0) return;
    // A plain click on a link opens it.
    if (!drag.moved && drag.mode === 1 && this.hoverLink) {
      this.onOpenLink(this.hoverLink.url);
      return;
    }
    if (this.selection) this.onSelectionChange();
  }

  private wheel(e: WheelEvent) {
    const lines = e.deltaMode === 1 ? e.deltaY : e.deltaY / this.cssCellH;
    const steps = Math.max(1, Math.round(Math.abs(lines)));
    if (this.reportsMouse(e)) {
      e.preventDefault();
      const { x, y } = this.cellAt(e);
      for (let i = 0; i < Math.min(steps, 10); i++) this.report(e.deltaY < 0 ? 64 : 65, x, y, false, e);
      return;
    }
    if (this.screen.altActive) {
      e.preventDefault();
      if (this.screen.altScroll) {
        const key = e.deltaY < 0 ? "A" : "B";
        const seq = (this.screen.appCursor ? "\x1bO" : "\x1b[") + key;
        this.send(seq.repeat(Math.min(steps, 10)));
      }
    }
    // Otherwise the viewport scrolls by itself.
  }

  // --- Selection -------------------------------------------------------------------------

  private lineAt(index: number): Line {
    return this.screen.lines[index] ?? EMPTY;
  }

  private isWordChar(line: Line, x: number): boolean {
    const t = cellText(line, x);
    return t !== "" && !WORD_SEPARATORS.includes(t);
  }

  private wordBounds(pos: Pos): [Pos, Pos] {
    const line = this.lineAt(pos.line);
    if (!this.isWordChar(line, pos.x)) return [pos, { x: pos.x + 1, line: pos.line }];
    let a = pos.x;
    let b = pos.x;
    while (a > 0 && (this.isWordChar(line, a - 1) || cellWidth(line, a - 1) === 0)) a--;
    while (b < this.cols - 1 && (this.isWordChar(line, b + 1) || cellWidth(line, b + 1) === 0)) b++;
    return [{ x: a, line: pos.line }, { x: b + 1, line: pos.line }];
  }

  /** The whole logical line: wrapped rows belong to it. */
  private lineBounds(pos: Pos): [Pos, Pos] {
    let a = pos.line;
    let b = pos.line;
    while (a > 0 && this.lineAt(a - 1).wrapped) a--;
    while (this.lineAt(b).wrapped && b < this.screen.lines.length - 1) b++;
    return [{ x: 0, line: a }, { x: this.cols, line: b }];
  }

  private extendSelection(head: Pos) {
    const drag = this.dragging;
    if (!drag) return;
    let start: Pos;
    let end: Pos;
    if (drag.mode === 1) {
      [start, end] = this.ordered(drag.anchor, head);
      // A click and release on the same cell selects nothing.
      if (start.line === end.line && start.x === end.x) {
        this.selection = null;
        this.requestRender();
        return;
      }
    } else {
      const bounds = drag.mode === 2 ? (p: Pos) => this.wordBounds(p) : (p: Pos) => this.lineBounds(p);
      const [a1, a2] = bounds(drag.anchor);
      const [h1, h2] = bounds({ x: Math.min(head.x, this.cols - 1), line: head.line });
      [start] = this.ordered(a1, h1);
      [, end] = this.ordered(a2, h2);
    }
    this.selection = { start, end, column: drag.column };
    this.requestRender();
  }

  hasSelection(): boolean {
    return this.selection !== null;
  }

  clearSelection() {
    if (!this.selection) return;
    this.selection = null;
    this.requestRender();
    this.onSelectionChange();
  }

  getSelection(): string {
    const s = this.selection;
    if (!s) return "";
    const [a, b] = this.ordered(s.start, s.end);
    let out = "";
    for (let i = a.line; i <= b.line; i++) {
      const line = this.lineAt(i);
      const from = s.column ? Math.min(s.start.x, s.end.x) : i === a.line ? a.x : 0;
      const to = s.column ? Math.max(s.start.x, s.end.x) : i === b.line ? b.x : this.cols;
      let text = "";
      for (let x = from; x < Math.min(to, line.data.length / CELL); x++) text += cellText(line, x);
      const continues = !s.column && line.wrapped && i < b.line;
      out += continues ? text : text.replace(/\s+$/, "");
      if (i < b.line && !continues) out += "\n";
    }
    return out;
  }

  /** Everything up to the last character with text. */
  selectAll() {
    const lines = this.screen.lines;
    let last = lines.length - 1;
    const width = (l: Line) => {
      let n = l.data.length / CELL;
      while (n > 0 && /^\s?$/.test(cellText(l, n - 1))) n--;
      return n;
    };
    while (last >= 0 && width(lines[last]) === 0) last--;
    if (last < 0) {
      this.clearSelection();
      return;
    }
    this.selection = { start: { x: 0, line: 0 }, end: { x: width(lines[last]), line: last }, column: false };
    this.requestRender();
    this.onSelectionChange();
  }

  // --- Links -----------------------------------------------------------------------------

  private hover(e: MouseEvent) {
    if (this.dragging) return;
    if (this.screen.mouse === Mouse.Any && !e.shiftKey) {
      const { x, y } = this.cellAt(e);
      this.report(35, x, y, false, e);
    }
    const { x, y } = this.cellAt(e);
    this.setHover(this.linkAt({ x, line: this.top + y }));
  }

  private setHover(link: TermView["hoverLink"]) {
    const same = link?.url === this.hoverLink?.url && link?.line === this.hoverLink?.line && link?.x1 === this.hoverLink?.x1;
    if (same) return;
    this.hoverLink = link;
    this.viewport.style.cursor = link ? "pointer" : "text";
    this.requestRender();
  }

  private linkAt(pos: Pos): TermView["hoverLink"] {
    const line = this.lineAt(pos.line);
    if (pos.x * CELL >= line.data.length) return null;
    // A hyperlink the program set (OSC 8).
    const id = line.data[pos.x * CELL + 5];
    if (id) {
      const url = this.screen.links.get(id);
      if (url) {
        let a = pos.x;
        let b = pos.x;
        while (a > 0 && line.data[(a - 1) * CELL + 5] === id) a--;
        while ((b + 1) * CELL < line.data.length && line.data[(b + 1) * CELL + 5] === id) b++;
        return { line: pos.line, x1: a, x2: b + 1, url };
      }
    }
    // A URL written as text.
    let text = "";
    const cols: number[] = [];
    for (let x = 0; x < line.data.length / CELL; x++) {
      const t = cellText(line, x);
      for (let i = 0; i < t.length; i++) cols.push(x);
      text += t;
    }
    for (const match of text.matchAll(URL_RE)) {
      let url = match[0].replace(/[.,;:!?)\]]+$/, "");
      const start = cols[match.index!];
      const end = cols[match.index! + url.length - 1] + 1;
      if (pos.x >= start && pos.x < end) {
        if (!url) return null;
        return { line: pos.line, x1: start, x2: end, url };
      }
    }
    return null;
  }

  // --- Search ----------------------------------------------------------------------------

  find(query: string, forward: boolean, caseSensitive = false): boolean {
    if (!query) {
      this.clearSearch();
      return false;
    }
    const needle = caseSensitive ? query : query.toLowerCase();
    const lines = this.screen.lines;
    const found: TermView["matches"] = [];
    for (let i = 0; i < lines.length && found.length < 2000; i++) {
      const line = lines[i];
      let text = "";
      const cols: number[] = [];
      for (let x = 0; x < line.data.length / CELL; x++) {
        const t = cellText(line, x);
        for (let k = 0; k < t.length; k++) cols.push(x);
        text += t;
      }
      const hay = caseSensitive ? text : text.toLowerCase();
      let at = hay.indexOf(needle);
      while (at >= 0) {
        const x = cols[at];
        const endX = cols[at + needle.length - 1] + 1;
        found.push({ line: i, x, length: endX - x });
        at = hay.indexOf(needle, at + Math.max(1, needle.length));
      }
    }
    const previous = this.matches[this.activeMatch];
    this.matches = found;
    if (!found.length) {
      this.activeMatch = -1;
      this.requestRender();
      return false;
    }
    // Next from the current match, or from the bottom of the screen going up.
    let index: number;
    if (previous) {
      const after = found.findIndex((m) => m.line > previous.line || (m.line === previous.line && m.x > previous.x));
      const before = found.length - 1 - [...found].reverse().findIndex((m) => m.line < previous.line || (m.line === previous.line && m.x < previous.x));
      index = forward ? (after < 0 ? 0 : after) : before >= found.length ? found.length - 1 : before;
    } else {
      const bottom = this.top + this.rows;
      const lastAbove = found.length - 1 - [...found].reverse().findIndex((m) => m.line < bottom);
      index = forward ? found.findIndex((m) => m.line >= this.top) : lastAbove;
      if (index < 0 || index >= found.length) index = forward ? 0 : found.length - 1;
    }
    this.activeMatch = index;
    const m = found[index];
    if (m.line < this.top || m.line >= this.top + this.rows) this.scrollLines(m.line - this.top - Math.floor(this.rows / 2));
    this.requestRender();
    return true;
  }

  clearSearch() {
    this.matches = [];
    this.activeMatch = -1;
    this.requestRender();
  }

  // --- Images (kitty graphics protocol) ----------------------------------------------------

  image(cmd: ImageCommand, pixels: Uint8Array) {
    switch (cmd.a) {
      case "t":
      case "T":
        this.storeImage(cmd, pixels);
        if (cmd.a === "T") this.place(cmd);
        break;
      case "p":
        this.place(cmd);
        break;
      case "d":
        this.deleteImages(cmd);
        break;
    }
  }

  private storeImage(cmd: ImageCommand, pixels: Uint8Array) {
    for (const p of this.placements.filter((p) => p.image === cmd.i)) this.dropPlacement(p);
    const image = { source: null as CanvasImageSource | null, width: cmd.w ?? 0, height: cmd.h ?? 0, ready: Promise.resolve() };
    if (cmd.fmt === "png") {
      const url = URL.createObjectURL(new Blob([pixels.slice()], { type: "image/png" }));
      const img = new Image();
      img.src = url;
      image.ready = img
        .decode()
        .then(() => {
          image.source = img;
          image.width = img.naturalWidth;
          image.height = img.naturalHeight;
        })
        .catch(() => {})
        .finally(() => URL.revokeObjectURL(url));
    } else if (image.width && image.height) {
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      canvas.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(pixels.slice().buffer), image.width, image.height), 0, 0);
      image.source = canvas;
    }
    if (this.images.size > 512) this.images.clear();
    this.images.set(cmd.i, image);
  }

  private place(cmd: ImageCommand) {
    const image = this.images.get(cmd.i);
    if (!image) return;
    const el = document.createElement("canvas");
    el.style.cssText = "position:absolute;display:none";
    this.imageLayer.appendChild(el);
    const placement = {
      image: cmd.i,
      id: cmd.p ?? 0,
      line: cmd.line ?? 0,
      col: cmd.col ?? 0,
      cols: Math.max(1, cmd.cols ?? 1),
      rows: Math.max(1, cmd.rows ?? 1),
      alt: !!cmd.alt,
      crop: [cmd.x ?? 0, cmd.y ?? 0, cmd.sw ?? 0, cmd.sh ?? 0] as [number, number, number, number],
      ox: cmd.ox ?? 0,
      oy: cmd.oy ?? 0,
      el,
    };
    this.placements.push(placement);
    void image.ready.then(() => {
      this.drawPlacement(placement);
      this.requestRender();
    });
  }

  private drawPlacement(p: TermView["placements"][number]) {
    const image = this.images.get(p.image);
    if (!image?.source) return;
    const dpr = this.m.dpr;
    const w = p.cols * this.cssCellW;
    const h = p.rows * this.cssCellH;
    const [cx, cy, cw, ch] = p.crop;
    const sw = cw || image.width - cx;
    const sh = ch || image.height - cy;
    p.el.style.width = `${w}px`;
    p.el.style.height = `${h}px`;
    p.el.width = Math.max(1, Math.round(w * dpr));
    p.el.height = Math.max(1, Math.round(h * dpr));
    const ctx = p.el.getContext("2d")!;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.clearRect(0, 0, p.el.width, p.el.height);
    if (sw > 0 && sh > 0) ctx.drawImage(image.source, cx, cy, sw, sh, 0, 0, p.el.width, p.el.height);
  }

  private relayoutImages() {
    for (const p of this.placements) this.drawPlacement(p);
    this.requestRender();
  }

  private positionImages() {
    for (const p of this.placements) {
      const row = p.line - this.top;
      const shown = p.alt === this.screen.altActive && row + p.rows > 0 && row < this.rows;
      if (!shown) {
        p.el.style.display = "none";
        continue;
      }
      p.el.style.display = "block";
      p.el.style.left = `${p.col * this.cssCellW + p.ox}px`;
      p.el.style.top = `${row * this.cssCellH + p.oy}px`;
    }
  }

  private dropPlacement(p: TermView["placements"][number]) {
    p.el.remove();
    this.placements = this.placements.filter((q) => q !== p);
  }

  private deleteImages(cmd: ImageCommand) {
    const mode = cmd.d ?? "a";
    const kind = mode.toLowerCase();
    const free = mode !== kind;
    const alt = cmd.alt ?? this.screen.altActive;
    if (kind === "a") {
      for (const p of this.placements.filter((p) => p.alt === alt)) this.dropPlacement(p);
    } else if (kind === "i") {
      for (const p of this.placements.filter((p) => p.image === cmd.i && (!cmd.p || p.id === cmd.p))) this.dropPlacement(p);
    } else {
      return;
    }
    if (free) {
      for (const id of [...this.images.keys()]) {
        if (!this.placements.some((p) => p.image === id) && (kind === "a" || id === cmd.i)) this.images.delete(id);
      }
    }
    this.requestRender();
  }

  // ---------------------------------------------------------------------------------------

  dispose() {
    this.disposed = true;
    cancelAnimationFrame(this.frame);
    clearInterval(this.blinkTimer);
    clearInterval(this.dragTimer);
    for (const c of this.cleanups) c();
    this.painter.dispose();
    this.root.remove();
  }
}
