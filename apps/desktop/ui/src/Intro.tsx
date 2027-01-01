// What TUMR is (the logo opens it, and a new PC starts here): the loop, played on the pixel
// phone, then the five steps with their real state, then what TUMR runs and where.
import { useEffect, useState, type CSSProperties } from "react";
import { ArrowRight, Check, Pause, Play } from "lucide-react";
import { useMateAtHand } from "./MateProjects";
import { PHASES, type Journey, type Phase } from "./Journey";
import { PixelPhone, type Mode, type Tone } from "./PixelPhone";
import { useAwake } from "./rest";

const STORY: { text: string; mode: Mode; label: string; tone: Tone; ms: number }[] = [
  { text: "Your agent writes some code", mode: "idle", label: "T", tone: "signal", ms: 2400 },
  { text: "TUMR builds it", mode: "starting", label: "T", tone: "coral", ms: 3400 },
  { text: "Your app runs on the phone", mode: "running", label: "T", tone: "sage", ms: 2800 },
  { text: "Something breaks", mode: "problem", label: "!", tone: "coral", ms: 2400 },
  { text: "Your agent gets the file and the line", mode: "starting", label: "!", tone: "coral", ms: 3400 },
  { text: "Fixed, and running again", mode: "running", label: "T", tone: "sage", ms: 3400 },
];

const TELLS: Record<Phase, string> = {
  project: "Bring an app you have, or let TUMR start a new one.",
  device: "Your own Android phone, an emulator, or both.",
  tools: "TUMR finds what is missing and installs it.",
  run: "Your app on the screen. Save a file, and it follows.",
  agent: "Your coding agent sees the app too, and fixes what breaks.",
};

export function Intro({ journey, fresh, onStart, onCreate, onHome, onPhase }: { journey: Journey; fresh: boolean; onStart: () => void; onCreate: () => void; onHome: () => void; onPhase: (p: Phase) => void }) {
  const mate = useMateAtHand();
  const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const [at, setAt] = useState(still ? 2 : 0);
  // it moves by itself, so it can be stopped
  const [paused, setPaused] = useState(still);
  const [progress, setProgress] = useState(0);
  const beat = STORY[at];
  const awake = useAwake();
  useEffect(() => {
    // nobody is here: it waits where it is
    if (paused || !awake) return;
    const t0 = Date.now();
    setProgress(0);
    const fill = beat.mode === "starting" ? window.setInterval(() => setProgress(Math.min(1, (Date.now() - t0) / (beat.ms - 300))), 160) : 0;
    const t = window.setTimeout(() => setAt((n) => (n + 1) % STORY.length), beat.ms);
    return () => {
      window.clearInterval(fill);
      window.clearTimeout(t);
    };
  }, [at, paused, awake]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <>
      <section className="hero intro" style={{ "--letters": 11 } as CSSProperties}>
        <div className="hero-text">
          <h1 className="hero-name">Your agent codes. TUMR runs it.</h1>
          <p className="lead">TUMR builds your app, puts it on a phone and tells your coding agent what went wrong, until it works.</p>
          <div className="hero-do">
            <button className="go" onClick={fresh ? onStart : onHome}>{fresh ? "Start with my app" : "Go to my projects"} <ArrowRight aria-hidden /></button>
            <button className="secondary" onClick={onCreate}>Create a new app</button>
          </div>
        </div>
        <div className="hero-phone">
          <PixelPhone label={beat.label} tone={beat.tone} mode={beat.mode} progress={progress} />
        </div>
        <div className="story-box">
        <ol className="story" aria-label="How TUMR works">
          {STORY.map((s, i) => (
            <li key={i}>
              <button className={i === at ? "now" : ""} aria-current={i === at ? "step" : undefined} onClick={() => { setAt(i); setPaused(true); }}>{s.text}</button>
            </li>
          ))}
        </ol>
        <button className="copy story-stop" onClick={() => setPaused((p) => !p)}>{paused ? <Play aria-hidden /> : <Pause aria-hidden />} {paused ? "Play" : "Pause"}</button>
        </div>
      </section>

      <section className="way">
        <h2>Five steps, once</h2>
        <ol>
          {PHASES.map(({ id, label, Icon }) => (
            <li key={id} className={journey.done[id] ? "done" : journey.next === id ? "next" : ""}>
              <button onClick={() => onPhase(id)}>
                <span className="way-icon">{journey.done[id] ? <><Check aria-hidden /><span className="sr-only">Done: </span></> : <Icon aria-hidden />}</span>
                <b>{label}</b>
                <span>{TELLS[id]}</span>
                <ArrowRight className="way-go" aria-hidden />
              </button>
            </li>
          ))}
        </ol>
      </section>

      <section className="runs">
        <h2>What it runs, and where</h2>
        <dl>
          <div><dt>Your app</dt><dd>Flutter, React Native, Expo, Kotlin, Java and web apps.</dd></div>
          <div><dt>Emulator</dt><dd>Phones, foldables and tablets in one window beside your editor.</dd></div>
          <div><dt>Your phone</dt><dd>Plug it in, and your app runs on real hardware.</dd></div>
          {mate && <div><dt>TUMR Mate</dt><dd>An app for your phone that opens your projects without installing each one.</dd></div>}
          <div><dt>Your agent</dt><dd>Claude Code, Codex, Grok Build, Antigravity and Copilot in VS Code.</dd></div>
          <div><dt>Your code</dt><dd>Is built on this PC, in your own folders.</dd></div>
        </dl>
      </section>
    </>
  );
}
