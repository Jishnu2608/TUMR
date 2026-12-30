// The path from a folder to a running app that the coding agent looks after: five steps, top to
// bottom in the side bar. What is done comes from the PC itself (the plan, the runs, the
// connected agents), not from how far somebody clicked, so every project shows its own state.
import { useEffect, useRef, useState } from "react";
import { ArrowRight, Bot, Check, CircleHelp, FolderOpen, Gamepad2, House, Package, Play, Settings, Smartphone, type LucideIcon } from "lucide-react";
import { agentCli, call, type Step } from "./api";

export type Phase = "project" | "device" | "tools" | "run" | "agent";

export const PHASES: { id: Phase; label: string; Icon: LucideIcon; steps: Step[]; first: string }[] = [
  { id: "project", label: "Project", Icon: FolderOpen, steps: ["project", "scan"], first: "New or existing" },
  { id: "device", label: "Device", Icon: Smartphone, steps: ["target"], first: "Phone or emulator" },
  { id: "tools", label: "Tools", Icon: Package, steps: ["plan", "licences", "install", "ready"], first: "TUMR brings them" },
  { id: "run", label: "Run", Icon: Play, steps: ["run"], first: "See your app live" },
  { id: "agent", label: "Agent", Icon: Bot, steps: ["agents"], first: "It fixes, you watch" },
];
export const phaseOf = (step: Step): number => Math.max(0, PHASES.findIndex((p) => p.steps.includes(step)));

export { projectName as baseName } from "./names";
import { projectName as baseName } from "./names";
import { UpdateEntry } from "./Update";

const DEVICE: Record<string, string> = { phone: "Your phone", emulator: "Emulator", both: "Phone, emulator", mate: "TUMR Mate" };

export interface Journey {
  path: string;
  /** done, not done, or not known yet */
  done: Record<Phase, boolean | null>;
  /** what each step says about itself */
  says: Record<Phase, string>;
  missing: number | null;
  agents: string[] | null;
  /** where apps run: phone, emulator, both, mate; `null`: not chosen */
  device: string | null;
  /** the first step that is still open; none: everything is set up */
  next: Phase | null;
}

interface Facts { runs: number; last: string; exists: boolean; live: boolean; problems: number; installing: boolean }

const plans = new Map<string, number>();
const connected = new Map<string, string[]>();

/** `at` changes when the person goes to another page: what they did there may have changed things. */
export function useJourney(path: string, facts: Facts, at: string): Journey {
  const [device, setDevice] = useState<string | null | undefined>(undefined);
  const [, look] = useState(0);
  const latest = useRef(path);
  latest.current = path;
  useEffect(() => {
    let stop = false;
    call<any>("settings.run_on")
      .then((v) => !stop && setDevice(v?.chosen ? (v.mate ? "mate" : v.run_on) : null))
      .catch(() => undefined);
    // the project may be one of many somebody walks past in the row
    const t = window.setTimeout(() => {
      if (path)
        call<any>("project.plan", { path })
          .then((v) => {
            plans.set(path, (v?.plan?.items ?? []).filter((i: any) => i.action?.kind === "install").length);
            if (!stop) look((n) => n + 1);
          })
          .catch(() => {
            plans.delete(path);
            if (!stop) look((n) => n + 1);
          });
      agentCli<any[]>({ action: "clients", project: path })
        .then((rows) => {
          connected.set(path, rows.filter((r) => r.local_connected || r.project_connected || r.user_connected).map((r) => r.name));
          if (!stop) look((n) => n + 1);
        })
        .catch(() => undefined);
    }, 500);
    return () => {
      stop = true;
      window.clearTimeout(t);
    };
  }, [path, at, facts.installing]);

  const missing = path ? plans.get(path) ?? null : null;
  const agents = connected.get(path) ?? null;
  const done: Journey["done"] = {
    project: !!path && facts.exists,
    device: device === undefined ? null : !!device || facts.runs > 0,
    tools: !path ? false : facts.installing ? false : missing === null ? null : missing === 0,
    run: facts.runs > 0,
    agent: agents === null ? null : agents.length > 0,
  };
  const first = Object.fromEntries(PHASES.map((p) => [p.id, p.first])) as Record<Phase, string>;
  const says: Journey["says"] = {
    project: path ? baseName(path) : first.project,
    device: device ? DEVICE[device] ?? device : facts.runs > 0 ? "Emulator" : first.device,
    tools: facts.installing ? "Installing…" : missing === null ? first.tools : missing === 0 ? "All here" : `${missing} to install`,
    run: facts.live ? (facts.problems ? `${facts.problems} problem${facts.problems === 1 ? "" : "s"}` : "Running now") : facts.runs > 0 ? `Ran ${facts.last}` : first.run,
    agent: agents?.length ? `${agents[0]}${agents.length > 1 ? ` +${agents.length - 1}` : ""}` : first.agent,
  };
  return { path, done, says, missing, agents, device: device ?? null, next: PHASES.find((p) => done[p.id] === false)?.id ?? null };
}

