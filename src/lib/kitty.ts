// Draws the images of the kitty graphics protocol over a terminal.
//
// The backend (src-tauri/src/kitty.rs) takes the graphics commands out of the
// shell's output and sends them as frames next to the text, in order. Here each
// image is kept by id and each placement is a canvas tied to the line where the
// cursor was, so it scrolls with the text. The canvas is as large as the cells
// it covers, with the browser scaling the original pixels: that is why the
// result is as sharp as in Ghostty.

import type { IMarker, Terminal } from "@xterm/xterm";

/** A graphics command as the backend sends it. */
export interface Command {
  a: "t" | "T" | "p" | "d";
  i: number;
  fmt?: "png" | "rgba";
  w?: number;
  h?: number;
  p?: number;
  c?: number;
  r?: number;
  x?: number;
  y?: number;
  sw?: number;
  sh?: number;
  ox?: number;
  oy?: number;
  z?: number;
  C?: number;
  d?: string;
}

interface Stored {
  source: CanvasImageSource | null;
  width: number;
  height: number;
  /** Settles when the pixels are decoded. */
  ready: Promise<void>;
}

interface Placement {
  image: number;
  id: number;
  marker: IMarker;
  col: number;
  /** Cells it was asked to cover; 0 when it follows the size of the image. */
  cols: number;
  rows: number;
  crop: { x: number; y: number; w: number; h: number };
  ox: number;
  oy: number;
  alt: boolean;
  el: HTMLCanvasElement;
}

export class Kitty {
  private images = new Map<number, Stored>();
  private places: Placement[] = [];
  private layer: HTMLDivElement;
  private frame = 0;

  constructor(private term: Terminal) {
    const screen = term.element!.querySelector(".xterm-screen") as HTMLElement;
    this.layer = document.createElement("div");
    this.layer.style.cssText = "position:absolute;inset:0;pointer-events:none;overflow:hidden;z-index:2";
    screen.appendChild(this.layer);

    term.onScroll(() => this.schedule());
    term.onRender(() => this.schedule());
    term.onResize(() => this.relayout());
    // Clearing the screen takes its images with it.
    term.parser.registerCsiHandler({ final: "J" }, (params) => {
      const mode = (params[0] as number) ?? 0;
      if (mode === 2 || mode === 3) this.clear(true);
      return false;
    });
  }

  /** The size of a cell in CSS pixels. */
  private cell() {
    const screen = this.layer.parentElement!;
    return { w: screen.clientWidth / this.term.cols, h: screen.clientHeight / this.term.rows };
  }

  /** Wait until everything written before has been parsed, so the cursor is where the program left it. */
  handle(cmd: Command, pixels: Uint8Array): void {
    switch (cmd.a) {
      case "t":
      case "T":
        this.store(cmd, pixels);
        if (cmd.a === "T") this.place(cmd);
        break;
      case "p":
        this.place(cmd);
        break;
      case "d":
        this.remove(cmd);
        break;
    }
  }

