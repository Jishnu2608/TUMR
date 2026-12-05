// PRV-009: WebGL2 renderer for RGBA frames (POC-013: ~0.4 ms per 720x1600 frame).
// The texture is re-allocated only when the frame size changes; otherwise texSubImage2D.

const VS = `#version 300 es
in vec2 p;
out vec2 uv;
void main() {
  uv = vec2((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5);
  gl_Position = vec4(p, 0.0, 1.0);
}`;

const FS = `#version 300 es
precision mediump float;
in vec2 uv;
uniform sampler2D t;
out vec4 color;
void main() { color = vec4(texture(t, uv).rgb, 1.0); }`;

function shader(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader {
  const s = gl.createShader(type)!;
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader");
  return s;
}

/** HW-03: what draws the frames: WebGL2 (normal) or a plain 2D canvas (no WebGL2 on this PC). */
export interface Renderer {
  readonly kind: "webgl2" | "2d";
  contentRect(fw: number, fh: number): { x: number; y: number; w: number; h: number };
  draw(px: Uint8Array, fw: number, fh: number): number;
  /** USB-302: draws a decoded picture (a phone's H.264 frame, or a screenshot); returns ms. */
  drawSource(src: VideoFrame | ImageBitmap, fw: number, fh: number): number;
}

/** Letterboxed position of a `fw × fh` frame inside a `cw × ch` canvas. */
export function fitRect(cw: number, ch: number, fw: number, fh: number): { x: number; y: number; w: number; h: number } {
  const s = Math.min(cw / fw, ch / fh);
  const w = Math.round(fw * s);
  const h = Math.round(fh * s);
  return { x: Math.round((cw - w) / 2), y: Math.round((ch - h) / 2), w, h };
}

/** RGB888 → RGBA8888 into `out` (alpha 255); RGBA input is copied. */
export function toRgba(px: Uint8Array, fw: number, fh: number, out: Uint8ClampedArray): void {
  const n = fw * fh;
  if (px.length >= n * 4) {
    out.set(px.subarray(0, n * 4));
    return;
  }
  for (let i = 0, j = 0; i < n; i++, j += 3) {
    const o = i * 4;
    out[o] = px[j];
    out[o + 1] = px[j + 1];
    out[o + 2] = px[j + 2];
    out[o + 3] = 255;
  }
}

/** HW-03: draws frames with a 2D canvas when WebGL2 is not available (slower, same picture). */
export class Canvas2DRenderer implements Renderer {
  readonly kind = "2d" as const;
  private ctx: CanvasRenderingContext2D;
  private frame = document.createElement("canvas");
  private fctx: CanvasRenderingContext2D;
  private img: ImageData | null = null;

  constructor(private canvas: HTMLCanvasElement) {
    const ctx = canvas.getContext("2d", { alpha: false });
    const fctx = this.frame.getContext("2d");
    if (!ctx || !fctx) throw new Error("This PC can draw neither WebGL2 nor a 2D canvas");
    this.ctx = ctx;
    this.fctx = fctx;
  }

  contentRect(fw: number, fh: number) {
    return fitRect(this.canvas.width, this.canvas.height, fw, fh);
  }

  draw(px: Uint8Array, fw: number, fh: number): number {
    const t0 = performance.now();
    if (!this.img || this.img.width !== fw || this.img.height !== fh) {
      this.frame.width = fw;
      this.frame.height = fh;
      this.img = this.fctx.createImageData(fw, fh);
    }
    toRgba(px, fw, fh, this.img.data);
    this.fctx.putImageData(this.img, 0, 0);
    const r = this.contentRect(fw, fh);
    this.ctx.fillStyle = "#0f1217";
    this.ctx.fillRect(0, 0, this.canvas.width, this.canvas.height);
    this.ctx.imageSmoothingEnabled = true;
    this.ctx.drawImage(this.frame, r.x, r.y, r.w, r.h);
    return performance.now() - t0;
  }

  drawSource(src: VideoFrame | ImageBitmap, fw: number, fh: number): number {
    const t0 = performance.now();
    const r = this.contentRect(fw, fh);
    this.ctx.fillStyle = "#0f1217";
    this.ctx.fillRect(0, 0, this.canvas.width, this.canvas.height);
    this.ctx.imageSmoothingEnabled = true;
    this.ctx.drawImage(src, r.x, r.y, r.w, r.h);
    return performance.now() - t0;
  }
}

/**
 * HW-03: WebGL2 when the PC has it, else the 2D canvas. `prefer2d` (local storage
 * `tumr.preview.renderer = "2d"`) forces the 2D path for testing.
 */
export function createRenderer(canvas: HTMLCanvasElement, prefer2d = false): Renderer {
  if (!prefer2d) {
    try {
      return new FrameRenderer(canvas);
    } catch {
      /* no WebGL2: a canvas that refused WebGL can still give a 2D context */
    }
  }
  return new Canvas2DRenderer(canvas);
}

export class FrameRenderer implements Renderer {
  readonly kind = "webgl2" as const;
  private gl: WebGL2RenderingContext;
  private tex: WebGLTexture;
  private w = 0;
  private h = 0;

  constructor(private canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, desynchronized: true, preserveDrawingBuffer: false });
    if (!gl) throw new Error("WebGL2 is not available");
    this.gl = gl;
    const prog = gl.createProgram()!;
    gl.attachShader(prog, shader(gl, gl.VERTEX_SHADER, VS));
    gl.attachShader(prog, shader(gl, gl.FRAGMENT_SHADER, FS));
    gl.linkProgram(prog);
    gl.useProgram(prog);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, "p");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    this.tex = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  }

  /** Where the frame is drawn inside the canvas (letterboxed), in canvas pixels. */
  contentRect(fw: number, fh: number): { x: number; y: number; w: number; h: number } {
    return fitRect(this.canvas.width, this.canvas.height, fw, fh);
  }

  private bpp = 0;

  /** Uploads and draws one frame (RGB or RGBA, from its length); returns the time it took (ms). */
  draw(px: Uint8Array, fw: number, fh: number): number {
    const t0 = performance.now();
    const gl = this.gl;
    const bpp = px.length >= fw * fh * 4 ? 4 : 3;
    const fmt = bpp === 4 ? gl.RGBA : gl.RGB;
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    if (fw !== this.w || fh !== this.h || bpp !== this.bpp) {
      gl.texImage2D(gl.TEXTURE_2D, 0, bpp === 4 ? gl.RGBA8 : gl.RGB8, fw, fh, 0, fmt, gl.UNSIGNED_BYTE, px);
      this.w = fw;
      this.h = fh;
      this.bpp = bpp;
    } else {
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, fw, fh, fmt, gl.UNSIGNED_BYTE, px);
    }
    const r = this.contentRect(fw, fh);
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0.06, 0.07, 0.09, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    // WebGL's viewport origin is bottom-left
    gl.viewport(r.x, this.canvas.height - r.y - r.h, r.w, r.h);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    return performance.now() - t0;
  }

  drawSource(src: VideoFrame | ImageBitmap, fw: number, fh: number): number {
    const t0 = performance.now();
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, src);
    // the next RGB frame re-creates the texture at its own size
    this.w = 0;
    this.h = 0;
    const r = this.contentRect(fw, fh);
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0.06, 0.07, 0.09, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.viewport(r.x, this.canvas.height - r.y - r.h, r.w, r.h);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    return performance.now() - t0;
  }
}

/** p50 / p95 of a sample list. */
export function percentiles(v: number[]): { p50: number; p95: number } {
  if (v.length === 0) return { p50: 0, p95: 0 };
  const s = [...v].sort((a, b) => a - b);
  const at = (q: number) => s[Math.min(s.length - 1, Math.round((s.length - 1) * q))];
  return { p50: at(0.5), p95: at(0.95) };
}
