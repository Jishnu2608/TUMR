"use client";

import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Pause, Play, RotateCcw, StepForward } from "lucide-react";
import { gsap, prefersReducedMotion, registerGsap, refreshPriority, useGSAP } from "@/design-system/motion";
import { cn } from "@/lib/cn";
import { LoopStage } from "./LoopStage";
import { buildScene, playIntro } from "./scene";
import { runSeconds, sceneEnd, starts, steps } from "./loop-data";

const last = steps.length - 1;
const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
/** Where a chosen step rests: just before the next one begins, so its own movement is done. */
const settled = (i: number) => (i === last ? sceneEnd : starts[i + 1] - 0.05);

function stepAt(time: number) {
  let i = 0;
  while (i < last && time >= starts[i + 1]) i++;
  return i;
}

/** Second of the real run at a moment of the scene (straight lines between the recorded times). */
function runTimeAt(time: number) {
  const i = stepAt(time);
  const from = i === 0 ? 0 : steps[i - 1].at;
  const to = steps[i].at;
  const len = (i === last ? sceneEnd : starts[i + 1]) - starts[i];
  return Math.min(runSeconds, from + (to - from) * Math.min(1, ((time - starts[i]) / len) * 1.4));
}

/**
 * The scene with its controls. One paused GSAP timeline holds the whole run; play, pause, replay
 * and the eight steps only move its playhead. It starts once when the scene scrolls into view and
 * rests while it is off screen. The server sends the healthy end state, which is also what
 * reduced motion and a page without script show; with reduced motion the steps switch at once.
 */
