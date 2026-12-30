// Break: something to do while a build runs. Three small games on the pixel phone; they stop by
// themselves when the app is up, or when somebody looks elsewhere.
import { useCallback, useEffect, useRef, useState } from "react";
import { Pause, Play, RotateCcw } from "lucide-react";
import { BLUE, BONE, Bricks, CORAL, SAGE, Sand, Snake, type Game, type Input } from "./games";
import { moveInside, stop } from "./a11y";

type Kind = "snake" | "bricks" | "sand";
const KINDS: { id: Kind; name: string; how: string; make: () => Game }[] = [
  { id: "snake", name: "Snake", how: "Arrow keys, WASD, or click where it should turn.", make: () => new Snake() },
  { id: "bricks", name: "Bricks", how: "Move the mouse, or use the left and right keys.", make: () => new Bricks() },
  { id: "sand", name: "Sand", how: "Hold the mouse button and pour. No points, no end.", make: () => new Sand() },
];
const KEYS: Record<string, [number, number]> = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0], w: [0, -1], s: [0, 1], a: [-1, 0], d: [1, 0] };
/** The phone: 19 by 33 cells of screen, one cell of frame around it. */
const COLS = 21;
const ROWS = 35;

const saved = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const remember = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* only for this time */
  }
};

/** What the project does now, as far as a break is concerned. */
export type Work = "none" | "building" | "up" | "failed";

