// The painters of Soplos Terminal: they draw rows of cells (backgrounds, glyphs, lines and the
// cursor) with WebGL2 where the machine has a GPU and with a 2D canvas where it has not. What
// goes in each row is decided by the view (src/lib/term/view.ts).
//
// The window is transparent: a cell is only painted when it really has a background colour
// (an SGR colour, inverse video, the selection or a search match). Everything else stays
// transparent and shows the window behind it.

export type Backend = "webgl" | "canvas";

/** Glyphs sit on this baseline, at the bottom of the character box. */
const TEXT_BASELINE: CanvasTextBaseline = "ideographic";

// ---------------------------------------------------------------------------------------------
// What a row of the screen turns into: rectangles and glyphs, in device pixels.

/** A colour as 0xRRGGBBAA. */
export type Rgba = number;

export interface GlyphOp {
  /** Text of the cell (one grapheme). */
  chars: string;
  bold: boolean;
  italic: boolean;
  /** Width in cells (1, or 2 for wide characters). */
  cells: number;
  /** Top-left corner of the cell. */
  x: number;
  y: number;
  color: Rgba;
}

export interface RowOps {
  /** Backgrounds: x, y, w, h, colour, five numbers per rectangle. */
  back: number[];
  text: GlyphOp[];
  /** Lines (underline, strikethrough, overline) and the cursor, drawn over the text. */
  front: number[];
  /** Text drawn again over the block cursor, in the accent colour. */
  over: GlyphOp[];
}

export const emptyRow = (): RowOps => ({ back: [], text: [], front: [], over: [] });

export interface Metrics {
  dpr: number;
  cellW: number;
  cellH: number;
  charW: number;
  charH: number;
  charTop: number;
  charLeft: number;
  fontSize: number;
  fontFamily: string;
  fontWeight: string;
  fontWeightBold: string;
}

// ---------------------------------------------------------------------------------------------
// Glyphs: drawn once in white into a bitmap, then tinted when they are painted.

interface Raster {
  image: ImageData;
  /** Where the bitmap goes relative to the top-left corner of the cell. */
  offsetX: number;
  offsetY: number;
  /** A colour glyph (emoji) keeps its own colours. */
  colored: boolean;
}

class Rasterizer {
  private canvas = document.createElement("canvas");
  private ctx = this.canvas.getContext("2d", { willReadFrequently: true })!;
  private cache = new Map<string, Raster | null>();

  constructor(private m: Metrics) {}

  reset(m: Metrics) {
    this.m = m;
    this.cache.clear();
  }

  get(chars: string, bold: boolean, italic: boolean, cells: number): Raster | null {
    const key = `${bold ? 1 : 0}${italic ? 1 : 0}${cells}${chars}`;
    let found = this.cache.get(key);
    if (found === undefined) {
      if (this.cache.size > 6000) this.cache.clear();
      found = this.draw(chars, bold, italic, cells);
      this.cache.set(key, found);
    }
    return found;
  }

  private draw(chars: string, bold: boolean, italic: boolean, cells: number): Raster | null {
    const m = this.m;
    const pad = Math.ceil(m.cellH / 2);
    const w = m.cellW * cells + pad * 2;
    const h = m.cellH + pad * 2;
    if (this.canvas.width < w || this.canvas.height < h) {
      this.canvas.width = Math.max(this.canvas.width, w);
      this.canvas.height = Math.max(this.canvas.height, h);
    }
    const ctx = this.ctx;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = "#ffffff";
    ctx.strokeStyle = "#ffffff";

    const code = chars.codePointAt(0) ?? 0;
    const custom = chars.length <= 2 && drawCustomGlyph(ctx, code, pad, pad, m.cellW * cells, m.cellH, m.dpr);
    if (!custom) {
      const weight = bold ? m.fontWeightBold : m.fontWeight;
      ctx.font = `${italic ? "italic " : ""}${weight} ${m.fontSize * m.dpr}px ${m.fontFamily}`;
      ctx.textBaseline = TEXT_BASELINE;
      ctx.fillText(chars, pad + m.charLeft, pad + m.charTop + m.charH);
    }

    const image = ctx.getImageData(0, 0, w, h);
    const data = image.data;
    let empty = true;
    let colored = false;
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] === 0) continue;
      empty = false;
      const r = data[i];
      const g = data[i + 1];
      const b = data[i + 2];
      if (Math.abs(r - g) > 16 || Math.abs(g - b) > 16) {
        colored = true;
        break;
      }
    }
    if (empty) return null;
    return { image, offsetX: -pad, offsetY: -pad, colored };
  }
}

