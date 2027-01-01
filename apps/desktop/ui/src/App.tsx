import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { ArrowRight, CircleCheck, LoaderCircle } from "lucide-react";
import { Break, type Work } from "./Break";
import { ago, Home, PathOption, StartChoice, useHome, type Recent } from "./Home";
import { Commands, Help } from "./Help";
import { Intro } from "./Intro";
import { baseName, Hints, PHASES, phaseOf, Rail, useJourney, type Phase } from "./Journey";
import { call, DocsPage, inTauri, loadWizard, openDocs, openInEditor, openPreview, openProblems, pickFolder, saveWizard, size, Step, WizardState } from "./api";
import { MateRemove } from "./MateRemove";
import { BuildFile, EmulatorsNow, InstalledTools, RunTests, SigningKeys, TrustedFolders } from "./Manage";
import { UpdateToast } from "./Update";
import { AgentsStep } from "./Agents";
import { CreateWizard } from "./Create";
import { Why } from "./why";
import { Approvals, CopyAll } from "./Problems";
import { MateList, MateProject, useMateAtHand, type Choice } from "./MateProjects";
import { MateSteps } from "./MateStart";
import { here, listed, openOn, Shelf, useMyDevices, WhereOpen, type MyDevice } from "./Devices";
import { Modal, moveInside, stop, usePageFocus } from "./a11y";

const FRAMEWORK: Record<string, string> = {
  "android-native": "Android (Kotlin/Java)",
  flutter: "Flutter",
  "react-native": "React Native",
  expo: "Expo",
  web: "Web app (Chrome on the device)",
  unknown: "Not recognised",
  "expo-go": "Expo Go",
  "web-mobile": "Web app in Chrome",
};

function useAsync<T>(fn: () => Promise<T>, deps: unknown[]) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const run = () => {
    setLoading(true);
    setError(null);
    fn()
      .then(setData)
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  };
  useEffect(run, deps); // eslint-disable-line react-hooks/exhaustive-deps
  return { data, error, loading, reload: run };
}

export function Problem({ text, retry }: { text: string; retry?: () => void }) {
  return (
    <div className="problem" role="alert">
      <strong>Something went wrong.</strong> {text}
      {retry && (
        <button className="secondary" onClick={retry}>
          Try again
        </button>
      )}
    </div>
  );
}

export function Busy({ text }: { text: string }) {
  return <p className="busy">{text}</p>;
}

/** What the Core calls the kinds of project in its list of runs. */
const ADAPTER: Record<string, string> = { "android-native": "gradle-android", flutter: "flutter", "react-native": "react-native", expo: "react-native", web: "web" };

type View = "intro" | "home" | "step" | "help" | "settings";

/** Below this Break has no room of its own: it comes as a drawer. */
const NARROW = "(max-width: 979px)";

export function App() {
  const [state, setState] = useState<WizardState | null>(null);
  const home = useHome();
  const [view, setView] = useState<View>("home");
  // the project whose path the side bar shows: the picked one, else the one in setup, else the last
  const [picked, setPicked] = useState<string | null>(null);
  // Project: which of its two ways is open; `blank` is a project that has no folder yet
  const [way, setWay] = useState<"choose" | "open" | "new">("choose");
  const [blank, setBlank] = useState(false);
  const touched = useRef(false);
  const mate = useMateAtHand();
  const [changed, setChanged] = useState(0);
  // the step Help was asked from
  const [from, setFrom] = useState<Step | null>(null);
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches);
  const [drawer, setDrawer] = useState(false);
  const [room, setRoom] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  useEffect(() => {
    const look = () => setRoom({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", look);
    return () => window.removeEventListener("resize", look);
  }, []);
  // AUD-P3-38: the panel at the right can be switched off, and the choice is remembered on this PC
  const [pocket, setPocket] = useState(() => {
    try {
      // UX-AUDIT-01 A-04: it starts hidden below 1600 px; a choice the user made always wins.
      const saved = localStorage.getItem("tumr.pocket");
      if (saved) return saved !== "off";
      return window.innerWidth >= 1600;
    } catch {
      return true;
    }
  });
  const togglePocket = () => {
    if (narrow) return setDrawer((on) => !on);
    setPocket((on) => {
      try {
        localStorage.setItem("tumr.pocket", on ? "off" : "on");
      } catch {
        /* not remembered: still switched for now */
      }
      return !on;
    });
  };
  useEffect(() => {
    document.body.classList.add("tumr-main");
    const m = window.matchMedia(NARROW);
    const look = () => {
      setNarrow(m.matches);
      setDrawer(false);
    };
    m.addEventListener("change", look);
    return () => m.removeEventListener("change", look);
  }, []);
  useEffect(() => {
    loadWizard()
      .then((s) => {
        const saved = s ?? { step: "project" as Step, projectPath: "" };
        setState(saved.step === "scan" ? { ...saved, step: "project" } : saved);
        // an install that runs is what the person came back for
        if (saved.jobId) {
          touched.current = true;
          setView("step");
        }
      })
      .catch(() => setState({ step: "project", projectPath: "" }));
  }, []);
  // a new page begins at its top
  const page = useRef<HTMLDivElement>(null);
  const main = useRef<HTMLElement>(null);
  useEffect(() => { page.current?.scrollTo(0, 0); }, [view, state?.step]);

  const go = (next: Partial<WizardState>) => {
    setState((s) => {
      const merged = { ...(s as WizardState), ...next };
      saveWizard(merged).catch(() => undefined);
      return merged;
    });
  };

  const lastProject = home?.recent.find((r) => r.exists)?.path ?? "";
  const wanted = picked ?? (state?.projectPath || lastProject);
  const known = !!home?.recent.some((r) => r.path === wanted);
  // a project that never ran is not in the Core's list: it is looked at here, so Home shows it too
  const [newcomer, setNewcomer] = useState<Recent | null>(null);
  const [gone, setGone] = useState("");
  useEffect(() => {
    if (!home || !wanted || known) return;
    let stop = false;
    call<any>("project.detect", { path: wanted })
      .then((v) => {
        const adapter = ADAPTER[v?.detection?.framework ?? ""];
        if (stop) return;
        if (adapter) setNewcomer({ path: wanted, adapter, last_run_unix: 0, runs: 0, exists: true });
        else setGone(wanted);
      })
      .catch(() => !stop && setGone(wanted));
    return () => { stop = true; };
  }, [wanted, known, !home]);
  // a saved folder that is no project any more gives way to the last one that ran
  const path = blank ? "" : gone === wanted && !known ? lastProject : wanted;
  const entry = home?.recent.find((r) => r.path === path) ?? (newcomer?.path === path ? newcomer : undefined);
  const shownHome = home && newcomer && newcomer.path === path && !known ? { ...home, recent: [newcomer, ...home.recent] } : home;
  const live = !!home?.run && home.run.project === path && !!home.session && !["stopped", "idle"].includes(home.session.state);
  const journey = useJourney(
    path,
    { runs: entry?.runs ?? 0, last: entry?.runs ? ago(entry.last_run_unix) : "", exists: entry?.exists ?? true, live, problems: live ? home!.problems.total : 0, installing: !!state?.jobId && state.projectPath === path },
    `${view} ${state?.step} ${changed}`,
  );
  // an install goes on while its page is closed: notice its end from anywhere
  const away = state?.jobId && !(view === "step" && state.step === "install") ? state.jobId : null;
  useEffect(() => {
    if (!away) return;
    const t = window.setInterval(() => {
      call<any>("install.status", { job_id: away })
        .then((v) => v.state === "done" && go({ jobId: undefined }))
        .catch(() => undefined);
    }, 3000);
    return () => window.clearInterval(t);
  }, [away]); // eslint-disable-line react-hooks/exhaustive-deps
  const fresh = !!home && home.recent.length === 0 && !path;
  // a PC without a project begins with what TUMR is
  useEffect(() => {
    if (fresh && !touched.current) setView("intro");
  }, [fresh]);

  if (!state) return <Busy text="Starting…" />;
  const show = (v: View) => {
    touched.current = true;
    setBlank(false);
    setView(v);
  };
  const pick = (p: string) => {
    setPicked(p);
    // an install that runs keeps its own project
    if (!state.jobId) go({ projectPath: p });
  };
  const openPhase = (p: Phase, on: string = path) => {
    show("step");
    if (p === "project") {
      setWay(on ? "open" : "choose");
      return go({ step: "project" });
    }
    const step: Step = p === "device" ? "target" : p === "tools" ? (state.jobId ? "install" : "plan") : p === "run" ? "run" : "agents";
    go(state.jobId ? { step } : { step, projectPath: on });
  };
  const add = (w: "choose" | "open" | "new") => {
    show("step");
    setBlank(true);
    setWay(w);
    go({ step: "project" });
  };
  // the folder is known now: it is the project of every step that follows
  const settle = (p: string) => {
    setBlank(false);
    setPicked(p);
    go({ step: "target", projectPath: p, jobId: undefined });
  };
  const shown = narrow ? drawer : pocket;
  // the side bar keeps its words as long as the page beside it has room
  const small = room.w <= (shown && !narrow ? 1420 : 1120) || room.h <= 660;
  const doing = home?.session?.state ?? "";
  const work: Work = ["preparing", "booting", "building", "launching"].includes(doing) ? "building" : ["running", "reloading"].includes(doing) ? "up" : /failed|crashed|error/.test(doing) ? "failed" : "none";
  const phase = PHASES[phaseOf(state.step)];
  const pageName = view === "step" ? phase.label : { intro: "What TUMR is", home: "Home", help: "Help", settings: "Settings" }[view];
  const needs = (phase.id === "tools" || phase.id === "run") && !path;

  return (
    <div className={`frame${shown ? " with-pocket" : ""}${small ? " small" : ""}`}>
      <PageFocus page={main} name={pageName} at={`${view} ${view === "step" ? state.step : ""}`} />
      <button className="skip" onClick={() => main.current?.focus()}>Skip to the page</button>
      <Rail journey={journey} live={live} view={view} phase={view === "step" ? phase.id : null} pocket={shown} onLogo={() => show("intro")} onHome={() => show("home")} onPhase={openPhase} onHelp={() => { setFrom(view === "step" ? state.step : null); show("help"); }} onSettings={() => show("settings")} onPocket={togglePocket} />
      <div className="middle">
        {/* #54: agents waiting for an answer (run a folder, switch the device), also here */}
        <Approvals className="ap-main" />
        <div className="page" ref={page}>
          <div className={`page-in at-${view}`}>
            <main key={view} ref={main} tabIndex={-1} aria-label={pageName}>
              {/* each page has one name above its headings; Home and the logo's page show theirs */}
              {view !== "home" && view !== "intro" && <h1 className="sr-only">{pageName}</h1>}
              {view === "intro" && <Intro journey={journey} fresh={fresh} onStart={() => add("open")} onCreate={() => add("new")} onHome={() => show("home")} onPhase={openPhase} />}
              {view === "home" && <Home summary={shownHome} journey={journey} picked={path} onPick={pick} onPhase={openPhase} onAdd={add} />}
              {view === "help" && <Help here={from ? STEP_DOCS[from] : null} journey={journey} />}
              {view === "settings" && <SettingsView projects={shownHome?.recent ?? []} onDevice={() => openPhase("device")} />}
              {view === "step" && (
                <div className="step">
                  <div className="step-body" key={state.step}>
                    <p className="step-head">
                      Step {phaseOf(state.step) + 1} of {PHASES.length}
                      {path && <> for <b title={path}>{baseName(path)}</b></>}
                    </p>
                    {needs ? (
                      <section>
                        <h2>First, a project</h2>
                        <p className="why">This step works on a project. Bring one you have, or start a new one.</p>
                        <StartChoice onPick={add} />
                        {phase.id === "tools" && <InstalledTools />}
                      </section>
                    ) : (
                      <StepPage run={live || home?.run ? { device: home?.session?.serial ?? home?.run?.serial ?? "", project: baseName(home?.run?.project ?? ""), path: home?.run?.project ?? "", route: home?.run?.route } : null} state={state} path={path} blank={blank} way={way} setWay={setWay} go={go} missing={journey.missing} settled={journey.done.device === true} onDevice={() => setChanged((n) => n + 1)} onSettle={settle} onHome={() => show("home")} onPc={() => show("settings")} />
                    )}
                    {!needs && <Commands phase={phase.id} fresh={phase.id === "project" && way === "new"} journey={journey} />}
                    {!needs && way !== "new" && <StepDocs step={state.step} />}
                  </div>
                  <Hints phase={phase.id === "project" && way === "new" ? "new" : phase.id} mate={mate} />
                </div>
              )}
            </main>
            {!inTauri && <p className="demo">Browser preview with sample data — open the desktop app for real results.</p>}
          </div>
        </div>
        <UpdateToast />
      </div>
      <PocketPlace shown={shown} drawer={narrow} onClose={() => setDrawer(false)}>
        <Break work={work} project={baseName(home?.run?.project ?? path) || "Your app"} />
      </PocketPlace>
    </div>
  );
}

/** A component of its own, as the frame shows nothing before the state is read. */
function PageFocus({ page, name, at }: { page: RefObject<HTMLElement>; name: string; at: string }) {
  usePageFocus(page, name, at);
  return null;
}

/** The panel at the right slides in and out; it is there only while it can be seen. */
function PocketPlace({ shown, drawer, onClose, children }: { shown: boolean; drawer: boolean; onClose: () => void; children: ReactNode }) {
  const [there, setThere] = useState(shown);
  useEffect(() => {
    if (shown) return setThere(true);
    const t = window.setTimeout(() => setThere(false), 420);
    return () => window.clearTimeout(t);
  }, [shown]);
  // as a drawer it lies over the page: it takes the focus, Escape closes it and gives it back
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!drawer || !shown) return;
    const from = document.activeElement as HTMLElement | null;
    const t = window.setTimeout(() => box.current?.querySelector<HTMLElement>('[role="radio"][tabindex="0"]')?.focus(), 60);
    return () => {
      window.clearTimeout(t);
      from?.focus();
    };
  }, [drawer, shown]);
  return (
    <>
      {drawer && shown && <button className="pocket-shade" tabIndex={-1} aria-label="Close Break" onClick={onClose} />}
      <div ref={box} className={`pocket${drawer ? " drawer" : ""}${shown ? " in" : ""}`} onKeyDown={(e) => { if (drawer && e.key === "Escape") onClose(); }}>
        <div className="pocket-in">{there && children}</div>
      </div>
    </>
  );
}

