import { invoke } from "@tauri-apps/api/core";
import { writable } from "svelte/store";
import type { RendererChoice } from "./settings";

/** How the text is drawn. WebGL is the fast one; canvas is for machines without a usable GPU. */
export type RendererKind = "webgl" | "canvas";

export interface GpuInfo {
  /** WebGL 2 can be created at all. */
  webgl: boolean;
  /** The "GPU" is the CPU pretending to be one (llvmpipe, SwiftShader...), where WebGL is slower than a 2D canvas. */
  software: boolean;
  /** Name of the graphics adapter. WebKitGTK hides the real one ("Apple GPU"), so it proves nothing. */
  name: string;
  /** Milliseconds one frame of a small shader test took; a real GPU takes a few, the CPU tens or hundreds. */
  ms: number;
}

/** A frame slower than this means the GL is done by the CPU. */
const SOFTWARE_MS = 15;

/** Draw a few frames of a shader that is heavy for a CPU and trivial for a GPU, and time them. */
function benchmark(gl: WebGL2RenderingContext): number {
  const compile = (type: number, source: string) => {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    return shader;
  };
  const program = gl.createProgram()!;
  gl.attachShader(program, compile(gl.VERTEX_SHADER, "#version 300 es\nin vec2 p;void main(){gl_Position=vec4(p,0.,1.);}"));
  gl.attachShader(
    program,
    compile(
      gl.FRAGMENT_SHADER,
      `#version 300 es
precision highp float;
out vec4 o;
uniform float t;
void main(){
  vec2 u = gl_FragCoord.xy / 512.;
  float a = 0.;
  for (int i = 0; i < 48; i++) { a += sin(u.x * float(i) + t) * cos(u.y * float(i) - t); }
  o = vec4(vec3(a * 0.01 + 0.5), 1.);
}`,
    ),
  );
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return Infinity;
  gl.useProgram(program);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const at = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(at);
  gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
  const time = gl.getUniformLocation(program, "t");
  const pixel = new Uint8Array(4);
  const frames: number[] = [];
  for (let i = 0; i < 4; i++) {
    const start = performance.now();
    gl.uniform1f(time, i);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    // Reading a pixel waits for the frame to be really drawn.
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    frames.push(performance.now() - start);
    // The first frame also pays for compiling; if even that is slow there is no need to go on.
    if (frames[0] > 400) break;
  }
  // The best frame after the first: the steady speed, not the start-up.
  return Math.min(...(frames.length > 1 ? frames.slice(1) : frames));
}

let probed: GpuInfo | undefined;

/** Ask the browser once what graphics it really has. */
/** Set at start-up from the host: a virtual machine, whose GPU the webview cannot name. */
export let inVm = false;
export async function detectVm() {
  try {
    inVm = await invoke<boolean>("in_vm");
  } catch {
    inVm = false;
  }
}

export function probeGpu(): GpuInfo {
  if (probed) return probed;
  probed = { webgl: false, software: false, name: "", ms: 0 };
  try {
    const canvas = document.createElement("canvas");
    canvas.width = 512;
    canvas.height = 512;
    const gl = canvas.getContext("webgl2");
    if (gl) {
      probed.webgl = true;
      const info = gl.getExtension("WEBGL_debug_renderer_info");
      if (info) probed.name = String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL) ?? "");
      probed.ms = benchmark(gl);
      probed.software = probed.ms > SOFTWARE_MS || /llvmpipe|softpipe|swiftshader|software|basic render|microsoft/i.test(probed.name);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    }
  } catch {
    // No answer: treated as no WebGL.
  }
  return probed;
}

/**
 * What the speed test found, once it has run: "unknown" until then. The test is
 * kept out of the start-up on purpose; the window opens with WebGL and only
 * switches to the canvas if the test later shows the CPU is doing the graphics.
 */
export const advice = writable<"unknown" | RendererKind>("unknown");

let scheduled = false;

/** Run the speed test once, when the window is already on the screen. */
export function scheduleBenchmark() {
  if (scheduled) return;
  scheduled = true;
  const run = () => {
    const gpu = probeGpu();
    advice.set(gpu.webgl && !gpu.software ? "webgl" : "canvas");
  };
  if ("requestIdleCallback" in window) {
    (window as unknown as { requestIdleCallback: (f: () => void, o: { timeout: number }) => void }).requestIdleCallback(run, { timeout: 4000 });
  } else {
    setTimeout(run, 1500);
  }
}

/** What the user's choice comes to on this machine, without waiting for the test. */
export function chooseRenderer(choice: RendererChoice, found: "unknown" | RendererKind): RendererKind {
  if (choice === "compatible") return "canvas";
  if (choice === "gpu") return "webgl";
  if (inVm) return "canvas";
  return found === "canvas" ? "canvas" : "webgl";
}

/** The renderer in use now, for the settings panel. */
export const rendererInUse = writable<RendererKind>("webgl");