/**
 * Box drawing, block elements and powerline separators are drawn as shapes that fill the cell
 * exactly, so lines join from one cell to the next whatever the font. Returns false for any
 * other character.
 */
function drawCustomGlyph(ctx: CanvasRenderingContext2D, code: number, x: number, y: number, w: number, h: number, dpr: number): boolean {
  // Block elements.
  const block = BLOCKS[code];
  if (block) {
    for (const [bx, by, bw, bh] of block) {
      ctx.fillRect(x + Math.round(bx * w), y + Math.round(by * h), Math.round((bx + bw) * w) - Math.round(bx * w), Math.round((by + bh) * h) - Math.round(by * h));
    }
    return true;
  }
  if (code >= 0x2591 && code <= 0x2593) {
    ctx.globalAlpha = (code - 0x2590) * 0.25;
    ctx.fillRect(x, y, w, h);
    ctx.globalAlpha = 1;
    return true;
  }

  // Box drawing lines: weight of the arm going up, right, down and left.
  const arms = BOX[code];
  if (arms) {
    const light = Math.max(1, Math.round(dpr));
    const heavy = light * 2;
    const cx = x + Math.floor(w / 2);
    const cy = y + Math.floor(h / 2);
    const [up, right, down, left] = arms;
    const thick = (k: number) => (k === 2 ? heavy : light);
    const vertical = (k: number, from: number, to: number) => {
      if (!k) return;
      if (k === 3) {
        ctx.fillRect(cx - light * 2, from, light, to - from);
        ctx.fillRect(cx + light, from, light, to - from);
      } else {
        const t = thick(k);
        ctx.fillRect(cx - Math.floor(t / 2), from, t, to - from);
      }
    };
    const horizontal = (k: number, from: number, to: number) => {
      if (!k) return;
      if (k === 3) {
        ctx.fillRect(from, cy - light * 2, to - from, light);
        ctx.fillRect(from, cy + light, to - from, light);
      } else {
        const t = thick(k);
        ctx.fillRect(from, cy - Math.floor(t / 2), to - from, t);
      }
    };
    // Arms overlap the centre so corners close without gaps.
    const reachV = Math.max(thick(left), thick(right), left === 3 || right === 3 ? light * 3 : 0);
    const reachH = Math.max(thick(up), thick(down), up === 3 || down === 3 ? light * 3 : 0);
    vertical(up, y, cy + Math.ceil(reachV / 2));
    vertical(down, cy - Math.floor(reachV / 2), y + h);
    horizontal(left, x, cx + Math.ceil(reachH / 2));
    horizontal(right, cx - Math.floor(reachH / 2), x + w);
    return true;
  }

  // Rounded corners.
  if (code >= 0x256d && code <= 0x2570) {
    const t = Math.max(1, Math.round(dpr));
    // Centre of the straight lines of the same weight, so the arc meets them.
    const cx = x + Math.floor(w / 2) - Math.floor(t / 2) + t / 2;
    const cy = y + Math.floor(h / 2) - Math.floor(t / 2) + t / 2;
    const r = Math.min(w, h) / 2;
    ctx.lineWidth = t;
    ctx.beginPath();
    if (code === 0x256d) { ctx.moveTo(cx, y + h); ctx.arcTo(cx, cy, x + w, cy, r); ctx.lineTo(x + w, cy); }
    if (code === 0x256e) { ctx.moveTo(cx, y + h); ctx.arcTo(cx, cy, x, cy, r); ctx.lineTo(x, cy); }
    if (code === 0x256f) { ctx.moveTo(cx, y); ctx.arcTo(cx, cy, x, cy, r); ctx.lineTo(x, cy); }
    if (code === 0x2570) { ctx.moveTo(cx, y); ctx.arcTo(cx, cy, x + w, cy, r); ctx.lineTo(x + w, cy); }
    ctx.stroke();
    return true;
  }

  // Powerline separators.
  if (code === 0xe0b0 || code === 0xe0b2) {
    ctx.beginPath();
    if (code === 0xe0b0) { ctx.moveTo(x, y); ctx.lineTo(x + w, y + h / 2); ctx.lineTo(x, y + h); }
    else { ctx.moveTo(x + w, y); ctx.lineTo(x, y + h / 2); ctx.lineTo(x + w, y + h); }
    ctx.closePath();
    ctx.fill();
    return true;
  }
  if (code === 0xe0b1 || code === 0xe0b3) {
    ctx.lineWidth = Math.max(1, Math.round(dpr));
    ctx.beginPath();
    if (code === 0xe0b1) { ctx.moveTo(x, y); ctx.lineTo(x + w, y + h / 2); ctx.lineTo(x, y + h); }
    else { ctx.moveTo(x + w, y); ctx.lineTo(x, y + h / 2); ctx.lineTo(x + w, y + h); }
    ctx.stroke();
    return true;
  }
  if (code === 0xe0b4 || code === 0xe0b6) {
    ctx.beginPath();
    if (code === 0xe0b4) ctx.ellipse(x, y + h / 2, w, h / 2, 0, -Math.PI / 2, Math.PI / 2);
    else ctx.ellipse(x + w, y + h / 2, w, h / 2, 0, Math.PI / 2, (Math.PI * 3) / 2);
    ctx.fill();
    return true;
  }
  return false;
}