interface StepPageProps {
  /** what runs now, and where */
  run: NowRuns | null;
  state: WizardState;
  path: string;
  blank: boolean;
  way: "choose" | "open" | "new";
  setWay: (w: "choose" | "open" | "new") => void;
  go: (n: Partial<WizardState>) => void;
  missing: number | null;
  /** a device is chosen, or the project ran on the usual one */
  settled: boolean;
  onDevice: () => void;
  onSettle: (path: string) => void;
  onHome: () => void;
  onPc: () => void;
}

/** The page of one step. Tools has more than one: the list, the licences, the install, the check. */
function StepPage({ run, state, path, blank, way, setWay, go, missing, settled, onDevice, onSettle, onHome, onPc }: StepPageProps) {
  switch (state.step) {
    case "target":
      return <TargetStep run={run} path={path} settled={settled} onChanged={onDevice} onBack={() => { setWay("open"); go({ step: "project" }); }} onNext={() => go({ step: state.jobId ? "install" : "plan" })} />;
    case "plan":
      return <PlanStep path={path} onPc={onPc} onBack={() => go({ step: "target" })} onNext={(needsLicences, nothing) => go({ step: nothing ? "run" : needsLicences ? "licences" : "install", projectPath: path })} />;
    case "licences":
      return <LicenceStep path={path} onBack={() => go({ step: "plan" })} onNext={() => go({ step: "install" })} />;
    case "install":
      return <InstallStep path={state.projectPath} jobId={state.jobId} onJob={(jobId) => go({ jobId })} onBack={() => go({ step: "plan", jobId: undefined })} onDone={() => go({ step: "ready", jobId: undefined })} />;
    case "ready":
      return <ReadyStep onBack={() => go({ step: "plan" })} onNext={() => go({ step: "run" })} />;
    case "run":
      return <RunStep run={run} path={path} missing={missing} onTools={() => go({ step: state.jobId ? "install" : "plan" })} onBack={() => go({ step: "plan" })} onNext={() => go({ step: "agents" })} />;
    case "agents":
      return <AgentsStep project={path} onBack={() => go({ step: "run" })} onDone={onHome} />;
    default:
      if (way === "choose")
        return (
          <section>
            <h2>Start with your app</h2>
            <p className="why">Do you have one already, or shall TUMR start a new one with you?</p>
            <StartChoice onPick={setWay} />
          </section>
        );
      return (
        <>
          <div className="segmented ways" role="radiogroup" aria-label="Your project" onKeyDown={moveInside}>
            <button type="button" role="radio" aria-checked={way === "open"} tabIndex={stop(way === "open", true, false)} className={way === "open" ? "on" : ""} onClick={() => setWay("open")}>I have one</button>
            <button type="button" role="radio" aria-checked={way === "new"} tabIndex={stop(way === "new", false, false)} className={way === "new" ? "on" : ""} onClick={() => setWay("new")}>Start a new one</button>
          </div>
          {way === "open" ? <ProjectStep path={blank ? "" : path} onBack={onHome} onNext={onSettle} /> : <CreateWizard onClose={() => setWay("choose")} onNext={onSettle} />}
        </>
      );
  }
}

/** Each wizard step links to the part of the guide that explains it (9.6). */
const STEP_DOCS: Record<Step, [DocsPage, string, string]> = {
  scan: ["getting-started", "2-first-setup", "What the scan checks"],
  project: ["getting-started", "2-first-setup", "Choosing a project"],
  target: ["getting-started", "2-first-setup", "Phone, emulator or both"],
  plan: ["getting-started", "2-first-setup", "What gets installed"],
  licences: ["getting-started", "2-first-setup", "About the licences"],
  install: ["troubleshooting", "environment", "If an install fails"],
  ready: ["getting-started", "3-your-first-app", "Running your app"],
  run: ["getting-started", "3-your-first-app", "Running your app"],
  agents: ["agents", "connect-an-agent", "Connecting coding agents"],
};

function StepDocs({ step }: { step: Step }) {
  const [page, anchor, label] = STEP_DOCS[step];
  return (
    <p className="step-docs small">
      <button className="link" onClick={() => openDocs(page, anchor).catch(() => undefined)}>
        {label} (guide) ↗
      </button>
    </p>
  );
}

const ORIGIN: Record<string, string> = {
  managed: "installed by Toolchain Universal Mobile Runtime",
  envvar: "named by an environment variable",
  path: "on PATH",
  registry: "Windows registry",
  commondir: "install folder",
  androidstudio: "inside Android Studio",
};
const TOOL_NAME: Record<string, string> = { flutter: "Flutter", node: "Node.js", npm: "npm", git: "Git", "android-cli": "Android CLI", yarn: "Yarn", pnpm: "pnpm", bun: "Bun" };

function origins(o: string[] | undefined): string {
  return (o ?? []).map((x) => ORIGIN[x.toLowerCase().replace(/[-_]/g, "")] ?? x).join(", ");
}