  private store(cmd: Command, pixels: Uint8Array) {
    const image: Stored = { source: null, width: cmd.w ?? 0, height: cmd.h ?? 0, ready: Promise.resolve() };
    const old = this.images.get(cmd.i);
    if (old) this.places.filter((p) => p.image === cmd.i).forEach((p) => this.drop(p));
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
        .finally(() => URL.revokeObjectURL(url));
    } else {
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      canvas.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(pixels.slice().buffer), image.width, image.height), 0, 0);
      image.source = canvas;
    }
    this.images.set(cmd.i, image);
  }

  private place(cmd: Command) {
    const image = this.images.get(cmd.i);
    if (!image) return;
    const buffer = this.term.buffer.active;
    const marker = this.term.registerMarker(0);
    if (!marker) return;

    const el = document.createElement("canvas");
    el.style.cssText = "position:absolute;display:none";
    this.layer.appendChild(el);
    const place: Placement = {
      image: cmd.i,
      id: cmd.p ?? 0,
      marker,
      col: buffer.cursorX,
      cols: cmd.c ?? 0,
      rows: cmd.r ?? 0,
      crop: { x: cmd.x ?? 0, y: cmd.y ?? 0, w: cmd.sw ?? 0, h: cmd.sh ?? 0 },
      ox: cmd.ox ?? 0,
      oy: cmd.oy ?? 0,
      alt: buffer.type === "alternate",
      el,
    };
    this.places.push(place);
    marker.onDispose(() => this.drop(place));

    // The cursor goes to the end of the image unless the program asked it not to (C=1).
    if (!cmd.C) {
      const size = this.size(place, image.width ? image : { ...image, width: 1, height: 1 });
      if (size.rows > 1) this.term.write("\n".repeat(size.rows - 1));
      if (size.cols > 0) this.term.write(`\x1b[${size.cols}C`);
    }

    void image.ready.then(() => {
      this.draw(place);
      this.schedule();
    });
  }

  /** The cells a placement covers. */
  private size(place: Placement, image: { width: number; height: number }) {
    const cell = this.cell();
    const sw = place.crop.w || image.width - place.crop.x;
    const sh = place.crop.h || image.height - place.crop.y;
    let cols = place.cols;
    let rows = place.rows;
    const dpr = window.devicePixelRatio || 1;
    if (!cols && !rows) {
      cols = Math.max(1, Math.ceil(sw / dpr / cell.w));
      rows = Math.max(1, Math.ceil(sh / dpr / cell.h));
    } else if (!cols) {
      cols = Math.max(1, Math.ceil(((rows * cell.h * sw) / sh) / cell.w));
    } else if (!rows) {
      rows = Math.max(1, Math.ceil(((cols * cell.w * sh) / sw) / cell.h));
    }
    return { cols, rows, sw, sh };
  }

  /** Paint the image into its canvas, at the size of its cells. */
  private draw(place: Placement) {
    const image = this.images.get(place.image);
    if (!image?.source) return;
    const cell = this.cell();
    const { cols, rows, sw, sh } = this.size(place, image);
    const dpr = window.devicePixelRatio || 1;
    const el = place.el;
    const w = cols * cell.w;
    const h = rows * cell.h;
    el.style.width = `${w}px`;
    el.style.height = `${h}px`;
    el.width = Math.max(1, Math.round(w * dpr));
    el.height = Math.max(1, Math.round(h * dpr));
    const ctx = el.getContext("2d")!;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.clearRect(0, 0, el.width, el.height);
    ctx.drawImage(image.source, place.crop.x, place.crop.y, sw, sh, 0, 0, el.width, el.height);
  }

  private relayout() {
    for (const place of this.places) this.draw(place);
    this.schedule();
  }

  private schedule() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.position();
    });
  }

  /** Put every canvas on the row of its marker. */
  private position() {
    const cell = this.cell();
    const buffer = this.term.buffer.active;
    for (const place of this.places) {
      const shown = place.alt === (buffer.type === "alternate") && !place.marker.isDisposed;
      const row = place.marker.line - buffer.viewportY;
      const el = place.el;
      if (!shown || row * cell.h + el.offsetHeight < 0 || row >= this.term.rows) {
        el.style.display = "none";
        continue;
      }
      el.style.display = "block";
      el.style.left = `${place.col * cell.w + place.ox}px`;
      el.style.top = `${row * cell.h + place.oy}px`;
    }
  }

  private drop(place: Placement) {
    place.el.remove();
    this.places = this.places.filter((p) => p !== place);
  }

  /** Delete placements (and, with an upper-case mode, the images themselves). */
  private remove(cmd: Command) {
    const mode = cmd.d ?? "a";
    const free = mode === mode.toUpperCase();
    const kind = mode.toLowerCase();
    const alt = this.term.buffer.active.type === "alternate";
    if (kind === "a") {
      this.places.filter((p) => p.alt === alt).forEach((p) => this.drop(p));
    } else if (kind === "i") {
      this.places.filter((p) => p.image === cmd.i && (!cmd.p || p.id === cmd.p)).forEach((p) => this.drop(p));
    } else {
      return;
    }
    if (free) {
      for (const id of [...this.images.keys()]) {
        if (!this.places.some((p) => p.image === id) && (kind === "a" || id === cmd.i)) this.images.delete(id);
      }
    }
  }

  /** Remove the placements of the screen in use. */
  clear(current: boolean) {
    const alt = this.term.buffer.active.type === "alternate";
    this.places.filter((p) => !current || p.alt === alt).forEach((p) => this.drop(p));
  }

  dispose() {
    cancelAnimationFrame(this.frame);
    this.places.forEach((p) => p.el.remove());
    this.places = [];
    this.images.clear();
    this.layer.remove();
  }
}