/** Block elements as rectangles in fractions of the cell: x, y, w, h. */
const BLOCKS: Record<number, [number, number, number, number][]> = {
  0x2580: [[0, 0, 1, 1 / 2]],
  0x2581: [[0, 7 / 8, 1, 1 / 8]],
  0x2582: [[0, 6 / 8, 1, 2 / 8]],
  0x2583: [[0, 5 / 8, 1, 3 / 8]],
  0x2584: [[0, 1 / 2, 1, 1 / 2]],
  0x2585: [[0, 3 / 8, 1, 5 / 8]],
  0x2586: [[0, 2 / 8, 1, 6 / 8]],
  0x2587: [[0, 1 / 8, 1, 7 / 8]],
  0x2588: [[0, 0, 1, 1]],
  0x2589: [[0, 0, 7 / 8, 1]],
  0x258a: [[0, 0, 6 / 8, 1]],
  0x258b: [[0, 0, 5 / 8, 1]],
  0x258c: [[0, 0, 1 / 2, 1]],
  0x258d: [[0, 0, 3 / 8, 1]],
  0x258e: [[0, 0, 2 / 8, 1]],
  0x258f: [[0, 0, 1 / 8, 1]],
  0x2590: [[1 / 2, 0, 1 / 2, 1]],
  0x2594: [[0, 0, 1, 1 / 8]],
  0x2595: [[7 / 8, 0, 1 / 8, 1]],
  0x2596: [[0, 1 / 2, 1 / 2, 1 / 2]],
  0x2597: [[1 / 2, 1 / 2, 1 / 2, 1 / 2]],
  0x2598: [[0, 0, 1 / 2, 1 / 2]],
  0x2599: [[0, 0, 1 / 2, 1], [1 / 2, 1 / 2, 1 / 2, 1 / 2]],
  0x259a: [[0, 0, 1 / 2, 1 / 2], [1 / 2, 1 / 2, 1 / 2, 1 / 2]],
  0x259b: [[0, 0, 1, 1 / 2], [0, 1 / 2, 1 / 2, 1 / 2]],
  0x259c: [[0, 0, 1, 1 / 2], [1 / 2, 1 / 2, 1 / 2, 1 / 2]],
  0x259d: [[1 / 2, 0, 1 / 2, 1 / 2]],
  0x259e: [[1 / 2, 0, 1 / 2, 1 / 2], [0, 1 / 2, 1 / 2, 1 / 2]],
  0x259f: [[1 / 2, 0, 1 / 2, 1], [0, 1 / 2, 1 / 2, 1 / 2]],
};