function health(h: { state: string; detail?: string } | undefined): { ok: boolean; text: string } {
  if (!h || h.state === "ok") return { ok: true, text: "works" };
  if (h.state === "broken") return { ok: false, text: `not working: ${h.detail ?? ""}` };
  return { ok: true, text: "not checked" };
}

/** AUD-P2-18: every tool the scan found, with its version, where it is and whether it runs. */
function ToolsFound({ r }: { r: any }) {
  type Row = { name: string; version: string; where: string; from: string; ok: boolean; status: string; role?: string };
  const rows: Row[] = [];
  for (const j of r.jdks ?? []) {
    const h = health(j.health);
    rows.push({ name: `${j.is_jdk ? "JDK" : "Java runtime (no JDK)"}${j.vendor ? ` · ${j.vendor}` : ""}`, version: j.version ?? (j.major ? String(j.major) : "?"), where: j.home, from: origins(j.origins), ok: h.ok && j.is_jdk, status: j.is_jdk ? h.text : "a JRE: Gradle needs a JDK" });
  }
  for (const sdk of r.android_sdks ?? []) {
    const adb = health(sdk.adb);
    const emu = health(sdk.emulator);
    const pt = (sdk.packages ?? []).find((p: any) => p.path === "platform-tools");
    // AUD-P3-39: the runtime builds and runs apps with its own SDK; any other one is left as it is
    const own = (sdk.origins ?? []).some((o: string) => o.toLowerCase() === "managed");
    const many = (r.android_sdks ?? []).length > 1;
    const role = own
      ? "builds and runs your apps"
      : many
        ? "yours (for example Android Studio's): not used and not changed"
        : "yours: not changed; the runtime installs its own SDK for builds";
    rows.push({ name: "Android SDK", version: `${(sdk.packages ?? []).length} packages${pt?.version ? ` · adb ${pt.version}` : ""}`, where: sdk.root, from: origins(sdk.origins), ok: adb.ok && emu.ok, status: `adb ${adb.text}, emulator ${emu.text}`, role });
  }
  for (const t of r.tools ?? []) {
    const h = health(t.health);
    rows.push({ name: TOOL_NAME[t.name] ?? t.name, version: t.version ?? "?", where: t.path, from: origins(t.origins), ok: h.ok, status: h.text });
  }
  if (!rows.length) return <p className="muted">No development tools found yet: the plan installs what your project needs.</p>;
  return (
    <table className="plan tools-found">
      <tbody>
        {rows.map((x, i) => (
          <tr key={i}>
            <td>
              <span className={`tag ${x.ok ? "reuse" : "install"}`}>{x.ok ? "OK" : "Check"}</span>
            </td>
            <td>
              {x.name} <span className="muted">{x.version}</span>{" "}
              {x.role && <span className={`tag ${x.role.startsWith("builds") ? "reuse" : ""} tool-role`}>{x.role}</span>}
              <div className="muted small" title={x.where}>
                {x.where && <code>{x.where}</code>}
                {[x.from, !x.ok || x.status !== "works" ? x.status : ""]
                  .filter(Boolean)
                  .map((t) => ` · ${t}`)
                  .join("")}
              </div>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** This computer: what it can do, in large; every tool found, one click away. */
function PcView() {
  const { data, error, loading, reload } = useAsync(() => call("env.scan"), []);
  if (loading) return <Busy text="Looking at this computer (a few seconds)…" />;
  if (error) return <Problem text={error} retry={reload} />;
  const r: any = data;
  const v = r.host.virtualization;
  const ready = r.readiness.filter((p: any) => p.ready).length;
  const memory = r.host.ram_total_bytes >= 8 * 1073741824;
  const disk = r.host.disk_free_bytes >= 20 * 1073741824;
  const good = r.host.windows_11 && memory && disk && v.acceleration_available;
  const tools = r.jdks.length + r.android_sdks.length + (r.tools ?? []).length;
  return (
    <section>
      <h2>{good ? "Your PC is ready" : "Your PC, looked at"}</h2>
      <Why step="scan" />
      <div className="facts">
        <Fact label="Memory" value={size(r.host.ram_total_bytes)} ok={memory} />
        <Fact label="Free for tools" value={size(r.host.disk_free_bytes)} ok={disk} />
        <Fact label="Windows build" value={String(r.host.windows_build)} ok={r.host.windows_11} />
        <Fact label="Fast emulator" value={v.acceleration_available ? "Yes" : "No"} ok={v.acceleration_available} note={v.acceleration_available ? undefined : v.whpx} />
      </div>
      <h3>What it can build now</h3>
      <ul className="readiness">
        {r.readiness.map((p: any) => (
          <li key={p.profile} className={p.ready ? "is" : ""}>
            <span className="px" aria-hidden="true" />
            <span>{FRAMEWORK[p.profile.replace("-android", "")] ?? p.profile}</span>
            <span className={p.ready ? "ok" : "muted"}>{p.ready ? "Ready" : `TUMR brings ${p.missing.join(", ")}`}</span>
          </li>
        ))}
      </ul>
      <details className="found" open={ready === 0 || undefined}>
        <summary>{tools} tools found</summary>
        <ToolsFound r={r} />
      </details>
      <LoadNow />
    </section>
  );
}

function Fact({ label, value, ok, note }: { label: string; value: string; ok: boolean; note?: string }) {
  const [, number, unit] = value.match(/^([\d.,]+)\s*(\D*)$/) ?? [null, value, ""];
  return (
    <div className="fact">
      <span className={ok ? "value" : "value warn"}>{number}{unit && <small> {unit}</small>}</span>
      <span className="label">{label}{note ? `: ${note}` : ""}</span>
    </div>
  );
}

function ProjectStep({ path, onBack, onNext }: { path: string; onBack: () => void; onNext: (p: string) => void }) {
  const [input, setInput] = useState(path);
  const [result, setResult] = useState<any>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // UX-AUDIT-01 A-01: a detection belongs to the path it checked. Editing the path clears it,
  // and an answer for a path that is no longer the latest request is dropped.
  const latest = useRef("");
  const detect = (p: string) => {
    const target = p.trim();
    latest.current = target;
    setBusy(true);
    setError(null);
    call("project.detect", { path: target })
      .then((r) => {
        if (latest.current === target) setResult(r);
      })
      .catch((e) => {
        if (latest.current !== target) return;
        setResult(null);
        setError(String(e));
      })
      .finally(() => {
        if (latest.current === target) setBusy(false);
      });
  };
  const edit = (v: string) => {
    setInput(v);
    if (v.trim() !== latest.current) {
      latest.current = "";
      setResult(null);
      setError(null);
      setBusy(false);
    }
  };
  // OPT-2: check a typed path once typing pauses (no Check click needed). Only a full path
  // (a drive or a share): a half-typed "D:\Wo" is not looked up.
  useEffect(() => {
    const p = input.trim();
    if (!/^([a-zA-Z]:[\\/]|\\\\)./.test(p) || p === latest.current) return;
    const t = window.setTimeout(() => p !== latest.current && detect(p), 600);
    return () => window.clearTimeout(t);
  }, [input]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (path) detect(path);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const [typing, setTyping] = useState(false);
  const choose = async () => {
    const p = await pickFolder(input.trim() || undefined).catch((e) => {
      setError(String(e));
      return null;
    });
    if (p) {
      setInput(p);
      detect(p);
    }
  };
  // AUD-P3-23: a themed confirmation in the card instead of the browser's confirm() box
  const [asking, setAsking] = useState(false);
  const trust = () => {
    setAsking(false);
    call("project.trust", { path: input.trim(), trusted: true }).then(() => detect(input));
  };
  const d = result?.detection;
  const unknown = d?.framework === "unknown";
  return (
    <section>
      <h2>Bring your project</h2>
      <Why step="project" />
      <div className="picker">
        <button className={d && !unknown ? "secondary" : "go"} onClick={choose} disabled={busy}>
          {input.trim() ? "Choose another folder…" : "Choose your app's folder…"}
        </button>
        {input.trim() && !typing && (
          <span className="picked" title={input}>
            <code>{input}</code>
            {busy && <span className="muted"> · checking…</span>}
          </span>
        )}
      </div>
      <p className="small muted">
        The folder with your app's <code>pubspec.yaml</code>, <code>package.json</code> or <code>settings.gradle</code>.</p>
      {typing ? (
        <div className="row">
          <input id="path" aria-label="Project folder (full path)" value={input} placeholder="D:\Work\my-app" onChange={(e) => edit(e.target.value)} onKeyDown={(e) => e.key === "Enter" && detect(input)} autoFocus />
          <button className="secondary" onClick={() => detect(input)} disabled={!input.trim() || busy}>
            {busy ? "Checking…" : "Check"}
          </button>
        </div>
      ) : (
        <p className="small">
          <button className="link" onClick={() => setTyping(true)}>Type a path instead</button>
        </p>
      )}
      {error && (
        // AUD-P2-19: the Core says what is wrong with the path; no "Something went wrong"
        <div className="problem" role="alert">{error.replace(/^Error:\s*/, "")}</div>
      )}
      {d && (
        <div className="card">
          {unknown ? (
            <p className="big">
              {d.candidates.length > 0 ? "No app right in this folder" : "No mobile app found here"}
            </p>
          ) : (
            <p className="big">
              {FRAMEWORK[d.framework] ?? d.framework} <span className="muted">· {d.confidence} % sure</span>
            </p>
          )}
          {unknown && d.candidates.length === 0 && (
            <p>
              Pick the folder that holds <code>pubspec.yaml</code> (Flutter), <code>package.json</code> (React Native, Expo, a web app), <code>index.html</code> (a plain web page) or{" "}
              <code>settings.gradle</code> (Android).
            </p>
          )}
          <ul className="evidence">
            {d.evidence.map((e: any, i: number) => (
              <li key={i}>
                <code>{e.file}</code> — {e.says}
              </li>
            ))}
          </ul>
          {d.candidates.length > 0 && (
            <>
              <p>{unknown ? "These folders inside it hold one; pick yours:" : "Projects inside this folder:"}</p>
              <ul>
                {d.candidates.map((c: any) => (
                  <li key={c.path}>
                    <button className="link" onClick={() => { const p = `${input.replace(/[\\/]+$/, "")}\\${c.path}`; setInput(p); detect(p); }}>
                      {c.path}
                    </button>{" "}
                    {FRAMEWORK[c.framework]} ({c.confidence} %)
                  </li>
                ))}
              </ul>
            </>
          )}
          {!unknown && !asking && (
            <p className="muted">
              {result.trusted ? "Trusted: builds may run this project's scripts." : "Not trusted yet — you will be asked before the first build."}{" "}
              {!result.trusted && (
                <button className="link" onClick={() => setAsking(true)}>
                  Trust now
                </button>
              )}
            </p>
          )}
          {asking && <TrustPrompt onTrust={trust} onCancel={() => setAsking(false)} />}
        </div>
      )}
      <Nav onBack={onBack} onNext={() => onNext(input.trim())} nextDisabled={busy || !d || d.framework === "unknown" || latest.current !== input.trim()} nextLabel="Next: where it runs" />
    </section>
  );
}

function PlanStep({ path, onPc, onBack, onNext }: { path: string; onPc: () => void; onBack: () => void; onNext: (needsLicences: boolean, nothing: boolean) => void }) {
  const { data, error, loading, reload } = useAsync(() => call("install.prepare", { path }), [path]);
  const [admin, setAdmin] = useState<Record<string, string>>({});
  if (loading) return <Busy text="Reading the project and official release information…" />;
  if (error) return <Problem text={error} retry={reload} />;
  const plan = (data as any).plan;
  const prepared = (data as any).prepared;
  const installs = plan.items.filter((i: any) => i.action.kind === "install");
  const runAdmin = (id: string) =>
    call("admin.run", { action: id })
      .then((r: any) => setAdmin((a) => ({ ...a, [id]: `${r.status}: ${r.message}` })))
      .catch((e) => setAdmin((a) => ({ ...a, [id]: String(e) })));
  const blocking = plan.admin_actions.some((a: any) => a.required && !admin[a.id]?.startsWith("done") && !admin[a.id]?.startsWith("already"));
  return (
    <section>
      <h2>{installs.length === 0 ? "Everything is here" : "What your app needs"}</h2>
      <Why step="plan" />
      <PcLine onPc={onPc} />
      <table className="plan">
        <tbody>
          {plan.items.map((i: any) => (
            <tr key={i.component + (i.package ?? "")}>
              <td>
                <span className={i.action.kind === "install" ? "tag install" : "tag reuse"}>{i.action.kind === "install" ? "Install" : "Reuse"}</span>
              </td>
              <td>
                {i.title} {i.version && <span className="muted">{i.version}</span>}
                <div className="muted small">{i.reason}</div>
              </td>
              <td className="num">{i.action.kind === "install" ? `~${size(i.approx_download_bytes)}` : ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p>
        {/* AUD-P3-34: say it plainly when there is nothing to download */}
        {installs.length === 0
          ? `Everything is already installed · free ${size(plan.disk_free_bytes)}`
          : `Download about ${size(plan.total_download_bytes)} · free ${size(plan.disk_free_bytes)}`}
        {!plan.disk_ok && <strong className="warn"> — not enough free space</strong>}
      </p>
      {plan.admin_actions.length > 0 && (
        <div className="card">
          <h3>Needs administrator permission</h3>
          {plan.admin_actions.map((a: any) => (
            <div key={a.id} className="row">
              <div>
                <strong>{a.title}</strong> {a.required ? "(required)" : "(recommended)"}
                <div className="muted small">
                  {a.reason}
                  {a.reboot ? " · restart needed" : ""}
                </div>
                {admin[a.id] && <div className="small">{admin[a.id]}</div>}
              </div>
              <button className="secondary" onClick={() => runAdmin(a.id)}>
                Turn on…
              </button>
            </div>
          ))}
        </div>
      )}
      {(plan.notes ?? []).length > 0 && (
        <div className="note" role="note">
          <strong>Good to know</strong>
          {(plan.notes as string[]).map((n, i) => (
            <p key={i} className="small">
              {n}
            </p>
          ))}
        </div>
      )}
      {plan.conflicts.length > 0 && (
        <div className="card">
          <h3>Problems in the project (not changed by us)</h3>
          {plan.conflicts.map((c: any) => (
            <p key={c.id}>
              {c.message}
              <br />
              <span className="muted small">Fix: {c.hint}</span>
            </p>
          ))}
        </div>
      )}
      <InstalledTools onChanged={reload} />
      {installs.length === 0 ? (
        <Nav onBack={onBack} onNext={() => onNext(false, true)} nextLabel="Next: run it" />
      ) : (
        <Nav onBack={onBack} onNext={() => onNext(prepared.licences.some((l: any) => !l.accepted), false)} nextDisabled={!plan.disk_ok || blocking} nextLabel={installs.length === 1 ? "Install it" : `Install these ${installs.length}`} />
      )}
    </section>
  );
}

/** What the look at this PC found, in one line; the rest is on the Settings page. */
function PcLine({ onPc }: { onPc: () => void }) {
  const [h, setH] = useState<any>(null);
  useEffect(() => {
    call<any>("env.scan").then((r) => setH(r.host)).catch(() => undefined);
  }, []);
  if (!h) return null;
  return (
    <p className="pc-line">
      <CircleCheck aria-hidden /> Your PC: {size(h.ram_total_bytes)} of memory, {size(h.disk_free_bytes)} free{h.virtualization?.acceleration_available ? ", ready for the emulator" : ""}.{" "}
      <button className="link" onClick={onPc}>See all of it</button>
    </p>
  );
}

/** CRT-E: `framework` plans a project that does not exist yet (the Create Project wizard). */
export function LicenceStep({ path, framework, onBack, onNext }: { path: string; framework?: string; onBack: () => void; onNext: () => void }) {
  const { data, error, loading, reload } = useAsync(() => call("install.prepare", framework ? { path, framework } : { path }), [path, framework]);
  const [checked, setChecked] = useState<Record<string, boolean>>({});
  const [done, setDone] = useState<Record<string, boolean>>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  if (loading) return <Busy text="Loading licence texts…" />;
  if (error) return <Problem text={error} retry={reload} />;
  const licences = (data as any).prepared.licences.filter((l: any) => !l.accepted);
  // UX-AUDIT-01 A-02: one decision, one action. Ticking a licence is the acceptance;
  // "Accept and install" records every ticked licence, then installs.
  const all = licences.every((l: any) => done[l.id] || checked[l.id]);
  const acceptAndInstall = async () => {
    setSaving(true);
    setFailure(null);
    try {
      for (const l of licences.filter((l: any) => !done[l.id])) {
        await call("install.licence.accept", { id: l.id, sha256: l.sha256 });
        setDone((d) => ({ ...d, [l.id]: true }));
      }
      onNext();
    } catch (e) {
      setFailure(String(e));
    } finally {
      setSaving(false);
    }
  };
  return (
    <section>
      <h2>Licences</h2>
      <Why step="licences" />
      <p>Read each licence and tick it to accept. Nothing is installed until you do.</p>
      {failure && <Problem text={failure} />}
      {licences.map((l: any) => (
        <div key={l.id} className="card">
          <h3>{l.title}</h3>
          <pre className="licence" tabIndex={0} aria-label={`${l.title} full text`}>
            {l.text}
          </pre>
          {l.url && <p className="muted small">Also at {l.url}</p>}
          {done[l.id] ? (
            <p className="ok">Accepted.</p>
          ) : (
            <label className="check">
              <input type="checkbox" checked={!!checked[l.id]} disabled={saving} onChange={(e) => setChecked((c) => ({ ...c, [l.id]: e.target.checked }))} /> I have read and accept the {l.title}
            </label>
          )}
        </div>
      ))}
      <Nav onBack={onBack} onNext={acceptAndInstall} nextDisabled={!all || saving} nextLabel={saving ? "Accepting…" : "Accept and install"} />
    </section>
  );
}

export function InstallStep({ path, framework, jobId, onJob, onBack, onDone }: { path: string; framework?: string; jobId?: string; onJob: (id: string) => void; onBack: () => void; onDone: () => void }) {
  const [status, setStatus] = useState<any>(null);
  const [error, setError] = useState<string | null>(null);
  const started = useRef(false);

  useEffect(() => {
    let stop = false;
    const poll = async (id: string) => {
      while (!stop) {
        try {
          const st = await call("install.status", { job_id: id });
          setStatus(st);
          if (st.state !== "running") return;
        } catch (e) {
          // job unknown (Core restarted, e.g. after a reboot): start again; downloads resume
          if (!started.current) {
            started.current = true;
            return start();
          }
          setError(String(e));
          return;
        }
        await new Promise((r) => setTimeout(r, 700));
      }
    };
    const start = async () => {
      try {
        const r = await call("install.start", framework ? { path, framework } : { path });
        onJob(r.job_id);
        await poll(r.job_id);
      } catch (e) {
        setError(String(e));
      }
    };
    if (jobId) poll(jobId);
    else {
      started.current = true;
      start();
    }
    return () => {
      stop = true;
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  if (error) return <Problem text={error} retry={onBack} />;
  if (!status) return <Busy text="Starting the install…" />;
  const word: Record<string, string> = { pending: "waiting", downloading: "downloading", extracting: "extracting", committing: "finishing", installing: "installing", done: "installed", "already-installed": "already installed", failed: "failed", skipped: "skipped" };
  return (
    <section>
      <h2>Installing</h2>
      <Why step="install" />
      <InstallTotal status={status} />
      <ul className="progress">
        {status.items.map((i: any) => {
          const pct = i.bytes_total ? Math.min(100, Math.round((i.bytes_done / i.bytes_total) * 100)) : i.state === "done" || i.state === "already-installed" ? 100 : 0;
          return (
            <li key={i.component + (i.package ?? "")}>
              <div className="row">
                <span>{i.title}</span>
                <span className={i.state === "failed" ? "warn" : "muted"}>
                  {word[i.state] ?? i.state}
                  {i.state === "downloading" && i.bytes_total ? ` ${pct} %` : ""}
                </span>
              </div>
              <div className="bar" role="progressbar" aria-label={i.title} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
                <div style={{ width: `${pct}%` }} className={i.state === "installing" ? "pulse" : ""} />
              </div>
              {i.message && <div className="muted small">{i.message}</div>}
            </li>
          );
        })}
      </ul>
      {status.state === "running" && (
        <button className="secondary" onClick={() => call("install.cancel", { job_id: status.id })}>
          Cancel (downloads are kept)
        </button>
      )}
      {status.state === "failed" && <InstallFailed status={status} onBack={onBack} />}
      {status.state === "cancelled" && <p className="muted">Cancelled. You can continue later; downloads resume.</p>}
      {status.state === "done" && <Nav onNext={onDone} nextLabel="Next: check the tools" />}
    </section>
  );
}

/** AUD-P2-20: one line for the whole install: bytes, speed over the last seconds, time left. */
function InstallTotal({ status }: { status: any }) {
  const samples = useRef<{ t: number; b: number }[]>([]);
  const items: any[] = status.items;
  const sized = items.filter((i) => i.bytes_total);
  const total = sized.reduce((a, i) => a + i.bytes_total, 0);
  const done = sized.reduce((a, i) => a + Math.min(i.bytes_done, i.bytes_total), 0);
  const finished = items.filter((i) => ["done", "already-installed", "skipped"].includes(i.state)).length;
  const now = Date.now();
  const s = samples.current;
  if (!s.length || s[s.length - 1].b !== done) s.push({ t: now, b: done });
  while (s.length > 2 && now - s[0].t > 8000) s.shift();
  const span = s.length > 1 ? (s[s.length - 1].t - s[0].t) / 1000 : 0;
  const speed = span > 1 ? (s[s.length - 1].b - s[0].b) / span : 0;
  const left = speed > 0 && total > done ? (total - done) / speed : null;
  const pct = total ? Math.round((done / total) * 100) : Math.round((finished / Math.max(1, items.length)) * 100);
  const mins = (sec: number) => (sec < 90 ? `${Math.max(1, Math.round(sec))} s` : `${Math.round(sec / 60)} min`);
  return (
    <div className="install-total">
      <div className="row">
        <strong>
          {finished} of {items.length} done
          {total > 0 && ` · ${size(done)} of ${size(total)}`}
        </strong>
        <span className="muted">
          {status.state === "running" && speed > 0 && `${size(speed)}/s`}
          {status.state === "running" && left !== null && ` · about ${mins(left)} left`}
        </span>
      </div>
      <div className="bar big" role="progressbar" aria-label="Whole install" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

/** AUD-P2-20: a failed install says what failed and offers the log and a copy of the error. */
function InstallFailed({ status, onBack }: { status: any; onBack: () => void }) {
  const [note, setNote] = useState<string | null>(null);
  const failed = (status.items as any[]).filter((i) => i.state === "failed");
  const text = [
    `Install failed: ${status.message ?? "unknown error"}`,
    ...failed.map((i) => `- ${i.title}${i.version ? ` ${i.version}` : ""}: ${i.message ?? "failed"}`),
    status.log ? `Log: ${status.log}` : "",
  ]
    .filter(Boolean)
    .join("\n");
  return (
    <div className="problem" role="alert">
      <div>
        <strong>The install stopped.</strong> {status.message ?? ""}
        {failed.map((i) => (
          <div key={i.component + (i.package ?? "")} className="small">
            {i.title}: {i.message ?? "failed"}
          </div>
        ))}
        {note && <div className="small">{note}</div>}
      </div>
      <span>
        {status.log && (
          <button className="secondary" onClick={() => openInEditor(status.log).then((w) => setNote(`Opened in ${w}.`), (e) => setNote(String(e)))}>
            Open log
          </button>
        )}{" "}
        <button className="secondary" onClick={() => navigator.clipboard.writeText(text).then(() => setNote("Copied."), () => setNote("Could not copy."))}>
          Copy error
        </button>{" "}
        <button className="secondary" onClick={onBack}>Try again</button>
      </span>
    </div>
  );
}

/** AUD-P2-22: where the disk space goes, largest first, in plain words. */
const DISK_GROUPS: [RegExp, string, string][] = [
  [/^android\/system-images\//, "Emulator system images", "the Android the emulator runs, one per API level"],
  [/^android\/ndk\//, "Android NDK", "native C/C++ code; React Native and Flutter plugins need it"],
  [/^android\/emulator$/, "Android emulator", "the program that runs the phone"],
  [/^android\/cmake\//, "CMake", "builds native code"],
  [/^android\//, "Android SDK", "platforms, build tools, adb"],
  [/^jdk\//, "Java (JDK)", "runs Gradle"],
  [/^flutter@/, "Flutter SDK", "with its Dart SDK and engine files"],
  [/^node/, "Node.js", "runs Metro for React Native"],
];
/** MATE-123: a TUMR Mate that was built on this PC. */
interface CustomMate {
  id: string;
  name: string;
  projects: string[];
  bytes: number;
  unused_days?: number;
}
interface SavedState {
  avd: string;
  bytes: number;
  unused_days: number;
}
/** `tumr_fold_api36` → "Fold". */
const stateName = (avd: string) => {
  const n = avd.replace(/^tumr_/, "").replace(/_api\d+$/, "").replace(/[_-]/g, " ");
  return n.charAt(0).toUpperCase() + n.slice(1);
};
function DiskBreakdown({ components, disk, states: listed = [], unusedAfter = 14, mates = [] }: { components: any[]; disk: any; states?: SavedState[]; unusedAfter?: number; mates?: CustomMate[] }) {
  const [clean, setClean] = useState<{ busy?: boolean; done?: boolean; text?: string }>({});
  const old = (s: SavedState) => s.unused_days >= unusedAfter;
  const states = listed.filter((s) => !(clean.done && old(s)));
  const freeable = clean.done ? 0 : listed.filter(old).reduce((n, s) => n + s.bytes, 0) + (disk.download_cache_bytes ?? 0);
  const cleanUp = async () => {
    setClean({ busy: true });
    try {
      const r = await call<{ freed_bytes: number }>("components.clean");
      setClean({ done: true, text: `Freed ${size(r.freed_bytes)}.` });
    } catch (e) {
      setClean({ text: String(e) });
    }
  };
  const rows = new Map<string, { bytes: number; why: string }>();
  const add = (name: string, why: string, bytes: number) => {
    if (bytes <= 0) return;
    const r = rows.get(name) ?? { bytes: 0, why };
    r.bytes += bytes;
    rows.set(name, r);
  };
  for (const c of components) {
    if (c.source !== "managed" || c.kind === "android-cli-runtime") continue;
    const g = DISK_GROUPS.find(([re]) => re.test(c.id));
    add(g ? g[1] : c.kind, g ? g[2] : c.id, c.size_bytes);
  }
  add("Emulators", "your virtual phones with their apps, data and quick-start snapshots", disk.android_user_home_bytes);
  add("Download cache", "installers kept to resume or repair; safe to clean", disk.download_cache_bytes);
  const [gone, setGone] = useState<string[]>([]);
  const [asked, setAsked] = useState("");
  const own = mates.filter((m) => !gone.includes(m.id));
  add("Your own TUMR Mates", "built on this PC for your projects", own.reduce((n, m) => n + m.bytes, 0));
  const removeMate = async (m: CustomMate) => {
    setAsked("");
    try {
      const r = await call<{ freed_bytes: number }>("mate.remove_custom", { id: m.id });
      setGone([...gone, m.id]);
      setClean({ text: `Freed ${size(r.freed_bytes)}.` });
    } catch (e) {
      setClean({ text: String(e) });
    }
  };
  add("Temporary files and logs", "build and install leftovers", disk.temp_bytes + disk.logs_bytes + disk.staging_bytes);
  const list = [...rows.entries()].sort((a, b) => b[1].bytes - a[1].bytes);
  if (!list.length) return null;
  return (
    <details className="disk">
      <summary>Where the {size(disk.total_bytes)} go</summary>
      <table>
        <tbody>
          {list.map(([name, r]) => (
            <tr key={name}>
              <td className="num">{size(r.bytes)}</td>
              <td>
                <strong>{name}</strong> <span className="muted small">{r.why}</span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {own.length > 0 && (
        <table>
          <tbody>
            {own.map((m) => (
              <tr key={m.id}>
                <td className="num">{size(m.bytes)}</td>
                <td>
                  {m.name} <span className="muted small">{m.projects.length ? `for ${m.projects.join(", ")}` : "a build that did not finish"}{m.unused_days !== undefined && `, last used ${m.unused_days === 0 ? "today" : m.unused_days === 1 ? "yesterday" : `${m.unused_days} days ago`}`}</span>{" "}
                  {asked === m.id ? (
                    <>
                      <span className="small">Delete it from this PC? The app on your device stays.</span>{" "}
                      <button className="secondary" onClick={() => removeMate(m)}>Delete</button>{" "}
                      <button className="link" onClick={() => setAsked("")}>Keep</button>
                    </>
                  ) : (
                    <button className="link" onClick={() => setAsked(m.id)}>Remove</button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {/* SNAP-004 */}
      {states.length > 0 && (
        <>
          <p className="small">
            <strong>Quick-start states</strong> <span className="muted">part of Emulators; they let an emulator start in seconds</span>
          </p>
          <table>
            <tbody>
              {states.map((s) => (
                <tr key={s.avd}>
                  <td className="num">{size(s.bytes)}</td>
                  <td>
                    {stateName(s.avd)} <span className="muted small">last started {s.unused_days === 0 ? "today" : s.unused_days === 1 ? "yesterday" : `${s.unused_days} days ago`}</span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      <p>
        {freeable > 0 && (
          <button className="secondary" disabled={clean.busy} onClick={cleanUp} title={`Deletes the download cache, old logs, the build output of your own TUMR Mates and the quick-start states not used for ${unusedAfter} days. Apps and their data stay; the next start of such an emulator takes about a minute.`}>
            {clean.busy ? "Cleaning up…" : `Clean up ${size(freeable)}`}
          </button>
        )}{" "}
        <span className="muted small" aria-live="polite">{clean.text}</span>
      </p>
      <p className="muted small">
        Only what the runtime installed is counted; tools you had before stay where they are. <code>tumr components</code> lists every item;
        removing a project type's tools frees its share.
      </p>
    </details>
  );
}

/** The place of the disk view while its sizes are counted. */
function DiskSkeleton() {
  return (
    <div className="disk-wait" role="status">
      <span className="small muted">Counting the disk space…</span>
      {[62, 48, 55].map((w) => (
        <div key={w} className="skeleton-row" aria-hidden="true">
          <span className="skeleton" />
          <span className="skeleton" style={{ width: `${w}%` }} />
        </div>
      ))}
    </div>
  );
}

function ReadyStep({ onBack, onNext }: { onBack: () => void; onNext: () => void }) {
  // TB-97: the components answer at once; counting their files can take many seconds
  const { data, error, loading, reload } = useAsync(() => call("components.list", { sizes: false }), []);
  const sizes = useAsync(() => call("components.list"), []);
  if (loading) return <Busy text="Checking the installed tools…" />;
  if (error) return <Problem text={error} retry={reload} />;
  const r: any = data;
  const full: any = sizes.data;
  const broken = r.components.filter((c: any) => !c.ok);
  return (
    <section>
      <h2>{broken.length ? "Almost ready" : "Ready"}</h2>
      <Why step="ready" />
      <p>
        {r.components.length} components installed and checked{full ? ` (${size(full.disk.total_bytes)})` : ""}.
        {broken.length > 0 && <strong className="warn"> {broken.length} {broken.length === 1 ? "needs" : "need"} a repair: see Tools.</strong>}
      </p>
      {full && <DiskBreakdown components={full.components} disk={full.disk} states={full.saved_states} unusedAfter={full.unused_after_days} mates={full.custom_mates} />}
      {sizes.loading && <DiskSkeleton />}
      {sizes.error && <p className="small muted">The disk space could not be counted: {sizes.error}</p>}
      <Nav onBack={onBack} onNext={onNext} nextLabel="Next: run it" />
    </section>
  );
}

/** Step "Run": the first run of the project on the emulator, then the live preview (9.6). */
const RUN_STAGES: { id: string; label: string; states: string[] }[] = [
  { id: "device", label: "Start the emulator", states: ["preparing", "env_blocked", "booting"] },
  { id: "build", label: "Build the app", states: ["building"] },
  { id: "launch", label: "Install and start it", states: ["launching"] },
];

/**
 * AUD-P1-6: what a run is doing while the Run step waits (first builds take minutes): the
 * stage from the session, the time so far, the latest build lines, and Cancel.
 */
function RunProgress({ onCancel }: { onCancel: () => void }) {
  const [state, setState] = useState("");
  const [lines, setLines] = useState<string[]>([]);
  const [seconds, setSeconds] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  useEffect(() => {
    const t0 = Date.now();
    let stop = false;
    const tick = async () => {
      setSeconds(Math.round((Date.now() - t0) / 1000));
      try {
        const s = await call<{ session?: { state?: string } | null }>("session.status");
        if (!stop) setState(s.session?.state ?? "");
        const l = await call<{ lines: { source: string; text: string }[] }>("logs.tail", { limit: 40, level: "I" });
        if (!stop)
          setLines(
            l.lines
              .filter((x) => x.source !== "logcat" && x.text.trim())
              .slice(-4)
              .map((x) => x.text.slice(0, 160)),
          );
      } catch {
        /* the Core is busy starting: next tick */
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
  }, []);
  const current = RUN_STAGES.findIndex((st) => st.states.includes(state));
  const mm = Math.floor(seconds / 60);
  const ss = String(seconds % 60).padStart(2, "0");
  return (
    <div className="card run-progress">
      {/* only the stage is said, not each second and line */}
      <p className="sr-only" role="status">{RUN_STAGES[current]?.label ?? ""}</p>
      <ol className="run-stages">
        {RUN_STAGES.map((st, i) => (
          <li key={st.id} className={i < current ? "done" : i === current ? "current" : ""}>
            <span className="dot">{i < current ? "✓" : i + 1}</span>
            {st.label}
          </li>
        ))}
      </ol>
      <p className="small muted">
        {mm}:{ss} so far · the first build of a project can take several minutes
      </p>
      {lines.length > 0 && <pre className="run-lines">{lines.join("\n")}</pre>}
      <button
        className="secondary"
        disabled={cancelling}
        onClick={() => {
          setCancelling(true);
          onCancel();
        }}
      >
        {cancelling ? "Cancelling…" : "Cancel"}
      </button>
    </div>
  );
}

/** AUD-P3-23: the themed "trust this folder?" question (Project step, and Run for an untrusted folder). */
export function TrustPrompt({ onTrust, onCancel }: { onTrust: () => void; onCancel: () => void }) {
  return (
    <div className="confirm" role="alertdialog" aria-label="Trust this folder?">
      <p>
        <strong>Trust this folder?</strong> Building runs the project's own code: Gradle scripts, npm install scripts and Flutter
        plugins. Trust only projects you know.
      </p>
      <div className="row">
        <span />
        <span>
          <button className="secondary" onClick={onCancel}>Not now</button>{" "}
          <button onClick={onTrust} autoFocus>Trust this folder</button>
        </span>
      </div>
    </div>
  );
}

// OPT-9: "Where will you run your app?" — phone, emulator or both, with the trade-offs in a
// dialog; OK saves the choice (the plan then installs only what it needs)
const TARGETS: { id: "phone" | "emulator" | "both" | "mate"; title: string; line: string; pros: string[]; cons: string[]; group: string; facts: string[] }[] = [
  {
    // MATE-135: only when TUMR Mate is at hand
    id: "mate",
    title: "In TUMR Mate",
    line: "One app on your phone that opens all your projects.",
    group: "On my phone",
    facts: ["Cable or Wi-Fi", "Nothing to install for each project", "A few features need its own app"],
    pros: ["No install for each project: it opens in seconds", "Works over Wi-Fi, without a cable", "About 2.7 GB less to download (no emulator, no system image)"],
    cons: ["Needs a phone with Android 11 or later", "Some parts, such as push messages, work only in the app itself. TUMR names them before it opens a project, and can run it as its own app", "You can switch to the emulator or your phone's own apps at any time"],
  },
  {
    id: "phone",
    title: "As its own app",
    line: "Each project is installed on the phone, the way your users get it.",
    group: "On my phone",
    facts: ["Cable", "One app for each project", "Every feature works"],
    pros: ["About 2.7 GB less to download (no emulator, no system image)", "Your app runs on real hardware: camera, sensors, real speed", "Works on PCs without hardware virtualisation"],
    cons: ["Needs a phone with Android 10 or later, a data cable and USB debugging", "The phone stays plugged in and unlocked while you work", "No other screen sizes or foldables to try"],
  },
  {
    id: "emulator",
    title: "On the emulator",
    line: "A virtual phone in a window on this PC.",
    group: "On this PC",
    facts: ["No phone needed", "Every screen size, foldables too", "About 2.7 GB more to download"],
    pros: ["No phone needed", "Every screen size, foldables and tablets", "Your coding agent can test without touching your phone"],
    cons: ["About 2.7 GB more to download and about 5 GB more disk space", "Needs hardware virtualisation; uses more memory and CPU", "No real camera or sensors"],
  },
  {
    id: "both",
    title: "Emulator and phone",
    line: "As its own app on both. Choose at each run.",
    group: "On this PC",
    facts: ["Real hardware and every screen size", "Cable for the phone", "About 2.7 GB more to download"],
    pros: ["Try on your phone and on other screen sizes"],
    cons: ["The biggest download (as for the emulator)"],
  },
];

/** OPT-9: the three choices and the pros-and-cons dialog; OK saves the choice. */
function TargetChooser({ onSaved }: { onSaved: (runOn: string, before: string | null) => void }) {
  const [current, setCurrent] = useState<string | null>(null);
  const [asking, setAsking] = useState<(typeof TARGETS)[number] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // OPT-142: how much memory this PC has, when that speaks for a phone
  const [small, setSmall] = useState<number | null>(null);
  const mate = useMateAtHand();
  const best = mate ? "mate" : "phone";
  const targets = TARGETS.filter((t) => t.id !== "mate" || mate);
  useEffect(() => {
    call<any>("settings.run_on")
      .then((v) => {
        setCurrent(v?.chosen ? (v.mate ? "mate" : v.run_on) : null);
        setSmall(v?.phone_first ? v.memory_gb : null);
      })
      .catch(() => setCurrent(null));
  }, []);
  const confirm = (t: (typeof TARGETS)[number]) => {
    const before = current;
    call("settings.set_run_on", { run_on: t.id === "mate" ? "phone" : t.id, mate: t.id === "mate" })
      .then(() => {
        setAsking(null);
        setCurrent(t.id);
        onSaved(t.id, before);
      })
      .catch((e) => setError(String(e)));
  };
  return (
    <>
      {error && <Problem text={error} />}
      {small !== null && (
        <p className="small">
          This PC has {small} GB of memory, and the emulator takes about 7 GB of it. A phone leaves that free, so your PC stays quick.
        </p>
      )}
      <div className="targets-room">
      <div className={mate ? "targets" : "targets plain"} role="radiogroup" aria-label="Run on" onKeyDown={(e) => moveInside(e, "walk")}>
        {/* without TUMR Mate there is one way for the phone: three cards in a row, no groups */}
        {(mate ? ["On my phone", "On this PC"] : [""]).map((group) => (
          <div key={group} className="target-group">
            {group && <h3>{group}</h3>}
            {targets.filter((t) => !group || t.group === group).map((t) => (
              <button key={t.id} type="button" role="radio" aria-checked={current === t.id} aria-haspopup="dialog" tabIndex={stop(current === t.id, t === targets[0], !targets.some((x) => x.id === current))} className={current === t.id ? "choice picked" : "choice"} onClick={() => setAsking(t)}>
                <span className="choice-title">{!mate && t.id === "phone" ? "On my phone" : t.title}{small !== null && t.id === best ? <span className="tag install">Best for this PC</span> : t.id === "mate" && <span className="tag plain">New</span>}</span>
                <span className="choice-line">{t.line}</span>
                <span className="choice-facts">{t.facts.map((f) => <span key={f}>{f}</span>)}</span>
              </button>
            ))}
          </div>
        ))}
      </div>
      </div>
      {asking &&
        createPortal(
          <Modal title={asking.id === "mate" || asking.id === "phone" ? `${asking.title}, on my phone` : asking.title} onClose={() => setAsking(null)}>
              <p className="small">Good:</p>
              <ul className="small">{asking.pros.map((x) => <li key={x}>{x}</li>)}</ul>
              <p className="small">Keep in mind:</p>
              <ul className="small">
                {small !== null && (asking.id === "emulator" || asking.id === "both") && <li>Takes about 7 of this PC's {small} GB of memory: expect it to be slow, also in other programs</li>}
                {asking.cons.map((x) => <li key={x}>{x}</li>)}
              </ul>
              <div className="row">
                <button className="secondary" onClick={() => setAsking(null)}>Back</button>
                <button className="primary" data-first onClick={() => confirm(asking)}>OK</button>
              </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}

interface Seen { id: string; kind: string; status: string; model?: string | null; name?: string }

interface NowRuns { device: string; project: string; path: string; route?: string }

/** A phone over USB, step by step, with what TUMR sees of it now. Asked only while somebody looks. */
function PhoneReady({ mine }: { mine: MyDevice[] }) {
  const [phone, setPhone] = useState<Seen | null>(null);
  useEffect(() => {
    const ask = () => {
      if (document.hidden || !document.hasFocus()) return;
      call<{ registry?: Seen[] }>("device.list")
        .then((v) => {
          const all = (v.registry ?? []).filter((d) => d.kind !== "emulator" && !/offline|gone|disconnected/.test(d.status));
          setPhone(all.find((d) => /authori[sz]ed/.test(d.status) && !/un/.test(d.status)) ?? all[0] ?? null);
        })
        .catch(() => undefined);
    };
    ask();
    const t = window.setInterval(ask, 3000);
    window.addEventListener("focus", ask);
    return () => {
      window.clearInterval(t);
      window.removeEventListener("focus", ask);
    };
  }, []);
  const cable = !!phone && /^authori[sz]ed/.test(phone.status);
  // a phone that is paired needs none of these steps, whether it is here now or not
  const now = mine.filter(here).map((d) => d.name);
  const known = mine.filter((d) => d.pair).map((d) => d.name);
  const waits = !!phone && !cable;
  const ready = !waits && (cable || now.length > 0 || known.length > 0);
  // open until the phone is there; after that as the person leaves it
  const [open, setOpen] = useState<boolean | null>(null);
  return (
    <details className="fold" open={open ?? !ready} onToggle={(e) => { const now = e.currentTarget.open; if (now !== (open ?? !ready)) setOpen(now); }}>
      <summary>
        <b>Connect your phone</b>
        <span className={`seen${ready ? " ok" : ""}`} role="status">
          {ready ? <CircleCheck aria-hidden /> : <LoaderCircle className="spin" aria-hidden />}
          {ready ? (now.length > 0 ? `${listed(now)} ${now.length > 1 ? "are" : "is"} connected.` : cable ? `${phone!.name ?? phone!.model ?? "Your phone"} is connected.` : `${listed(known)} ${known.length > 1 ? "are" : "is"} paired. No cable needed.`) : phone ? `${phone.model ?? "Your phone"} is plugged in. Unlock it and allow USB debugging there.` : "Waiting for your phone"}
        </span>
      </summary>
      <ol className="howto">
        <li><b>Open the developer options.</b> On the phone: Settings, About phone, then tap Build number seven times.</li>
        <li><b>Turn on USB debugging.</b> Settings, System, Developer options. Some phones have it under Additional settings.</li>
        <li><b>Plug the phone in</b> with a data cable, unlock it, and tap Allow when it asks about this PC.</li>
      </ol>
      {!ready && <p className="muted small">You can also go on and plug it in later.</p>}
    </details>
  );
}

function TargetStep({ run, path, settled, onChanged, onBack, onNext }: { run: NowRuns | null; path: string; settled: boolean; onChanged: () => void; onBack: () => void; onNext: () => void }) {
  const [runOn, setRunOn] = useState<string | null>(null);
  const mate = useMateAtHand();
  const { devices, together, change } = useMyDevices();
  const [adding, setAdding] = useState(false);
  const [opening, setOpening] = useState(false);
  const [said, setSaid] = useState("");
  const setup = useRef<HTMLDetailsElement>(null);
  const has = devices.some((d) => d.pair);
  const open = async (d: MyDevice) => {
    setOpening(true);
    setSaid(`Opening ${baseName(path)} on ${d.name}…`);
    try {
      const v = await call<any>("project.run", { path, watch: true, route: "preview", accept_limits: true, device: d.id });
      setSaid(v.status === "running" ? `${baseName(path)} is open on ${d.name}.` : v.choice?.message ?? v.error ?? v.status);
    } catch (e) {
      setSaid(String(e));
    }
    setOpening(false);
  };
  const add = () => {
    setAdding(true);
    window.setTimeout(() => {
      setup.current?.scrollIntoView({ block: "start", behavior: "smooth" });
      setup.current?.querySelector("summary")?.focus({ preventScroll: true });
    }, 60);
  };
  useEffect(() => {
    call<any>("settings.run_on").then((v) => setRunOn(v?.chosen ? (v.mate ? "mate" : v.run_on) : null)).catch(() => undefined);
  }, []);
  return (
    <section>
      <h2>Where will you run your app?</h2>
      <Why step="target" />
      <TargetChooser onSaved={(r) => { setRunOn(r); onChanged(); }} />
      {!runOn && settled && <p className="pc-line"><CircleCheck aria-hidden /> Your apps run on the emulator so far. Keep it, or choose here.</p>}
      {runOn === "emulator" && <p className="pc-line"><CircleCheck aria-hidden /> Nothing to do here. TUMR sets the emulator up with the tools, in the next step.</p>}
      {runOn && runOn !== "emulator" && <PhoneReady mine={devices} />}
      {/* MATE-082: a phone is part of it: offer TUMR Mate, waiting for nothing */}
      {mate && runOn && runOn !== "emulator" && devices.length > 0 && (
        <>
          <Shelf devices={devices} together={together} change={change} run={run} onAdd={add} busy={opening} onOpen={path ? open : undefined} />
          {said && <p className="small" role="status">{said}</p>}
        </>
      )}
      {mate && runOn === "mate" && (
        <details className="fold" ref={setup} open={adding || !has} onToggle={(e) => setAdding(e.currentTarget.open)}>
          <summary><b>{has ? "Add a device" : "Set up TUMR Mate"}</b><span className="seen">Once per device</span></summary>
          <MateSteps shelf={has} project={has ? undefined : path || null} />
          <MateList />
        </details>
      )}
      {mate && (runOn === "phone" || runOn === "both") && (
        <details className="fold" ref={setup} open={adding} onToggle={(e) => setAdding(e.currentTarget.open)}>
          <summary><b>Add TUMR Mate</b><span className="seen">Opens projects without installing each one</span></summary>
          <MateSteps project={path || null} />
          <MateList />
        </details>
      )}
      {runOn !== "phone" && runOn !== "mate" && <EmulatorsNow />}
      <Nav onBack={onBack} onNext={onNext} nextDisabled={!runOn && !settled} nextLabel="Next: the tools" />
      {!runOn && !settled && <p className="small muted">Pick one to go on.</p>}
    </section>
  );
}

type LoadPart = { id: string; title: string; memory_mb: number; cpu_percent: number; programs: number };

/** OPT-139: Windows' Task Manager adds all of these up under TUMR's name. */
function LoadNow() {
  const [parts, setParts] = useState<LoadPart[]>([]);
  const [battery, setBattery] = useState<{ on: boolean; mode: string } | null>(null);
  useEffect(() => {
    const look = () => void call<any>("core.info").then((v) => {
      setParts(v?.load ?? []);
      setBattery(v?.battery_mode ? { on: !!v.on_battery, mode: v.battery_mode } : null);
    }).catch(() => undefined);
    look();
    const t = setInterval(look, 3000);
    return () => clearInterval(t);
  }, []);
  if (parts.length === 0) return null;
  const memory = (mb: number) => (mb < 1024 ? `${mb} MB` : `${(mb / 1024).toFixed(1)} GB`);
  return (
    <>
      <h3>What TUMR takes of this PC now</h3>
      <table className="load">
        <thead>
          <tr>
            <th scope="col">Part</th>
            <th scope="col">Memory</th>
            <th scope="col">Processor</th>
          </tr>
        </thead>
        <tbody>
          {parts.map((p) => (
            <tr key={p.id}>
              <th scope="row">{p.title}</th>
              <td>{memory(p.memory_mb)}</td>
              <td>{p.cpu_percent} %</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="small muted">
        Windows' Task Manager shows them as one line under TUMR. Gradle and Kotlin end by themselves ten minutes after the last build, sooner when memory is short.
      </p>
      {battery && (
        <label className="check">
          <input
            type="checkbox"
            checked={battery.mode === "auto"}
            onChange={(e) => {
              const mode = e.target.checked ? "auto" : "off";
              setBattery({ ...battery, mode });
              void call("settings.set_battery", { battery_mode: mode }).catch(() => undefined);
            }}
          />
          Save the battery when this PC is not plugged in: nothing starts that you did not ask for{battery.on ? (battery.mode === "auto" ? " (on now)" : " (on battery now)") : ""}
        </label>
      )}
    </>
  );
}

/** Settings for this PC, and what TUMR found on it. */
function SettingsView({ projects, onDevice }: { projects: Recent[]; onDevice: () => void }) {
  return (
    <>
      <section>
        <h2>Settings</h2>
        <p className="why">Where your apps run is set in <button className="link" onClick={onDevice}>Device</button>, and your coding agents under Agent.</p>
        <PathOption />
      </section>
      <TrustedFolders />
      <section><SigningKeys projects={projects} /></section>
      <MateRemove />
      <PcView />
    </>
  );
}

function RunStep({ run: now, path, missing, onTools, onBack, onNext }: { /** what runs now, wherever it was started */ run: NowRuns | null; path: string; missing: number | null; onTools: () => void; onBack: () => void; onNext: () => void }) {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<any>(null);
  const [error, setError] = useState<string | null>(null);
  // MATE-135: "TUMR Mate" was chosen: the project opens there
  const [mate, setMate] = useState(false);
  const [onPhone, setOnPhone] = useState(false);
  const [ask, setAsk] = useState<{ choice: Choice; device?: string } | null>(null);
  const [said, setSaid] = useState("");
  const { devices: mine } = useMyDevices();
  // this project runs already: started here, on Home, in the phone window, by an agent or by a tap
  const folder = (p: string) => p.replace(/\\/g, "/").replace(/\/$/, "").toLowerCase();
  const there = !!now?.path && !!path && folder(now.path) === folder(path);
  const was = useRef(false);
  useEffect(() => {
    // it was closed somewhere else
    if (was.current && !there) setResult((r: any) => (r?.status === "running" ? null : r));
    was.current = there;
  }, [there]);
  useEffect(() => {
    call<any>("settings.run_on").then((v) => { setMate(!!v?.chosen && !!v.mate); setOnPhone(v?.run_on === "phone"); }).catch(() => undefined);
  }, []);
  // OPT-9: with "phone" chosen, run on the first phone that allowed USB debugging
  const run = async () => {
    setAsk(null);
    setSaid("");
    setBusy(true);
    setError(null);
    setResult(null);
    let device: string | undefined;
    const choice = await call<any>("settings.run_on").catch(() => null);
    if (choice?.run_on === "phone") {
      const list = await call<any>("device.list").catch(() => null);
      // with TUMR Mate the first one in the owner's order, as everywhere
      const first = choice.mate ? (await call<{ first?: string | null }>("mate.wifi", {}).catch(() => null))?.first : null;
      const phone = first ? { id: first } : (list?.registry ?? []).find((d: any) => d.kind !== "emulator" && /authori[sz]ed/.test(d.status ?? ""));
      if (!phone) {
        setError(choice.mate ? "No phone is ready. Open TUMR Mate on your phone and connect it to this PC, or plug the phone in, then run again. (The Run on step shows both codes.)" : "No phone is ready. Plug in your Android phone with a data cable, unlock it and accept \"Allow USB debugging?\", then run again. (Your setup is for a phone only; choose Emulator or Both in the Run on step to use the emulator.)");
        setBusy(false);
        return;
      }
      device = phone.id;
    }
    call("project.run", { path, watch: true, ...(device ? { device } : {}), ...(choice?.mate ? { route: "preview" } : {}) })
      .then((v) => {
        if (v?.status === "needs_choice" && v.choice) return setAsk({ choice: v.choice, device });
        setResult(v);
        if (v?.status === "running") openPreview().catch(() => undefined);
      })
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  const ok = there || result?.status === "running";
  const inMate = there ? now!.route === "preview" : result?.route === "preview";
  const on = there ? now!.device : result?.serial;
  const open = openOn(mine, on);
  const names = listed(open.map((d) => d.name)) || (/^emulator/.test(on ?? "") ? "the emulator" : on);
  return (
    <section>
      <h2>Run your app</h2>
      <Why step="run" />
      {!missing && !ok && !busy && (
        <p className="pc-line">
          <CircleCheck aria-hidden />{" "}
          {mate ? "It opens in TUMR Mate on your phone." : onPhone ? "It runs on your phone: plugged in and unlocked." : "It runs on the emulator, which TUMR starts for you."}
        </p>
      )}
      {!!missing && !ok && !busy && (
        <div className="note" role="status">
          <strong>{missing === 1 ? "One tool is" : `${missing} tools are`} still missing.</strong>
          <p>TUMR installs {missing === 1 ? "it" : "them"} for you, then your app can run.</p>
          <button className="go" onClick={onTools}>Go to Tools <ArrowRight aria-hidden /></button>
        </div>
      )}
      {!ok && !busy && !ask && !missing && (
        <button className="go" onClick={run} disabled={!path}>
          {mate ? "Open in TUMR Mate" : "Run the app"}
        </button>
      )}
      {ask && (
        <>
          <MateProject
            path={path}
            device={ask.device}
            exists
            main
            busy={busy}
            given={ask.choice}
            onBusy={(p) => setBusy(p !== null)}
            onResult={setSaid}
            onRunning={() => {
              setAsk(null);
              setResult({ status: "running", package: path.split(/[\\/]/).filter(Boolean).pop(), serial: "your phone", watching: true });
              openPreview().catch(() => undefined);
            }}
          />
          {said && <p className="small" role="status">{said}</p>}
        </>
      )}
      {busy && <RunProgress onCancel={() => call("project.stop").catch(() => undefined)} />}
      {!ok && result?.status === "cancelled" && <p className="muted">Cancelled. Run it again whenever you like.</p>}
      {error && /not trusted yet/.test(error) ? (
        <TrustPrompt onTrust={() => call("project.trust", { path, trusted: true }).then(run, (e) => setError(String(e)))} onCancel={() => setError(null)} />
      ) : (
        error && <Problem text={error} retry={run} />
      )}
      {result && !ok && result.status !== "cancelled" && (
        <div className="problem" role="alert">
          <div>
            <strong>The app did not start.</strong> {result.error ?? result.status}
            {(result.problems ?? []).slice(0, 3).map((p: any, i: number) => (
              <div key={i} className="small">
                {p.category}: {p.message}
                {p.file ? ` (${p.file}${p.line ? `:${p.line}` : ""})` : ""}
              </div>
            ))}
            {(result.problems ?? []).length > 3 && <div className="small">…and {(result.problems ?? []).length - 3} more.</div>}
          </div>
          {/* AUD-P2-26: every problem, with its code and stack, in the preview's panel or on the clipboard */}
          <span className="run-fail-actions">
            <button className="secondary" onClick={() => openProblems().catch(() => undefined)}>Open the Problems panel</button>{" "}
            <CopyAll fetch />
          </span>
        </div>
      )}
      {ok && !busy && (
        <div className="card">
          <p className="big">
            <span className="ok">Running</span> {baseName(path)}{inMate ? " in TUMR Mate" : ""}{names ? ` on ${names}` : ""}
          </p>
          {inMate && mine.length > 1 && <WhereOpen devices={mine} on={on} project={baseName(path)} />}
          <p className="small muted">
            {/* AUD-P2-27: the whole wait, split into the device and the app */}
            {result?.adapter
              ? `Ready in ${result.seconds} s${result.device_seconds != null ? ` (${open.length > 0 ? "phone" : "emulator"} ${result.device_seconds} s, build and launch ${result.app_seconds} s)` : ""}. Saved changes show by themselves.`
              : "Saved changes show by themselves."}
          </p>
          <p className="run-do">
            <button className="secondary" onClick={() => openPreview().catch(() => undefined)}>Open the live preview</button>
            <button className="secondary" onClick={run}>{inMate ? "Open it again" : "Run it again"}</button>
          </p>
        </div>
      )}
      <p className="small muted">
        From a terminal the same is <code>tumr run</code> in the project folder.
      </p>
      {(ok || !missing) && !busy && <><BuildFile path={path} /><RunTests path={path} /></>}
      <Nav onBack={onBack} onNext={onNext} nextLabel={ok ? "Next: your agent" : "Skip to your agent"} quiet={!ok} />
    </section>
  );
}

export function Nav({ onBack, onNext, nextLabel = "Next", backLabel = "Back", nextDisabled, quiet }: { onBack?: () => void; onNext?: () => void; nextLabel?: string; backLabel?: string; nextDisabled?: boolean; quiet?: boolean }) {
  return (
    <div className="nav">
      {onBack ? (
        <button className="secondary" onClick={onBack}>
          {backLabel}
        </button>
      ) : (
        <span />
      )}
      {onNext && (
        <button className={quiet ? "secondary" : "go"} onClick={onNext} disabled={nextDisabled}>
          {nextLabel}
        </button>
      )}
    </div>
  );
}
