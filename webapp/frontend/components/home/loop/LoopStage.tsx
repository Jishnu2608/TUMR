"use client";

import { useEffect, useRef } from "react";
import { Diff } from "./LoopDemo";

/** The four stretches of the path. `out` runs left to right, `back` returns. */
export const lanes = ["save", "install", "observe", "report"] as const;
export type Lane = (typeof lanes)[number];

const RING = 2 * Math.PI * 82;

/**
 * The picture itself, in its healthy end state. Everything a step changes carries a `data-l`
 * name; `scene.ts` moves only those. The path between the three parts is measured from the layout,
 * so the same scene works side by side and stacked.
 */
export function LoopStage() {
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const svg = el.querySelector<SVGSVGElement>(".loop-wires")!;
    const draw = () => {
      const o = el.getBoundingClientRect();
      const box = (n: string) => {
        const r = el.querySelector(`[data-part="${n}"]`)!.getBoundingClientRect();
        return { l: r.left - o.left, r: r.right - o.left, t: r.top - o.top, b: r.bottom - o.top, w: r.width, h: r.height };
      };
      const [a, t, d, up, down] = [box("agent"), box("tumr"), box("phone"), box("row-out"), box("row-back")];
      const wide = a.r < t.l;
      const h = (x1: number, y1: number, x2: number, y2: number) => `M${x1} ${y1}C${(x1 + x2) / 2} ${y1} ${(x1 + x2) / 2} ${y2} ${x2} ${y2}`;
      const v = (x1: number, y1: number, x2: number, y2: number) => `M${x1} ${y1}C${x1} ${(y1 + y2) / 2} ${x2} ${(y1 + y2) / 2} ${x2} ${y2}`;
      const g = 10; // the path stops short of a part
      const [top, low] = [(up.t + up.b) / 2, (down.t + down.b) / 2];
      const paths: Record<Lane, string> = {
        save: wide ? h(a.r + g, a.t + a.h * 0.3, up.l - g, top) : v(t.l + t.w * 0.25, a.b + g, t.l + t.w * 0.25, t.t - g),
        install: h(up.r + g, top, d.l - g, wide ? d.t + d.h * 0.2 : top),
        observe: h(d.l - g, wide ? d.t + d.h * 0.8 : low, down.r + g, low),
        report: wide ? h(down.l - g, low, a.r + g, a.t + a.h * 0.78) : v(t.l + t.w * 0.75, t.t - g, t.l + t.w * 0.75, a.b + g),
      };
      svg.setAttribute("viewBox", `0 0 ${o.width} ${o.height}`);
      for (const lane of lanes) {
        svg.querySelectorAll(`[data-lane="${lane}"] path`).forEach((p) => p.setAttribute("d", paths[lane]));
        // the name of what travels sits on the middle of its stretch
        const p = svg.querySelector<SVGPathElement>(`[data-lane="${lane}"] path`)!;
        const m = p.getPointAtLength(p.getTotalLength() / 2);
        const text = svg.querySelector(`[data-lane="${lane}"] g`)!;
        const flat = !wide && (lane === "install" || lane === "observe"); // short and level: the name goes above or below
        text.setAttribute("transform", `translate(${m.x} ${m.y + (flat ? (lane === "install" ? -12 : 22) : 4)})`);
      }
    };
    draw();
    const ro = new ResizeObserver(draw);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  return (
    <div
      ref={root}
      className="loop-stage"
      role="img"
      aria-label="A loop of three parts. Claude Code saves a change, TUMR builds and installs it on the Android emulator, the app crashes, TUMR sends the crash back, Claude Code fixes it, TUMR builds again and the app runs."
    >
      <svg className="loop-wires" aria-hidden>
        <defs>
          <marker id="loop-arrow" viewBox="0 0 10 10" refX="7" refY="5" markerWidth="5" markerHeight="5" orient="auto-start-reverse" markerUnits="strokeWidth">
            <path d="M2 1.5 7 5 2 8.5" fill="none" stroke="context-stroke" strokeWidth="1.6" strokeLinejoin="round" />
          </marker>
        </defs>
        <Wire lane="save" words={["saved change", "saved fix"]} />
        <Wire lane="install" words={["app", "app"]} />
        <Wire lane="observe" words={["crash", "running"]} />
        <Wire lane="report" words={["file and line", "no problems"]} />
      </svg>

      <div data-part="agent" className="loop-agent">
        <Head name="Claude Code" role="AI agent" />
        <p className="loop-ask">
          <span>You</span>Make the = key blue.
        </p>
        <div className="loop-layers loop-code">
          <div data-l="work1" className="loop-gone">
            <Diff
              file="MainActivity.kt"
              lines={["+ private val Equals = Color(0xFF0A84FF)", '- key in Calculator.OPERATORS || key == "=" -> Accent', '+ key == "=" -> Equals', "+ key in Calculator.OPERATORS -> Accent"]}
            />
          </div>
          <div data-l="work2">
            <div data-l="report" className="loop-report">
              <span>SpokenNames.kt:17</span>
              Key x² is missing in the map.
            </div>
            <div data-l="diff2">
              <Diff file="SpokenNames.kt" lines={['- "%" to "percent",', '+ "x²" to "square",']} />
            </div>
          </div>
        </div>
        <p className="loop-layers loop-says">
          <span data-l="say-write" className="loop-gone">Writing code</span>
          <span data-l="say-done" className="loop-gone">Wants to stop: the change is made</span>
          <span data-l="say-back" className="loop-gone" data-tone="coral">Sent back: the app does not run</span>
          <span data-l="say-wait" className="loop-gone">Waits for the result</span>
          <span data-l="say-stop" data-tone="sage">Stops: the app is healthy</span>
        </p>
      </div>

      <div data-part="tumr" className="loop-tumr">
        <p className="loop-row" data-part="row-out">Build and install</p>
        <div className="loop-ring">
          <svg viewBox="0 0 200 200" aria-hidden>
            <defs>
              {["signal", "sage"].map((n) => (
                <mask key={n} id={`loop-mask-${n}`} maskUnits="userSpaceOnUse" x="0" y="0" width="200" height="200">
                  <circle cx="100" cy="100" r="82" fill="none" stroke="#fff" strokeWidth="24" pathLength="1" strokeDasharray="1 1" transform="rotate(-90 100 100)" data-l={`mask-${n}`} />
                </mask>
              ))}
            </defs>
            <Ticks stroke="var(--band-line)" />
            <g mask="url(#loop-mask-signal)">
              <Ticks stroke="var(--signal-light)" name="ring-signal" hidden />
            </g>
            <Ticks stroke="var(--coral)" name="ring-coral" hidden />
            <g mask="url(#loop-mask-sage)">
              <Ticks stroke="var(--sage)" name="ring-sage" />
            </g>
          </svg>
          <div className="loop-ring-text">
            <strong>TUMR</strong>
            <span className="loop-layers">
              <span data-l="st-watch" className="loop-gone">watching</span>
              <span data-l="st-build" className="loop-gone">building</span>
              <span data-l="st-crash" className="loop-gone" data-tone="coral">crashed</span>
              <span data-l="st-ready" data-tone="sage">ready</span>
            </span>
            <span className="loop-layers loop-round">
              <span data-l="round1" className="loop-gone">Round 1</span>
              <span data-l="round2">Round 2</span>
            </span>
          </div>
        </div>
        <p className="loop-row" data-part="row-back">Watch and report</p>
      </div>

      <div className="loop-device">
        <Head name="Android emulator" role="or your phone over USB" />
        <div className="loop-phone" data-part="phone" data-l="phone">
          <div className="loop-screen">
            <Shot name="before" file="fix-loop-before" hidden />
            <Shot name="home" file="fix-loop-crashed" hidden />
            <Shot name="fixed" file="fix-loop-calculator" />
          </div>
          <span data-l="glow-coral" className="loop-glow loop-gone" data-tone="coral" />
          <span data-l="glow-sage" className="loop-glow" data-tone="sage" />
        </div>
        <p className="loop-layers loop-says">
          <span data-l="dev-before" className="loop-gone">Before the change</span>
          <span data-l="dev-install" className="loop-gone">New version arrives</span>
          <span data-l="dev-crash" className="loop-gone" data-tone="coral">The app closed</span>
          <span data-l="dev-ready" data-tone="sage">The app runs</span>
        </p>
      </div>
    </div>
  );
}