/** Box drawing characters: weight of each arm, up, right, down, left (1 light, 2 heavy, 3 double). */
const BOX: Record<number, [number, number, number, number]> = {
  0x2500: [0, 1, 0, 1], 0x2501: [0, 2, 0, 2], 0x2502: [1, 0, 1, 0], 0x2503: [2, 0, 2, 0],
  0x250c: [0, 1, 1, 0], 0x250d: [0, 2, 1, 0], 0x250e: [0, 1, 2, 0], 0x250f: [0, 2, 2, 0],
  0x2510: [0, 0, 1, 1], 0x2511: [0, 0, 1, 2], 0x2512: [0, 0, 2, 1], 0x2513: [0, 0, 2, 2],
  0x2514: [1, 1, 0, 0], 0x2515: [1, 2, 0, 0], 0x2516: [2, 1, 0, 0], 0x2517: [2, 2, 0, 0],
  0x2518: [1, 0, 0, 1], 0x2519: [1, 0, 0, 2], 0x251a: [2, 0, 0, 1], 0x251b: [2, 0, 0, 2],
  0x251c: [1, 1, 1, 0], 0x251d: [1, 2, 1, 0], 0x2520: [2, 1, 2, 0], 0x2523: [2, 2, 2, 0],
  0x2524: [1, 0, 1, 1], 0x2525: [1, 0, 1, 2], 0x2528: [2, 0, 2, 1], 0x252b: [2, 0, 2, 2],
  0x252c: [0, 1, 1, 1], 0x252f: [0, 2, 1, 2], 0x2530: [0, 1, 2, 1], 0x2533: [0, 2, 2, 2],
  0x2534: [1, 1, 0, 1], 0x2537: [1, 2, 0, 2], 0x2538: [2, 1, 0, 1], 0x253b: [2, 2, 0, 2],
  0x253c: [1, 1, 1, 1], 0x253f: [1, 2, 1, 2], 0x2542: [2, 1, 2, 1], 0x254b: [2, 2, 2, 2],
  0x2550: [0, 3, 0, 3], 0x2551: [3, 0, 3, 0],
  0x2552: [0, 3, 1, 0], 0x2553: [0, 1, 3, 0], 0x2554: [0, 3, 3, 0],
  0x2555: [0, 0, 1, 3], 0x2556: [0, 0, 3, 1], 0x2557: [0, 0, 3, 3],
  0x2558: [1, 3, 0, 0], 0x2559: [3, 1, 0, 0], 0x255a: [3, 3, 0, 0],
  0x255b: [1, 0, 0, 3], 0x255c: [3, 0, 0, 1], 0x255d: [3, 0, 0, 3],
  0x255e: [1, 3, 1, 0], 0x255f: [3, 1, 3, 0], 0x2560: [3, 3, 3, 0],
  0x2561: [1, 0, 1, 3], 0x2562: [3, 0, 3, 1], 0x2563: [3, 0, 3, 3],
  0x2564: [0, 3, 1, 3], 0x2565: [0, 1, 3, 1], 0x2566: [0, 3, 3, 3],
  0x2567: [1, 3, 0, 3], 0x2568: [3, 1, 0, 1], 0x2569: [3, 3, 0, 3],
  0x256a: [1, 3, 1, 3], 0x256b: [3, 1, 3, 1], 0x256c: [3, 3, 3, 3],
  0x2574: [0, 0, 0, 1], 0x2575: [1, 0, 0, 0], 0x2576: [0, 1, 0, 0], 0x2577: [0, 0, 1, 0],
  0x2578: [0, 0, 0, 2], 0x2579: [2, 0, 0, 0], 0x257a: [0, 2, 0, 0], 0x257b: [0, 0, 2, 0],
  0x257c: [0, 2, 0, 1], 0x257d: [1, 0, 2, 0], 0x257e: [0, 1, 0, 2], 0x257f: [2, 0, 1, 0],
};

// ---------------------------------------------------------------------------------------------
// Painters: one per backend. Both take the rows built by the renderer.

export interface Painter {
  readonly canvas: HTMLCanvasElement;
  resize(width: number, height: number, m: Metrics): void;
  /** Paint the screen; `start`..`end` are the rows that changed. */
  paint(rows: RowOps[], start: number, end: number): void;
  reset(m: Metrics): void;
  dispose(): void;
}

const ATLAS_SIZE = 2048;

