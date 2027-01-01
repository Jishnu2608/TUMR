/**
 * The phone made of pixels: TUMR's own mark (stair-step squares) as a living picture of the chosen
 * project. Its screen shows the project's letter, fills from below while the app is built and
 * started, and lights up when it runs. Decorative: everything it shows is also said in words.
 *
 * One canvas, no library. It draws only the cells that change, twinkles a little while somebody is
 * at the window, and rests otherwise (TB-159).
 */
import { useEffect, useRef } from "react";
import { isAwake } from "./rest";

export type Mode = "idle" | "starting" | "running" | "problem";
export type Tone = "signal" | "coral" | "sage" | "bone";

const COLS = 29;
const ROWS = 41;
/** The phone inside the field. */
const P = { x: 4, y: 2, w: 21, h: 37 };
const LETTER = { w: 15, h: 17 };
/** The fades are slow: 20 pictures a second are enough for them. The pointer's light gets them all. */
const FRAME_MS = 50;

type Rgb = [number, number, number, number];

function hash(x: number, y: number, seed: number): number {
  let h = (x * 374761393 + y * 668265263 + seed * 1274126177) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function rgb(css: string): [number, number, number] {
  const m = css.trim().match(/^#([0-9a-f]{6})$/i);
  if (!m) return [128, 128, 128];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** The letter as cells: drawn large with the display face, then asked cell by cell. */
function letterCells(text: string): boolean[] {
  const k = 12;
  const c = document.createElement("canvas");
  c.width = LETTER.w * k;
  c.height = LETTER.h * k;
  const g = c.getContext("2d", { willReadFrequently: true });
  if (!g) return [];
  let size = LETTER.h * k * 1.32;
  g.font = `600 ${size}px "Geist", "Segoe UI", sans-serif`;
  const m = g.measureText(text);
  const w = m.actualBoundingBoxLeft + m.actualBoundingBoxRight;
  const h = m.actualBoundingBoxAscent + m.actualBoundingBoxDescent;
  size *= Math.min(c.width / w, c.height / h) * 0.98;
  g.font = `600 ${size}px "Geist", "Segoe UI", sans-serif`;
  const n = g.measureText(text);
  g.fillText(
    text,
    (c.width - (n.actualBoundingBoxRight - n.actualBoundingBoxLeft)) / 2,
    (c.height + n.actualBoundingBoxAscent - n.actualBoundingBoxDescent) / 2,
  );
  const d = g.getImageData(0, 0, c.width, c.height).data;
  return Array.from({ length: LETTER.w * LETTER.h }, (_, i) => {
    const cx = (i % LETTER.w) * k;
    const cy = Math.floor(i / LETTER.w) * k;
    let sum = 0;
    for (let y = 0; y < k; y += 2) for (let x = 0; x < k; x += 2) sum += d[((cy + y) * c.width + cx + x) * 4 + 3];
    return sum / ((k / 2) * (k / 2)) > 142;
  });
}

export function PixelPhone({ label, tone, mode, progress }: { label: string; tone: Tone; mode: Mode; progress: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const want = useRef({ label, tone, mode, progress });
  const kick = useRef<(() => void) | null>(null);
  want.current = { label, tone, mode, progress };
  useEffect(() => kick.current?.(), [label, tone, mode, progress]);

  useEffect(() => {
    const cv = ref.current!;
    const g = cv.getContext("2d")!;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)");
    const dark = window.matchMedia("(prefers-color-scheme: dark)");
    const N = COLS * ROWS;
    const now = new Float32Array(N * 4);
    const from = new Float32Array(N * 4);
    const to = new Float32Array(N * 4);
    const start = new Float32Array(N).fill(-1);
    const heat = new Float32Array(N);
    let letter: boolean[] = [];
    let drawn = "";
    let cell = 10;
    let ox = 0;
    let oy = 0;
    let raf = 0;
    let idle = 0;
    let pointer: { x: number; y: number } | null = null;
    let beat = 0;
    let first = true;
    let pause = 0;
    let gone = false;
    /** Everything is drawn again: another size or theme. */
    let whole = true;

    const colours = () => {
      const s = getComputedStyle(document.documentElement);
      const v = (n: string) => rgb(s.getPropertyValue(n));
      return { signal: v("--signal-mark"), coral: v("--coral-mark"), sage: dark.matches ? v("--sage") : v("--ok"), bone: v("--text"), line: v("--line-strong"), frame: v("--text"), screen: v("--sunken"), bad: v("--coral-mark") };
    };
    let c = colours();

    const target = (x: number, y: number): Rgb => {
      const { mode: m, progress: p, tone: t } = want.current;
      const px = x - P.x;
      const py = y - P.y;
      const inside = px >= 0 && py >= 0 && px < P.w && py < P.h;
      // the corners step like the mark's
      const cx = Math.min(px, P.w - 1 - px);
      const cy = Math.min(py, P.h - 1 - py);
      const cut = cx + cy < 3;
      if (!inside || cut) {
        const far = Math.hypot((x - COLS / 2) / COLS, (y - ROWS / 2) / ROWS);
        const r = hash(x, y, 7 + beat * (hash(x, y, 3) > 0.93 ? 1 : 0));
        if (r > 0.045 + 0.1 * Math.max(0, 0.62 - far)) return [...c.line, 0];
        const accent = hash(x, y, 11) > 0.82;
        return accent ? [...c[t], 0.85] : [...c.line, 0.75];
      }
      const edge = cx === 0 || cy === 0 || cx + cy === 3;
      if (edge) return [...c.frame, 0.92];
      if (py === 2 && Math.abs(px - (P.w - 1) / 2) < 1) return [...c.frame, 0.55]; // the camera
      const lx = px - (P.w - LETTER.w) / 2;
      const ly = py - Math.round((P.h - LETTER.h) / 2) + 1;
      const on = lx >= 0 && ly >= 0 && lx < LETTER.w && ly < LETTER.h && letter[ly * LETTER.w + lx];
      if (m === "starting") {
        const level = (P.h - 2) * Math.min(1, Math.max(0.04, p));
        const wave = Math.sin(px * 0.9 + beat * 0.9) * 0.8;
        const full = P.h - 1 - py < level + wave;
        if (on) return full ? [...c.screen, 1] : [...c.coral, 1];
        return full ? [...c.coral, 0.82 + 0.18 * hash(px, py, 5)] : [...c.screen, 0.55];
      }
      if (on) return [...(m === "problem" ? c.bad : m === "running" ? c.sage : c[t]), 1];
      if (m === "running" || m === "problem") {
        // a small app bar: the app is there
        if (py === P.h - 5 && px > 3 && px < P.w - 4 && px % 4 === 1) return [...(m === "problem" ? c.bad : c.sage), 0.9];
        return [...(m === "problem" ? c.bad : c.sage), 0.1 + 0.07 * hash(px, py, 9 + beat)];
      }
      return [...c.screen, 0.4 + 0.25 * hash(px, py, 9)];
    };

    const aim = (spread: number) => {
      const t0 = performance.now();
      for (let i = 0; i < N; i++) {
        const v = target(i % COLS, Math.floor(i / COLS));
        const o = i * 4;
        if (v[0] === to[o] && v[1] === to[o + 1] && v[2] === to[o + 2] && v[3] === to[o + 3]) continue;
        for (let k = 0; k < 4; k++) {
          from[o + k] = now[o + k];
          to[o + k] = v[k];
        }
        if (now[o + 3] === 0) for (let k = 0; k < 3; k++) from[o + k] = v[k];
        start[i] = still.matches ? 0 : t0 + hash(i, 1, 1) * spread;
      }
    };

    const paint = (t: number): boolean => {
      let busy = false;
      const all = whole;
      whole = false;
      if (all) g.clearRect(0, 0, cv.width, cv.height);
      for (let i = 0; i < N; i++) {
        const o = i * 4;
        let changed = all;
        if (start[i] >= 0) {
          changed = true;
          const k = Math.min(1, Math.max(0, (t - start[i]) / 320));
          const e = 1 - (1 - k) ** 3;
          for (let q = 0; q < 4; q++) now[o + q] = from[o + q] + (to[o + q] - from[o + q]) * e;
          if (k < 1) busy = true;
          else start[i] = -1;
        }
        const x = i % COLS;
        const y = Math.floor(i / COLS);
        const near = pointer ? Math.max(0, 1 - Math.hypot(x - pointer.x, y - pointer.y) / 4.2) : 0;
        if (Math.abs(heat[i] - near) > 0.02) {
          heat[i] += (near - heat[i]) * 0.2;
          busy = true;
          changed = true;
        } else if (heat[i] !== near) {
          heat[i] = near;
          changed = true;
        }
        if (!changed) continue;
        if (!all) g.clearRect(ox + x * cell, oy + y * cell, cell, cell);
        const a = now[o + 3];
        if (a < 0.01) continue;
        const gap = cell * (0.14 - 0.1 * heat[i]);
        g.fillStyle = `rgba(${now[o] | 0},${now[o + 1] | 0},${now[o + 2] | 0},${Math.min(1, a + heat[i] * 0.45)})`;
        g.fillRect(ox + x * cell + gap, oy + y * cell + gap, cell - 2 * gap, cell - 2 * gap);
      }
      return busy;
    };

    const frame = (t: number) => {
      raf = 0;
      if (paint(t)) next(pointer ? 0 : FRAME_MS);
    };
    const next = (wait: number) => {
      // a timer between two pictures: asking for every frame keeps the whole window awake
      if (wait) pause = window.setTimeout(() => { pause = 0; raf = requestAnimationFrame(frame); }, wait - 16);
      else raf = requestAnimationFrame(frame);
    };
    const run = () => {
      if (raf) return;
      window.clearTimeout(pause);
      pause = 0;
      next(0);
    };
    const refresh = () => {
      const w = want.current;
      if (w.label !== drawn) {
        letter = letterCells(w.label);
        drawn = w.label;
      }
      aim(first ? 900 : 420);
      first = false;
      run();
    };
    kick.current = refresh;

    const size = () => {
      const r = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.round(cv.clientWidth * r));
      const h = Math.max(1, Math.round(cv.clientHeight * r));
      if (cv.width !== w || cv.height !== h) {
        cv.width = w;
        cv.height = h;
      }
      cell = Math.max(2, Math.floor(Math.min(w / COLS, h / ROWS)));
      ox = Math.round((w - cell * COLS) / 2);
      oy = Math.round((h - cell * ROWS) / 2);
      whole = true;
      run();
    };
    const ro = new ResizeObserver(size);
    ro.observe(cv);

    const theme = () => {
      c = colours();
      aim(0);
      whole = true;
      run();
    };
    dark.addEventListener("change", theme);
    const move = (e: PointerEvent) => {
      if (still.matches) return;
      const b = cv.getBoundingClientRect();
      const r = cv.width / b.width;
      pointer = { x: ((e.clientX - b.left) * r - ox) / cell - 0.5, y: ((e.clientY - b.top) * r - oy) / cell - 0.5 };
      run();
    };
    const leave = () => {
      pointer = null;
      run();
    };
    cv.addEventListener("pointermove", move);
    cv.addEventListener("pointerleave", leave);
    idle = window.setInterval(() => {
      if (still.matches || !isAwake()) return;
      beat++;
      aim(want.current.mode === "starting" ? 120 : 500);
      run();
    }, 700);
    // the letter is right only once its font is there
    document.fonts.load('600 100px "Geist"').finally(() => {
      if (gone) return; // another one draws on this canvas now
      drawn = "";
      size();
      refresh();
    });
    return () => {
      gone = true;
      kick.current = null;
      cancelAnimationFrame(raf);
      window.clearTimeout(pause);
      window.clearInterval(idle);
      ro.disconnect();
      dark.removeEventListener("change", theme);
      cv.removeEventListener("pointermove", move);
      cv.removeEventListener("pointerleave", leave);
    };
  }, []);

  return <canvas ref={ref} className="pixel-phone" aria-hidden="true" />;
}