function Head({ name, role }: { name: string; role: string }) {
  return (
    <p className="loop-head">
      <strong>{name}</strong>
      <span>{role}</span>
    </p>
  );
}

function Wire({ lane, words }: { lane: Lane; words: [string, string] }) {
  return (
    <g data-lane={lane}>
      <path className="loop-wire" markerEnd="url(#loop-arrow)" />
      <path className="loop-wire-lit" pathLength={1} data-l={`lit-${lane}`} />
      <path className="loop-comet" pathLength={1} data-l={`comet-${lane}`} />
      <g className="loop-word">
        <text data-l={`word1-${lane}`} className="loop-gone">
          {words[0]}
        </text>
        <text data-l={`word2-${lane}`}>{words[1]}</text>
      </g>
    </g>
  );
}

function Ticks({ stroke, name, hidden }: { stroke: string; name?: string; hidden?: boolean }) {
  return (
    <circle
      cx="100"
      cy="100"
      r="82"
      fill="none"
      stroke={stroke}
      strokeWidth="14"
      strokeDasharray={`${(RING / 60) * 0.42} ${(RING / 60) * 0.58}`}
      transform="rotate(-90 100 100)"
      data-l={name}
      className={hidden ? "loop-gone" : undefined}
    />
  );
}

function Shot({ name, file, hidden }: { name: string; file: string; hidden?: boolean }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element -- static export, pre-sized WebP
    <img src={`/images/${file}.webp`} alt="" width={540} height={1200} loading="lazy" decoding="async" data-l={`shot-${name}`} className={hidden ? "loop-gone" : undefined} />
  );
}