const RECT_VS = `#version 300 es
layout(location = 0) in vec2 a_unit;
layout(location = 1) in vec4 a_rect;
layout(location = 2) in vec4 a_color;
uniform vec2 u_size;
out vec4 v_color;
void main() {
  vec2 p = (a_rect.xy + a_unit * a_rect.zw) / u_size * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
  v_color = a_color;
}`;
const RECT_FS = `#version 300 es
precision mediump float;
in vec4 v_color;
out vec4 outColor;
void main() { outColor = v_color; }`;

const GLYPH_VS = `#version 300 es
layout(location = 0) in vec2 a_unit;
layout(location = 1) in vec4 a_rect;
layout(location = 2) in vec4 a_color;
layout(location = 3) in vec4 a_src;
layout(location = 4) in float a_colored;
uniform vec2 u_size;
uniform float u_atlas;
out vec4 v_color;
out vec2 v_uv;
out float v_colored;
void main() {
  vec2 p = (a_rect.xy + a_unit * a_rect.zw) / u_size * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
  v_uv = (a_src.xy + a_unit * a_src.zw) / u_atlas;
  v_color = a_color;
  v_colored = a_colored;
}`;
const GLYPH_FS = `#version 300 es
precision mediump float;
uniform sampler2D u_tex;
in vec4 v_color;
in vec2 v_uv;
in float v_colored;
out vec4 outColor;
void main() {
  vec4 t = texture(u_tex, v_uv);
  outColor = v_colored > 0.5 ? t * v_color.a : v_color * t.a;
}`;

interface Slot {
  x: number;
  y: number;
  w: number;
  h: number;
  offsetX: number;
  offsetY: number;
  colored: boolean;
}

export class WebglPainter implements Painter {
  readonly canvas = document.createElement("canvas");
  private gl: WebGL2RenderingContext;
  private rectProgram: WebGLProgram;
  private glyphProgram: WebGLProgram;
  private rectVao: WebGLVertexArrayObject;
  private glyphVao: WebGLVertexArrayObject;
  private rectBuffer: WebGLBuffer;
  private glyphBuffer: WebGLBuffer;
  private texture: WebGLTexture;
  private slots = new Map<string, Slot | null>();
  private shelfX = 0;
  private shelfY = 0;
  private shelfH = 0;
  /** The atlas filled up during this paint: paint again from an empty atlas. */
  private atlasReset = false;
  private rasterizer: Rasterizer;