export function LoopDemo({ exits }: { exits: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const tl = useRef<gsap.core.Timeline | null>(null);
  const clockEl = useRef<HTMLSpanElement>(null);
  const bars = useRef<(HTMLSpanElement | null)[]>([]);
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const wants = useRef(false); // the reader (or the first view) wants it to run
  const [step, setStep] = useState(last);
  const [peek, setPeek] = useState<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const [ended, setEnded] = useState(true);
  const [calm, setCalm] = useState(false);

  const paint = useCallback((time: number) => {
    const i = stepAt(time);
    setStep(i);
    setEnded(time >= sceneEnd - 0.01);
    if (clockEl.current) clockEl.current.textContent = clock(runTimeAt(time));
    bars.current.forEach((b, n) => {
      const end = n === last ? sceneEnd : starts[n + 1];
      if (b) b.style.transform = `scaleX(${Math.max(0, Math.min(1, (time - starts[n]) / (end - starts[n])))})`;
    });
  }, []);

  useGSAP(
    () => {
      const { ScrollTrigger } = registerGsap();
      const el = root.current;
      if (!el) return;
      const mm = gsap.matchMedia();
      mm.add({ calm: "(prefers-reduced-motion: reduce)", motion: "(prefers-reduced-motion: no-preference)" }, (ctx) => {
        const still = Boolean(ctx.conditions?.calm);
        setCalm(still);
        const t = buildScene(el);
        let intro: gsap.core.Timeline | null = null;
        t.eventCallback("onUpdate", () => paint(t.time()));
        t.eventCallback("onComplete", () => {
          wants.current = false;
          setPlaying(false);
        });
        tl.current = t;
        if (still) {
          t.time(sceneEnd);
          paint(sceneEnd);
        } else {
          paint(0);
          let begun = false;
          ScrollTrigger.create({
            trigger: el,
            // stacked, the scene is taller than half the screen: wait until the device is in view
            start: () => (window.innerWidth < 1200 ? "top 25%" : "top 60%"),
            end: "bottom 15%",
            refreshPriority: refreshPriority("loop"),
            onToggle: (self) => {
              if (self.isActive && !begun) {
                begun = true;
                intro = playIntro(el);
                wants.current = true;
              }
              if (!wants.current) return;
              if (self.isActive) t.play();
              else t.pause();
              setPlaying(self.isActive);
            },
          });
        }
        return () => {
          intro?.revert();
          t.kill();
          tl.current = null;
          wants.current = false;
          setPlaying(false);
        };
      });
      return () => mm.revert();
    },
    { scope: root },
  );

  // a hidden tab: rest, and go on when the reader is back
  useEffect(() => {
    const onHide = () => {
      if (!wants.current || !tl.current) return;
      if (document.hidden) tl.current.pause();
      else tl.current.play();
    };
    document.addEventListener("visibilitychange", onHide);
    return () => document.removeEventListener("visibilitychange", onHide);
  }, []);

  const run = (from?: number) => {
    if (!tl.current) return;
    wants.current = true;
    setPlaying(true);
    if (from !== undefined) tl.current.time(from);
    tl.current.play();
  };

  const rest = () => {
    wants.current = false;
    setPlaying(false);
    tl.current?.pause();
  };

  const go = (i: number) => {
    const t = tl.current;
    if (!t) return;
    rest();
    setPeek(null);
    if (prefersReducedMotion()) t.time(settled(i));
    else {
      // play the chosen step from its start, then rest on it
      t.time(starts[i]);
      gsap.killTweensOf(t);
      t.tweenTo(settled(i), { ease: "none", overwrite: true });
    }
    paint(prefersReducedMotion() ? settled(i) : starts[i]);
  };

  const main = () => {
    if (calm) go(ended ? 0 : Math.min(last, step + 1));
    else if (playing) rest();
    else {
      gsap.killTweensOf(tl.current);
      run(ended ? 0 : undefined);
    }
  };

  const onKey = (e: KeyboardEvent, i: number) => {
    const next = e.key === "ArrowRight" || e.key === "ArrowDown" ? (i + 1) % steps.length : e.key === "ArrowLeft" || e.key === "ArrowUp" ? (i + last) % steps.length : e.key === "Home" ? 0 : e.key === "End" ? last : -1;
    if (next < 0) return;
    e.preventDefault();
    go(next);
    tabs.current[next]?.focus();
  };

  const shown = steps[peek ?? step];
  const mainLabel = calm ? (ended ? "Start over" : "Next step") : playing ? "Pause" : ended ? "Replay" : "Play";
  const MainIcon = calm ? (ended ? RotateCcw : StepForward) : playing ? Pause : ended ? RotateCcw : Play;

  return (
    <div ref={root} className="loop" data-ended={ended ? "" : undefined}>
      <LoopStage />

      <div className="loop-transport">
        <div className="loop-buttons">
          <button type="button" className="btn btn-primary loop-main" onClick={main}>
            <MainIcon aria-hidden className="size-4" />
            {mainLabel}
          </button>
          {!calm && !ended && (
            <button
              type="button"
              className="btn loop-again"
              onClick={() => {
                gsap.killTweensOf(tl.current);
                run(0);
              }}
              aria-label="Replay from the start"
            >
              <RotateCcw aria-hidden className="size-4" />
            </button>
          )}
          <p className="loop-clock">
            <span ref={clockEl}>{clock(runSeconds)}</span>
            <span className="loop-clock-of"> of {clock(runSeconds)} in the real run</span>
          </p>
        </div>

        <div role="tablist" aria-label="Steps of the run" className="loop-steps">
          {steps.map((s, i) => (
            <button
              key={s.id}
              ref={(el) => {
                tabs.current[i] = el;
              }}
              type="button"
              role="tab"
              id={`loop-tab-${s.id}`}
              aria-selected={i === step}
              aria-controls="loop-panel"
              tabIndex={i === step ? 0 : -1}
              data-tone={s.tone}
              className={cn("loop-step", i <= step && "loop-step-past")}
              onClick={() => go(i)}
              onKeyDown={(e) => onKey(e, i)}
              onPointerEnter={(e) => e.pointerType === "mouse" && setPeek(i)}
              onPointerLeave={() => setPeek(null)}
            >
              <span aria-hidden className="loop-step-track">
                <span
                  ref={(el) => {
                    bars.current[i] = el;
                  }}
                />
              </span>
              <span className="loop-step-label">{s.label}</span>
              <span className="loop-step-time">{clock(s.at)}</span>
            </button>
          ))}
        </div>
      </div>

      <div className="loop-below">
        <div role="tabpanel" id="loop-panel" aria-labelledby={`loop-tab-${shown.id}`} tabIndex={0} className="loop-detail">
          <h3 className="t-sub">{shown.title}</h3>
          <p className="t-body mt-2 text-ink-2">{shown.why}</p>
          {shown.record && (
            <blockquote className={cn("loop-record", shown.record.mono && "font-mono text-[0.875rem]")} data-tone={shown.tone}>
              <cite>{shown.record.from}</cite>
              {shown.record.text}
            </blockquote>
          )}
          {shown.diff && <Diff file={shown.diff.file} lines={shown.diff.lines} />}
        </div>
        {exits}
      </div>
      <p className="t-desc loop-source">
        A recorded run of Claude Code on Maison Vale, a sample shop in React Native, on the Android emulator, played faster. We planted the error.
        TUMR runs apps on your phone over USB too.
      </p>
    </div>
  );
}

export function Diff({ file, lines }: { file: string; lines: string[] }) {
  return (
    <figure className="loop-diff">
      <figcaption>{file}</figcaption>
      <pre>
        {lines.map((l) => (
          <span key={l} data-diff={l[0] === "+" ? "add" : "del"}>
            {l}
          </span>
        ))}
      </pre>
    </figure>
  );
}