export function Rail({ journey, live, view, phase, pocket, onLogo, onHome, onPhase, onHelp, onSettings, onPocket }: { journey: Journey; live: boolean; view: string; phase: Phase | null; pocket: boolean; onLogo: () => void; onHome: () => void; onPhase: (p: Phase) => void; onHelp: () => void; onSettings: () => void; onPocket: () => void }) {
  return (
    <nav className="side" aria-label="Main">
      <button className="mark" onClick={onLogo} aria-current={view === "intro" ? "page" : undefined} aria-label="What TUMR is" title="What TUMR is">
        <svg viewBox="16 0 80 96" aria-hidden="true">
          <path className="ink" d="M43 92H34A14 14 0 0 1 20 78V18A14 14 0 0 1 34 4H43V12H34A6 6 0 0 0 28 18V78A6 6 0 0 0 34 84H43Z" />
          <path className="ink" d="M46 4h8v8h-8ZM57 4h8v8h-8ZM68 13h8v8h-8ZM68 24h8v8h-8ZM68 35h8v8h-8Z" />
          <path className="blue" d="M48 48L92 48L92 59L81 59L81 70L70 70L70 81L59 81L59 92L48 92Z" />
        </svg>
        {/* seen only where the logo stands among the others, at the bottom of a narrow window */}
        <span className="mark-name">TUMR</span>
      </button>
      <button className="side-item" aria-current={view === "home" ? "page" : undefined} onClick={onHome}>
        <House aria-hidden />
        <span className="side-text"><b>Home</b><small>All your projects</small></span>
      </button>
      <ol className="path" aria-label="From your project to a running app">
        {PHASES.map(({ id, label, Icon }) => {
          const done = journey.done[id] === true;
          const next = journey.next === id;
          return (
            <li key={id} className={`${done ? "done" : ""}${next ? " next" : ""}${live && id === "run" ? " live" : ""}`}>
              <button className="side-item" aria-current={phase === id ? "step" : undefined} onClick={() => onPhase(id)} title={`${label}: ${journey.says[id]}${next ? " (next step)" : ""}`}>
                <Icon aria-hidden />
                <span className="side-text"><b>{label}</b><small>{journey.says[id]}</small></span>
                {done && <Check className="tick" aria-hidden />}
                {(done || next) && <span className="sr-only">{done ? ", done" : ", next step"}</span>}
              </button>
            </li>
          );
        })}
      </ol>
      <span className="side-gap" />
      <UpdateEntry />
      <button className="side-item" aria-current={view === "help" ? "page" : undefined} onClick={onHelp}>
        <CircleHelp aria-hidden />
        <span className="side-text"><b>Help</b><small>Guides and commands</small></span>
      </button>
      <button className="side-item" aria-current={view === "settings" ? "page" : undefined} onClick={onSettings}>
        <Settings aria-hidden />
        <span className="side-text"><b>Settings</b><small>And this PC</small></span>
      </button>
      <button className="side-item pocket-switch" aria-pressed={pocket} onClick={onPocket} title={pocket ? "Close Break (remembered)" : "Small games while a build runs"}>
        <Gamepad2 aria-hidden />
        <span className="side-text"><b>Break</b><small>Play while it builds</small></span>
      </button>
    </nav>
  );
}