  constructor(m: Metrics, onLoss: () => void) {
    const gl = this.canvas.getContext("webgl2", { antialias: false, depth: false, premultipliedAlpha: true, alpha: true });
    if (!gl) throw new Error("WebGL2 not available");
    this.gl = gl;
    this.canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault();
      onLoss();
    });
    this.rasterizer = new Rasterizer(m);
    this.rectProgram = this.program(RECT_VS, RECT_FS);
    this.glyphProgram = this.program(GLYPH_VS, GLYPH_FS);

    const unit = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, unit);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1]), gl.STATIC_DRAW);

    this.rectBuffer = gl.createBuffer()!;
    this.rectVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.rectVao);
    this.unitAttribute(unit);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.rectBuffer);
    this.instanceAttribute(1, 4, 8, 0);
    this.instanceAttribute(2, 4, 8, 4);

    this.glyphBuffer = gl.createBuffer()!;
    this.glyphVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.glyphVao);
    this.unitAttribute(unit);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.glyphBuffer);
    this.instanceAttribute(1, 4, 13, 0);
    this.instanceAttribute(2, 4, 13, 4);
    this.instanceAttribute(3, 4, 13, 8);
    this.instanceAttribute(4, 1, 13, 12);
    gl.bindVertexArray(null);

    this.texture = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, ATLAS_SIZE, ATLAS_SIZE, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  }

  private program(vs: string, fs: string): WebGLProgram {
    const gl = this.gl;
    const shader = (type: number, source: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, source);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader");
      return s;
    };
    const p = gl.createProgram()!;
    gl.attachShader(p, shader(gl.VERTEX_SHADER, vs));
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, fs));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? "program");
    return p;
  }

  private unitAttribute(buffer: WebGLBuffer) {
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  }

  private instanceAttribute(location: number, size: number, stride: number, offset: number) {
    const gl = this.gl;
    gl.enableVertexAttribArray(location);
    gl.vertexAttribPointer(location, size, gl.FLOAT, false, stride * 4, offset * 4);
    gl.vertexAttribDivisor(location, 1);
  }

  resize(width: number, height: number, m: Metrics) {
    this.canvas.width = width;
    this.canvas.height = height;
    this.reset(m);
  }

  reset(m: Metrics) {
    this.rasterizer.reset(m);
    this.clearAtlas();
  }

  private clearAtlas() {
    this.slots.clear();
    this.shelfX = 0;
    this.shelfY = 0;
    this.shelfH = 0;
  }

  private slot(g: GlyphOp): Slot | null {
    const key = `${g.bold ? 1 : 0}${g.italic ? 1 : 0}${g.cells}${g.chars}`;
    let slot = this.slots.get(key);
    if (slot !== undefined) return slot;
    const raster = this.rasterizer.get(g.chars, g.bold, g.italic, g.cells);
    if (!raster) {
      this.slots.set(key, null);
      return null;
    }
    const { width: w, height: h } = raster.image;
    if (this.shelfX + w > ATLAS_SIZE) {
      this.shelfX = 0;
      this.shelfY += this.shelfH;
      this.shelfH = 0;
    }
    if (this.shelfY + h > ATLAS_SIZE) {
      this.clearAtlas();
      this.atlasReset = true;
      return null;
    }
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, this.shelfX, this.shelfY, gl.RGBA, gl.UNSIGNED_BYTE, raster.image);
    slot = { x: this.shelfX, y: this.shelfY, w, h, offsetX: raster.offsetX, offsetY: raster.offsetY, colored: raster.colored };
    this.shelfX += w;
    this.shelfH = Math.max(this.shelfH, h);
    this.slots.set(key, slot);
    return slot;
  }

  paint(rows: RowOps[]) {
    for (let attempt = 0; attempt < 2; attempt++) {
      this.atlasReset = false;
      this.draw(rows);
      if (!this.atlasReset) return;
    }
  }

  private draw(rows: RowOps[]) {
    const gl = this.gl;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    this.rects(rows, "back");
    this.glyphs(rows, "text");
    this.rects(rows, "front");
    this.glyphs(rows, "over");
  }

  private rects(rows: RowOps[], layer: "back" | "front") {
    let count = 0;
    for (const row of rows) count += row[layer].length / 5;
    if (!count) return;
    const data = new Float32Array(count * 8);
    let o = 0;
    for (const row of rows) {
      const list = row[layer];
      for (let i = 0; i < list.length; i += 5) {
        data[o++] = list[i];
        data[o++] = list[i + 1];
        data[o++] = list[i + 2];
        data[o++] = list[i + 3];
        o = writeColor(data, o, list[i + 4]);
      }
    }
    const gl = this.gl;
    gl.useProgram(this.rectProgram);
    gl.uniform2f(gl.getUniformLocation(this.rectProgram, "u_size"), this.canvas.width, this.canvas.height);
    gl.bindVertexArray(this.rectVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.rectBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STREAM_DRAW);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, count);
  }

  private glyphs(rows: RowOps[], layer: "text" | "over") {
    let count = 0;
    for (const row of rows) count += row[layer].length;
    if (!count) return;
    const data = new Float32Array(count * 13);
    let o = 0;
    let n = 0;
    for (const row of rows) {
      for (const g of row[layer]) {
        const s = this.slot(g);
        if (this.atlasReset) return;
        if (!s) continue;
        data[o++] = g.x + s.offsetX;
        data[o++] = g.y + s.offsetY;
        data[o++] = s.w;
        data[o++] = s.h;
        o = writeColor(data, o, g.color);
        data[o++] = s.x;
        data[o++] = s.y;
        data[o++] = s.w;
        data[o++] = s.h;
        data[o++] = s.colored ? 1 : 0;
        n++;
      }
    }
    if (!n) return;
    const gl = this.gl;
    gl.useProgram(this.glyphProgram);
    gl.uniform2f(gl.getUniformLocation(this.glyphProgram, "u_size"), this.canvas.width, this.canvas.height);
    gl.uniform1f(gl.getUniformLocation(this.glyphProgram, "u_atlas"), ATLAS_SIZE);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.uniform1i(gl.getUniformLocation(this.glyphProgram, "u_tex"), 0);
    gl.bindVertexArray(this.glyphVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.glyphBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, data.subarray(0, n * 13), gl.STREAM_DRAW);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, n);
  }

  dispose() {
    this.gl.getExtension("WEBGL_lose_context")?.loseContext();
    this.canvas.remove();
  }
}

