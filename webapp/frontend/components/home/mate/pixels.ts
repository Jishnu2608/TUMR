/**
 * The squares of the Mate scene: they fly in and form the QR code, turn into the logo, which is
 * half pixels itself, and then into the outline of the phone. The same canvas draws the trails of
 * the projects on their way and the burst of a saved change.
 *
 * Every position is worked out from `state`, which the timeline moves, so scrolling back plays
 * everything in reverse. Only small idle movements come from the clock. No allocation per frame;
 * the caller stops `draw` while the scene is off screen.
 */
import { readTokens } from "@/design-system/motion";
import { projects, QR } from "./mate-data";

export type PixelState = {
  /** scattered to QR code */ gather: number;
  /** the scan line, top to bottom */ scan: number;
  /** QR code to logo */ logo: number;
  /** logo to the phone's outline */ phone: number;
  /** the outline gives way to the real phone */ gone: number;
  /** each project's way into the phone */ flights: number[];
  burst: number;
};
export type Point = { x: number; y: number };
export type Flight = { from: Point; to: Point; bend: Point };

const REAL = "M43 92H34A14 14 0 0 1 20 78V18A14 14 0 0 1 34 4H43V12H34A6 6 0 0 0 28 18V78A6 6 0 0 0 34 84H43ZM46 4h8v8h-8ZM57 4h8v8h-8ZM68 13h8v8h-8ZM68 24h8v8h-8ZM68 35h8v8h-8Z";
const POINTER = "M48 48L92 48L92 59L81 59L81 70L70 70L70 81L59 81L59 92L48 92Z";

const clamp = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);
const smooth = (t: number) => t * t * (3 - 2 * t);
const out = (t: number) => 1 - (1 - t) ** 3;
/** The same "random" numbers at each visit. */
const rnd = (i: number, k: number) => {
  const s = Math.sin(i * 127.1 + k * 311.7) * 43758.5453;
  return s - Math.floor(s);
};

export function pointOn(f: Flight, t: number): Point {
  const a = (1 - t) * (1 - t);
  const b = 2 * (1 - t) * t;
  const c = t * t;
  return { x: a * f.from.x + b * f.bend.x + c * f.to.x, y: a * f.from.y + b * f.bend.y + c * f.to.y };
}