export function Break({ work, project }: { work: Work; project: string }) {
  const [kind, setKind] = useState<Kind>(() => KINDS.find((k) => k.id === saved("tumr.break"))?.id ?? "snake");
  const [playing, setPlaying] = useState(false);
  const [view, setView] = useState({ score: 0, over: false, lives: null as number | null });
  const [best, setBest] = useState(0);
  const [note, setNote] = useState("");
  const [colour, setColour] = useState(CORAL);
  const canvas = useRef<HTMLCanvasElement>(null);
  const game = useRef<Game>(KINDS.find((k) => k.id === kind)!.make());
  const input = useRef<Input>({ dir: null, held: [0, 0], at: null, down: false });
  const paint = useRef<() => void>(() => undefined);
  const it = KINDS.find((k) => k.id === kind)!;

  const fresh = useCallback((k: Kind) => {
    game.current = KINDS.find((x) => x.id === k)!.make();
    if (game.current instanceof Sand) game.current.colour = colour;
    input.current = { dir: null, held: [0, 0], at: null, down: false };
    setView({ score: game.current.score, over: false, lives: game.current.lives });
    setBest(Number(saved(`tumr.break.${k}`)) || 0);
    paint.current();
  }, [colour]);
  useEffect(() => { fresh(kind); }, [kind]); // eslint-disable-line react-hooks/exhaustive-deps

  const play = () => {
    if (game.current.over) fresh(kind);
    setNote("");
    setPlaying(true);
    canvas.current?.focus({ preventScroll: true });
  };

  // the app is up (or did not get there): back to work, without losing the game
  const before = useRef(work);
  useEffect(() => {
    if (before.current === "building" && work !== "building") {
      if (playing) setPlaying(false);
      setNote(work === "up" ? `${project} is up.` : work === "failed" ? `${project} did not start.` : "");
    }
    before.current = work;
  }, [work]); // eslint-disable-line react-hooks/exhaustive-deps

  // the picture: always there, drawn again only when something moved
  useEffect(() => {
    const cv = canvas.current!;
    const g = cv.getContext("2d")!;
    const dark = window.matchMedia("(prefers-color-scheme: dark)");
    const draw = () => {
      const s = getComputedStyle(cv);
      const v = (n: string) => s.getPropertyValue(n).trim();
      const colours = { [BLUE]: v("--signal-mark"), [CORAL]: v("--coral-mark"), [SAGE]: v("--ok"), [BONE]: v("--text") } as Record<number, string>;
      const cell = cv.width / COLS;
      g.clearRect(0, 0, cv.width, cv.height);
      const dot = (x: number, y: number, size: number, gap: number) => g.fillRect(x + gap, y + gap, size - 2 * gap, size - 2 * gap);
      g.fillStyle = v("--text");
      for (let x = 0; x < COLS; x++)
        for (let y = 0; y < ROWS; y++) {
          const edge = x === 0 || y === 0 || x === COLS - 1 || y === ROWS - 1;
          const corner = (x === 0 || x === COLS - 1) && (y === 0 || y === ROWS - 1);
          if (edge && !corner) dot(x * cell, y * cell, cell, cell * 0.12);
        }
      const a = game.current;
      const c = (cell * (COLS - 2)) / a.w;
      const fine = a.w > COLS;
      for (let i = 0; i < a.cells.length; i++) {
        const k = a.cells[i];
        if (!k && fine) continue;
        const x = cell + (i % a.w) * c;
        const y = cell + Math.floor(i / a.w) * c;
        g.globalAlpha = k ? 1 : 0.5;
        g.fillStyle = k ? colours[k] : v("--sunken");
        dot(x, y, c, fine ? 0 : c * 0.12);
      }
      g.globalAlpha = 1;
    };
    paint.current = draw;
    const size = () => {
      // whole pixels per cell keep the squares even; the sand has three to a cell
      const cell = Math.max(3, Math.floor((cv.clientWidth * window.devicePixelRatio) / COLS / 3) * 3);
      cv.width = cell * COLS;
      cv.height = cell * ROWS;
      draw();
    };
    const ro = new ResizeObserver(size);
    ro.observe(cv);
    dark.addEventListener("change", draw);
    return () => {
      ro.disconnect();
      dark.removeEventListener("change", draw);
    };
  }, []);

  useEffect(() => {
    if (!playing) return;
    let last = performance.now();
    let raf = 0;
    const frame = (t: number) => {
      const a = game.current;
      a.step(Math.min(60, t - last), input.current);
      last = t;
      input.current.dir = null;
      paint.current();
      setView((o) => (o.score === a.score && o.over === a.over && o.lives === a.lives ? o : { score: a.score, over: a.over, lives: a.lives }));
      if (a.over) return setPlaying(false);
      raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    const stop = () => setPlaying(false);
    window.addEventListener("blur", stop);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("blur", stop);
      input.current = { dir: null, held: [0, 0], at: null, down: false };
    };
  }, [playing]);
  useEffect(() => {
    if (kind === "sand" || view.score <= best) return;
    setBest(view.score);
    remember(`tumr.break.${kind}`, String(view.score));
  }, [view.score]); // eslint-disable-line react-hooks/exhaustive-deps

  const cellAt = (e: React.PointerEvent) => {
    const b = canvas.current!.getBoundingClientRect();
    const a = game.current;
    return { x: (((e.clientX - b.left) / b.width) * COLS - 1) * (a.w / (COLS - 2)), y: (((e.clientY - b.top) / b.height) * ROWS - 1) * (a.h / (ROWS - 2)) };
  };
  const key = (e: React.KeyboardEvent, down: boolean) => {
    const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    if (k === " " && down && !e.repeat) {
      e.preventDefault();
      return playing ? setPlaying(false) : play();
    }
    const d = KEYS[k];
    if (!d || e.ctrlKey || e.altKey || e.metaKey) return;
    e.preventDefault();
    if (down) {
      if (!e.repeat) input.current.dir = d;
      input.current.held = d;
    } else if (input.current.held[0] === d[0] && input.current.held[1] === d[1]) input.current.held = [0, 0];
  };

  return (
    <section className="break" aria-label="Break">
      <div className="break-top">
        <div className="break-kinds" role="radiogroup" aria-label="Game" onKeyDown={moveInside}>
          {KINDS.map((k) => (
            <button key={k.id} type="button" role="radio" aria-checked={kind === k.id} tabIndex={stop(kind === k.id, false, false)} onClick={() => { setPlaying(false); setNote(""); setKind(k.id); remember("tumr.break", k.id); }}>{k.name}</button>
          ))}
        </div>
      </div>
      <div className="break-screen">
        <canvas
          ref={canvas}
          className={playing ? "on" : undefined}
          tabIndex={0}
          role="application"
          aria-label={`${it.name}. ${it.how} Space starts and pauses.`}
          onKeyDown={(e) => key(e, true)}
          onKeyUp={(e) => key(e, false)}
          onBlur={(e) => { if (kind !== "sand" && !e.currentTarget.closest(".break")?.contains(e.relatedTarget)) setPlaying(false); }}
          onPointerMove={(e) => { input.current.at = cellAt(e); }}
          onPointerLeave={() => { input.current.at = null; input.current.down = false; }}
          onPointerUp={() => { input.current.down = false; }}
          onPointerDown={(e) => {
            if (!playing) return play();
            const p = cellAt(e);
            input.current.at = p;
            input.current.down = true;
            if (game.current instanceof Snake) input.current.dir = game.current.toward(Math.floor(p.x), Math.floor(p.y)) ?? input.current.dir;
          }}
        />
        {!playing && (
          <div className="break-over">
            {note && <p role="status">{note}</p>}
            {view.over && !note && <p role="status">{view.score > 0 && view.score >= best ? "A new best." : "Game over."}</p>}
            <button type="button" onClick={play}><Play aria-hidden /> {view.over ? "Again" : note ? "Keep playing" : "Play"}</button>
          </div>
        )}
      </div>
      <div className="break-foot">
        <p className="break-score">
          {kind === "sand" ? (
            <span className="pour" role="radiogroup" aria-label="Colour of the sand" onKeyDown={moveInside}>
              {([[CORAL, "coral", "Coral"], [BLUE, "signal", "Blue"], [SAGE, "sage", "Green"], [BONE, "bone", "Light"]] as const).map(([c, tone, name]) => (
                <button key={c} type="button" role="radio" aria-checked={colour === c} tabIndex={stop(colour === c, false, false)} aria-label={name} className={tone} onClick={() => { setColour(c); if (game.current instanceof Sand) game.current.colour = c; }} />
              ))}
            </span>
          ) : (
            <>
              <b>{view.score}</b>
              <span>Best {best}{view.lives !== null && `, ${view.lives} ${view.lives === 1 ? "ball" : "balls"} left`}</span>
            </>
          )}
        </p>
        <span className="break-do">
          {playing && <button type="button" onClick={() => setPlaying(false)} aria-label="Pause" title="Pause (space)"><Pause aria-hidden /></button>}
          <button type="button" aria-label={kind === "sand" ? "Let the sand run out" : "Start over"} title={kind === "sand" ? "Let the sand run out" : "Start over"} onClick={() => { if (game.current instanceof Sand) { game.current.empty(); play(); } else { fresh(kind); play(); } }}><RotateCcw aria-hidden /></button>
        </span>
      </div>
      <p className="break-how">{work === "building" ? `${project} is building. The game stops when it is up.` : it.how}</p>
    </section>
  );
}