/** Write 0xRRGGBBAA as premultiplied floats. */
function writeColor(data: Float32Array, o: number, rgba: Rgba): number {
  const a = (rgba & 0xff) / 255;
  data[o++] = (((rgba >>> 24) & 0xff) / 255) * a;
  data[o++] = (((rgba >>> 16) & 0xff) / 255) * a;
  data[o++] = (((rgba >>> 8) & 0xff) / 255) * a;
  data[o++] = a;
  return o;
}

const cssOf = (rgba: Rgba) =>
  `rgba(${(rgba >>> 24) & 0xff},${(rgba >>> 16) & 0xff},${(rgba >>> 8) & 0xff},${(rgba & 0xff) / 255})`;

export class CanvasPainter implements Painter {
  readonly canvas = document.createElement("canvas");
  private ctx = this.canvas.getContext("2d")!;
  private rasterizer: Rasterizer;
  private m: Metrics;
  /** Tinted glyphs, by glyph and colour. */
  private tinted = new Map<string, HTMLCanvasElement | null>();

  constructor(m: Metrics) {
    this.m = m;
    this.rasterizer = new Rasterizer(m);
  }

  resize(width: number, height: number, m: Metrics) {
    this.canvas.width = width;
    this.canvas.height = height;
    this.reset(m);
  }

  reset(m: Metrics) {
    this.m = m;
    this.rasterizer.reset(m);
    this.tinted.clear();
  }

  private glyph(g: GlyphOp): [HTMLCanvasElement, number, number] | null {
    const color = g.color | 0xff;
    const key = `${g.bold ? 1 : 0}${g.italic ? 1 : 0}${g.cells}${color}|${g.chars}`;
    let canvas = this.tinted.get(key);
    const raster = this.rasterizer.get(g.chars, g.bold, g.italic, g.cells);
    if (!raster) return null;
    if (canvas === undefined) {
      if (this.tinted.size > 6000) this.tinted.clear();
      canvas = document.createElement("canvas");
      canvas.width = raster.image.width;
      canvas.height = raster.image.height;
      const ctx = canvas.getContext("2d")!;
      ctx.putImageData(raster.image, 0, 0);
      if (!raster.colored) {
        ctx.globalCompositeOperation = "source-in";
        ctx.fillStyle = cssOf(color);
        ctx.fillRect(0, 0, canvas.width, canvas.height);
      }
      this.tinted.set(key, canvas);
    }
    return canvas ? [canvas, raster.offsetX, raster.offsetY] : null;
  }

  paint(rows: RowOps[], start: number, end: number) {
    const ctx = this.ctx;
    const h = this.m.cellH;
    for (let y = start; y <= end && y < rows.length; y++) {
      const row = rows[y];
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, y * h, this.canvas.width, h);
      ctx.clip();
      ctx.clearRect(0, y * h, this.canvas.width, h);
      this.rects(row.back);
      this.glyphs(row.text);
      this.rects(row.front);
      this.glyphs(row.over);
      ctx.restore();
    }
  }

  private rects(list: number[]) {
    const ctx = this.ctx;
    for (let i = 0; i < list.length; i += 5) {
      ctx.fillStyle = cssOf(list[i + 4]);
      ctx.fillRect(list[i], list[i + 1], list[i + 2], list[i + 3]);
    }
  }

  private glyphs(list: GlyphOp[]) {
    const ctx = this.ctx;
    for (const g of list) {
      const found = this.glyph(g);
      if (!found) continue;
      ctx.globalAlpha = (g.color & 0xff) / 255;
      ctx.drawImage(found[0], g.x + found[1], g.y + found[2]);
    }
    ctx.globalAlpha = 1;
  }

  dispose() {
    this.canvas.remove();
  }
}