/** Five short bars: how far this project is. */
export function Progress({ journey }: { journey: Journey }) {
  const n = PHASES.filter((p) => journey.done[p.id]).length;
  return (
    <span className="steps-done" role="img" aria-label={`${n} of ${PHASES.length} steps done`}>
      {PHASES.map((p) => <i key={p.id} className={journey.done[p.id] ? "on" : journey.next === p.id ? "next" : ""} />)}
    </span>
  );
}

/** One line on the home screen: what to do now, and the way there. */
export function NextHint({ journey, live, onPhase }: { journey: Journey; live: "no" | "running" | "problem"; onPhase: (p: Phase) => void }) {
  const n = journey.missing ?? 0;
  const agent = journey.agents?.[0];
  const [text, to, go]: [string, Phase | null, string] =
    live === "problem"
      ? agent
        ? [`${agent} hears about these when it finishes its turn. You can also send one yourself from the list.`, null, ""]
        : ["Connect your coding agent, and it gets each problem with file and line.", "agent", "Connect it"]
      : live === "running" && journey.next !== "agent"
        ? ["Change something in your code and save. The phone follows by itself.", null, ""]
        : journey.next === "device"
          ? ["Next: choose where it runs, on your phone or on an emulator.", "device", "Choose"]
          : journey.next === "tools"
            ? [n ? `Next: ${n === 1 ? "one tool is" : `${n} tools are`} missing. TUMR installs ${n === 1 ? "it" : "them"} for you.` : "Next: the tools. TUMR is bringing them.", "tools", "Show me"]
            : journey.next === "run"
              ? ["Next: press Run. The first build takes a few minutes, later ones seconds.", null, ""]
              : journey.next === "agent"
                ? ["Next: connect your coding agent, so it sees every error itself.", "agent", "Connect it"]
                : ["All set. Press Run, then save a file and watch the phone.", null, ""];
  return (
    <div className="next-hint" role="note">
      <Progress journey={journey} />
      <p>{text}{to && <> <button className="link" onClick={() => onPhase(to)}>{go} <ArrowRight aria-hidden /></button></>}</p>
    </div>
  );
}

/** What a person asks at each step, answered beside it. */
const HINTS: Record<Phase | "new", [string, string][]> = {
  new: [
    ["Which one?", "Ask your agent, or take the one with the least to download."],
    ["The package id", "The name of your app in Android and in the store. The suggestion is fine to start with."],
    ["What is in it?", "An empty app that starts. Your agent takes it from there."],
  ],
  project: [
    ["Which folder?", "The one you open in your editor. TUMR looks inside and tells you what it found."],
    ["Is anything changed?", "No. TUMR only reads your project here."],
    ["No app yet?", "Start a new one. TUMR makes a clean project that your agent can build on."],
  ],
  device: [
    ["Not sure?", "Take what is on your desk. You can change this at any time, also for one run."],
    ["Mate or its own app?", "Mate is quick for looking at many projects. Its own app is what your users will have."],
    ["The emulator", "Every screen size, foldables too, and nothing to plug in."],
  ],
  tools: [
    ["What are these?", "The programs that turn your code into an app. TUMR picks the versions your project asks for."],
    ["Your own setup", "Stays as it is. TUMR keeps its tools in a folder of its own."],
    ["Can I leave?", "Yes. An install goes on while you look around, and Tools brings you back to it."],
  ],
  run: [
    ["The first time", "A first build takes a few minutes. After that it is seconds."],
    ["While it runs", "Keep your editor open. Save a file and the app follows."],
    ["If it breaks", "You get the file and the line, in plain words."],
  ],
  agent: [
    ["What it gets", "The screen, the errors and the controls of your running app."],
    ["What it changes", "TUMR shows you every line before it is written."],
    ["No agent?", "Finish here. TUMR works without one, too."],
  ],
};

export function Hints({ phase, mate }: { phase: Phase | "new"; mate: boolean }) {
  return (
    <aside className="hints" aria-label="Good to know">
      <dl>
        {HINTS[phase].filter(([q]) => mate || !q.startsWith("Mate ")).map(([q, a]) => (
          <div key={q}>
            <dt>{q}</dt>
            <dd>{a}</dd>
          </div>
        ))}
      </dl>
    </aside>
  );
}