export function createPixels(canvas: HTMLCanvasElement) {
  const ctx = canvas.getContext("2d")!;
  const state: PixelState = { gather: 0, scan: 0, logo: 0, phone: 0, gone: 0, flights: projects.map(() => 0), burst: 0 };
  const cells: Point[] = [];
  QR.forEach((line, y) => [...line].forEach((c, x) => c === "1" && cells.push({ x: x - 14, y: y - 14 })));
  const n = cells.length;

  // the logo as the same number of squares: a grid just fine enough, thinned out evenly
  const [real, pointer] = [new Path2D(REAL), new Path2D(POINTER)];
  let grid: (Point & { blue: boolean })[] = [];
  let fine = 3.4;
  while (grid.length < n) {
    fine -= 0.08;
    grid = [];
    for (let y = 4 + fine / 2; y < 92; y += fine)
      for (let x = 20 + fine / 2; x < 92; x += fine) {
        const blue = ctx.isPointInPath(pointer, x, y);
        if (blue || ctx.isPointInPath(real, x, y)) grid.push({ x: x - 56, y: y - 48, blue });
      }
  }
  const mark = Array.from({ length: n }, (_, i) => grid[Math.floor((i * grid.length) / n)]);
  // neighbours stay neighbours: both sorted along the same diagonal
  const along = (p: Point, i: number) => p.x + p.y * 1.3 + rnd(i, 9) * 5;
  const order = cells.map((p, i) => ({ p, k: along(p, i) })).sort((a, b) => a.k - b.k);
  const marks = mark.map((p, i) => ({ p, k: along(p, i) / 3 })).sort((a, b) => a.k - b.k);

  let [w, h, dpr, cell] = [0, 0, 1, 8];
  let phone = { x: 0, y: 0, w: 0, h: 0, r: 0 };
  let flights: Flight[] = [];
  let hit: Point = { x: 0, y: 0 };
  let ink = "";
  let blue = "";
  let sage = "";

  /** A point on the phone's rounded outline, `t` from 0 to 1. */
  const edge = (t: number): Point => {
    const { x, y, w: pw, h: ph, r } = phone;
    const [sw, sh, arc] = [pw - 2 * r, ph - 2 * r, (Math.PI * r) / 2];
    let d = t * (2 * (sw + sh) + 4 * arc);
    const corner = (cx: number, cy: number, a: number) => ({ x: cx + Math.cos(a + d / r) * r, y: cy + Math.sin(a + d / r) * r });
    if (d < sw) return { x: x + r + d, y };
    if ((d -= sw) < arc) return corner(x + pw - r, y + r, -Math.PI / 2);
    if ((d -= arc) < sh) return { x: x + pw, y: y + r + d };
    if ((d -= sh) < arc) return corner(x + pw - r, y + ph - r, 0);
    if ((d -= arc) < sw) return { x: x + pw - r - d, y: y + ph };
    if ((d -= sw) < arc) return corner(x + r, y + ph - r, Math.PI / 2);
    if ((d -= arc) < sh) return { x, y: y + ph - r - d };
    d -= sh;
    return corner(x + r, y + r, Math.PI);
  };

  function measure(size: { w: number; h: number }, at: typeof phone, ways: Flight[], burstAt: Point) {
    [w, h] = [size.w, size.h];
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    phone = at;
    flights = ways;
    hit = burstAt;
    cell = Math.min(h * 0.6, w * 0.72, 340) / 29;
    const t = readTokens(["--band-ink", "--signal-light", "--band-sage"], canvas);
    [ink, blue, sage] = [t["--band-ink"], t["--signal-light"], t["--band-sage"]];
  }

  function draw(time: number) {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const [cx, cy] = [w / 2, h / 2];
    const s = state;
    const code = cell * 29;
    const beam = cy - code / 2 + s.scan * code;
    const scanning = s.scan > 0 && s.scan < 1;
    if (s.gone < 1) {
      const zoom = (Math.min(h * 0.56, 330) / 88) * (1 + Math.sin(time * 1.6) * 0.012);
      for (let i = 0; i < n; i++) {
        const q = order[i].p;
        const m = marks[i].p;
        const late = rnd(i, 1);
        const g = out(clamp((s.gather - late * 0.55) / 0.45));
        const l = smooth(clamp((s.logo - late * 0.4) / 0.6));
        const p = smooth(clamp((s.phone - late * 0.4) / 0.6));
        // from all around, further than the stage is wide
        const turn = rnd(i, 2) * Math.PI * 2 + (1 - g) * 1.4 + time * 0.03 * (1 - g);
        const far = (0.45 + rnd(i, 3) * 0.6) * Math.max(w, h);
        let x = cx + q.x * cell * g + Math.cos(turn) * far * (1 - g);
        let y = cy + q.y * cell * g + Math.sin(turn) * far * 0.62 * (1 - g);
        let size = cell * (0.5 + 0.44 * g);
        if (l > 0) {
          // on a small arc, each on its own
          const swing = Math.sin(l * Math.PI) * (rnd(i, 4) - 0.5) * 190;
          const wave = Math.sin(time * 2.2 + (m.x + m.y) * 0.06) * 1.3 * l * (1 - p);
          x += (cx + m.x * zoom - x) * l + swing;
          y += (cy + m.y * zoom - y) * l - Math.abs(swing) * 0.5 + wave;
          size += (fine * zoom * 0.94 - size) * l;
        }
        if (p > 0) {
          const e = edge((i / n + (1 - p) * 0.25) % 1);
          x += (e.x - x) * p;
          y += (e.y - y) * p;
          size += (3.4 - size) * p;
        }
        const lit = scanning && Math.abs(y - beam) < cell * 1.6;
        const read = s.scan > 0 && y < beam && s.logo < 0.05;
        const glint = 0.8 + 0.2 * Math.sin(time * 2.4 + rnd(i, 5) * 9);
        ctx.globalAlpha = (0.25 + 0.75 * g) * (1 - s.gone) * (lit ? 1 : read ? 0.96 : glint);
        ctx.fillStyle = lit || (m.blue && l > 0.45) || (g < 0.6 && rnd(i, 6) < 0.3) || p > 0.5 ? blue : ink;
        const grown = lit ? size * 1.16 : size;
        ctx.fillRect(x - grown / 2, y - grown / 2, grown, grown);
      }
      if (scanning) {
        const fade = Math.min(1, s.scan * 8, (1 - s.scan) * 8);
        const glow = ctx.createLinearGradient(0, beam - 46, 0, beam);
        glow.addColorStop(0, "rgb(106 134 242 / 0)");
        glow.addColorStop(1, "rgb(106 134 242 / 0.34)");
        ctx.globalAlpha = fade;
        ctx.fillStyle = glow;
        ctx.fillRect(cx - code / 2 - 14, beam - 46, code + 28, 46);
        ctx.fillStyle = blue;
        ctx.fillRect(cx - code / 2 - 22, beam - 1, code + 44, 2);
      }
    }
    // the projects leave a trail of pixels
    flights.forEach((f, i) => {
      const at = s.flights[i];
      if (at <= 0 || at >= 1.5) return;
      ctx.fillStyle = projects[i].tint;
      for (let k = 1; k < 26; k++) {
        const t = at - k * 0.02;
        if (t <= 0 || t >= 1) continue;
        const p = pointOn(f, t);
        const off = (rnd(k, i) - 0.5) * (4 + k * 1.1);
        const size = 6.5 * (1 - k / 28);
        ctx.globalAlpha = 0.9 * (1 - k / 26);
        ctx.fillRect(p.x + off - size / 2, p.y + off * 0.8 - size / 2, size, size);
      }
    });
    if (s.burst > 0 && s.burst < 1) {
      ctx.fillStyle = sage;
      for (let k = 0; k < 44; k++) {
        const a = rnd(k, 7) * Math.PI * 2;
        const d = out(s.burst) * (40 + rnd(k, 8) * 170);
        const size = (3 + rnd(k, 3) * 6) * (1 - s.burst);
        ctx.globalAlpha = 1 - s.burst;
        ctx.fillRect(hit.x + Math.cos(a) * d - size / 2, hit.y + Math.sin(a) * d - size / 2, size, size);
      }
    }
    ctx.globalAlpha = 1;
  }

  return { state, measure, draw };
}
export type Pixels = ReturnType<typeof createPixels>;
