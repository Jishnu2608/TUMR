// AUD-P3-24: the home screen for returning users. The setup wizard was a one-time installer;
// this is what the app opens on once a project has run: what runs now, recent projects with
// one-click Run, the current problems, and what the coding agent was told and fixed.
import { useEffect, useState } from "react";
import { Bot, CircleAlert, FolderOpen, Play, Plus, Smartphone, Sparkles, Wrench } from "lucide-react";
import { agentCli, call, openPreview, openProblems } from "./api";
import { MateList, MateProject, useMateAtHand, type Choice } from "./MateProjects";
import { MateCard } from "./MateStart";

interface Recent {
  path: string;
  adapter: string;
  last_run_unix: number;
  runs: number;
  exists: boolean;
}
interface FeedItem {
  at_ms: number;
  kind: "told" | "fixed" | "connected" | "gave_up";
  message: string;
  seconds?: number;
}
export interface HomeSummary {
  recent: Recent[];
  session: { state: string; profile: string; app?: string | null; serial?: string | null; project?: string | null } | null;
  run: { project: string; adapter: string; package: string; serial: string; route?: string } | null;
  problems: { total: number; by_category: Record<string, number> };
  feed: FeedItem[];
  fixed_today: number;
}

const FRAMEWORK: Record<string, string> = { "gradle-android": "Kotlin / Java", flutter: "Flutter", "react-native": "React Native" };
const STATE: Record<string, string> = {
  running: "Running",
  reloading: "Reloading",
  building: "Building",
  launching: "Starting",
  booting: "Starting the emulator",
  build_failed: "Build failed",
  crashed: "Crashed",
  launch_failed: "Did not start",
  app_stopped: "App stopped",
  device_error: "Device problem",
  stopped: "Stopped",
  idle: "Idle",
};

function ago(unixSeconds: number): string {
  const s = Math.max(0, Date.now() / 1000 - unixSeconds);
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} d ago`;
}

function name(path: string): string {
  return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || path;
}

function time(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function useHome(): HomeSummary | null {
  const [h, setH] = useState<HomeSummary | null>(null);
  useEffect(() => {
    let stop = false;
    const tick = () =>
      call<HomeSummary>("home.summary")
        .then((v) => !stop && setH(v))
        .catch(() => undefined);
    tick();
    const t = window.setInterval(tick, 3000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, []);
  return h;
}

interface Plugged {
  id: string;
  model?: string | null;
}

/** TB-94: the USB phones that can run an app now, and which device the buttons of this screen use
 * (`undefined`: the emulator). Asked only while somebody works in this window: each question keeps
 * TUMR's adb running, and a phone it holds is not free for Android Studio (USB-D12 a). */
function useOpenOn(): { phones: Plugged[]; device?: string; choose: (id: string) => void } {
  const [phones, setPhones] = useState<Plugged[]>([]);
  const [chosen, setChosen] = useState<string>(() => localStorage.getItem("tumr.openOn") ?? "");
  useEffect(() => {
    if (!localStorage.getItem("tumr.openOn"))
      call<{ run_on?: string }>("settings.run_on")
        .then((v) => v.run_on === "phone" && setChosen("phone"))
        .catch(() => undefined);
    const ask = () => {
      if (document.hidden || !document.hasFocus()) return;
      call<{ registry?: (Plugged & { kind: string; status: string })[] }>("device.list")
        .then((v) => {
          const now = (v.registry ?? []).filter((d) => d.kind !== "emulator" && d.status === "authorised").map(({ id, model }) => ({ id, model }));
          setPhones((old) => (JSON.stringify(old) === JSON.stringify(now) ? old : now));
        })
        .catch(() => undefined);
    };
    ask();
    const t = window.setInterval(ask, 4000);
    window.addEventListener("focus", ask);
    return () => {
      window.clearInterval(t);
      window.removeEventListener("focus", ask);
    };
  }, []);
  const choose = (id: string) => {
    localStorage.setItem("tumr.openOn", id || "emulator");
    setChosen(id);
  };
  const device = phones.find((p) => p.id === chosen)?.id ?? (chosen === "phone" ? phones[0]?.id : undefined);
  return { phones, device, choose };
}

/** TB-72: apps that were open while TUMR was installed or updated and must be started again. */
function useRestartNeeded(): string[] {
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => {
    let stop = false;
    const look = () =>
      agentCli<{ name: string; restart_needed?: boolean }[]>({ action: "clients" })
        .then((rows) => !stop && setNames(rows.filter((r) => r.restart_needed).map((r) => r.name)))
        .catch(() => undefined);
    look();
    // the restart happens in another window: look again when this one comes back
    window.addEventListener("focus", look);
    return () => {
      stop = true;
      window.removeEventListener("focus", look);
    };
  }, []);
  return names;
}

export function Home({ summary, onSetup, onNewProject, onCreate, onAgents }: { summary: HomeSummary | null; onSetup: (path: string) => void; onNewProject: () => void; onCreate: () => void; onAgents: () => void }) {
  const [running, setRunning] = useState<string | null>(null);
  const [result, setResult] = useState<Record<string, string>>({});
  const restart = useRestartNeeded();
  const mate = useMateAtHand();
  const { phones, device, choose } = useOpenOn();
  // MATE-135: "TUMR Mate" was chosen: Run opens a project there
  const [mateFirst, setMateFirst] = useState(false);
  const [asked, setAsked] = useState<{ path: string; choice: Choice } | null>(null);
  useEffect(() => {
    call<{ chosen?: boolean; mate?: boolean }>("settings.run_on").then((v) => setMateFirst(!!v?.chosen && !!v.mate)).catch(() => undefined);
  }, []);
  if (!summary) return <p className="busy">Loading…</p>;
  const { session, run, problems, feed, recent } = summary;
  const live = !!run && !!session && !["stopped", "idle"].includes(session.state);

  const runProject = async (path: string) => {
    const inMate = mate && mateFirst;
    setAsked(null);
    if (inMate && !device && phones.length === 0) {
      return setResult((r) => ({ ...r, [path]: "No phone is connected. Open TUMR Mate on your phone, or plug the phone in." }));
    }
    setRunning(path);
    setResult((r) => ({ ...r, [path]: "" }));
    try {
      const v = await call<{ status: string; error?: string; seconds?: number; choice?: Choice }>("project.run", { path, watch: true, device, ...(inMate ? { route: "preview" } : {}) });
      if (v.status === "needs_choice" && v.choice) return setAsked({ path, choice: v.choice });
      if (v.status === "running") {
        openPreview().catch(() => undefined);
        setResult((r) => ({ ...r, [path]: `Running (${v.seconds ?? "?"} s)` }));
      } else setResult((r) => ({ ...r, [path]: `Did not start: ${v.error ?? v.status}` }));
    } catch (e) {
      setResult((r) => ({ ...r, [path]: String(e) }));
    } finally {
      setRunning(null);
    }
  };

  // OPT-8: one "Your next step" line, first match wins, with its one button
  const firstRecent = recent.find((r) => r.exists);
  const needsSetup = recent.find((r) => /still missing for this project/.test(result[r.path] ?? ""));
  const next: { text: string; label?: string; act?: () => void } =
    live && problems.total > 0
      ? { text: `Fix ${problems.total === 1 ? "the problem" : `the ${problems.total} problems`} in ${name(run!.project)}.`, label: "Open the problems", act: () => openProblems().catch(() => undefined) }
      : live
        ? { text: `${name(run!.project)} is running. Save a file and it reloads by itself.` }
        : needsSetup
          ? { text: `Install what ${name(needsSetup.path)} needs, then run it.`, label: "Set up this project", act: () => onSetup(needsSetup.path) }
          : firstRecent
            ? { text: `Run ${name(firstRecent.path)} again.`, label: "Run", act: () => runProject(firstRecent.path) }
            : { text: "Set up your first project: an app you have, or a new one.", label: "Set up an existing project", act: onNewProject };

  return (
    <section className="home">
      <div className="card home-next" role="status">
        <p>
          <strong>Your next step:</strong> {next.text}
        </p>
        {next.label && (
          <button className="primary" onClick={next.act} disabled={!!running}>
            {next.label}
          </button>
        )}
      </div>
      {restart.map((app) => (
        <div key={app} className="note" role="status">
          <strong>Start {app} again to use the new TUMR.</strong>
          <p>Right-click its icon in the Windows tray, choose Quit, then open it. Its chats reach your app again after that.</p>
        </div>
      ))}
      {mate && <MateCard project={run?.project ?? firstRecent?.path} />}
      <div className="card home-now">
        <div className="home-row">
          <Smartphone aria-hidden />
          <div className="home-grow">
            <p className="big">
              {live ? (
                <>
                  <span className={session!.state === "running" ? "ok" : "warn"}>{STATE[session!.state] ?? session!.state}</span> {name(run!.project)}
                </>
              ) : (
                "Nothing is running"
              )}
            </p>
            <p className="small muted">
              {live ? `${FRAMEWORK[run!.adapter] ?? run!.adapter} · ${run!.route === "preview" ? "open in TUMR Mate" : run!.package} on ${session!.serial ?? run!.serial} (${session!.profile} size)` : "Run a recent project below, or set up a new one."}
            </p>
          </div>
          {live && (
            <button className="primary" onClick={() => openPreview().catch(() => undefined)}>
              Open the live preview
            </button>
          )}
        </div>
        {live && problems.total > 0 && (
          <p className="home-problems">
            <CircleAlert aria-hidden /> {problems.total} problem{problems.total === 1 ? "" : "s"} now:{" "}
            {Object.entries(problems.by_category)
              .map(([c, n]) => `${n} ${c}`)
              .join(", ")}{" "}
            — open the live preview to see them.
          </p>
        )}
      </div>

      <h3>Recent projects</h3>
      {phones.length > 0 && (
        <p className="home-on">
          <label>
            Open on{" "}
            <select value={device ?? ""} disabled={!!running} onChange={(e) => choose(e.target.value)}>
              <option value="">the emulator</option>
              {phones.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.model ? `USB phone ${p.model}` : "USB phone"}
                </option>
              ))}
            </select>
          </label>
        </p>
      )}
      {recent.length === 0 && <p className="muted">No project has run yet.</p>}
      <ul className="home-list">
        {recent.map((r) => (
          <li key={r.path} className="card home-row">
            <FolderOpen aria-hidden />
            <div className="home-grow">
              <p className="big">{name(r.path)}</p>
              <p className="small muted" title={r.path}>
                {FRAMEWORK[r.adapter] ?? r.adapter} · last run {ago(r.last_run_unix)} · {r.runs} run{r.runs === 1 ? "" : "s"}
                {!r.exists && " · folder not found"}
              </p>
              {result[r.path] && <p className="small">{result[r.path]}</p>}
              {/* OPT-1: a run refused for missing tools opens the setup at the Plan step for this folder */}
              {/still missing for this project/.test(result[r.path] ?? "") && (
                <button className="primary" onClick={() => onSetup(r.path)}>
                  Set up this project
                </button>
              )}
              {mate && <MateProject path={r.path} device={device} exists={r.exists} busy={!!running} instead={mateFirst} given={asked?.path === r.path ? asked.choice : null} onBusy={setRunning} onResult={(t) => setResult((x) => ({ ...x, [r.path]: t }))} />}
            </div>
            <button className="secondary" onClick={() => onSetup(r.path)} title="Check what this project needs (Plan)">
              <Wrench aria-hidden /> Check
            </button>
            <button className="primary" disabled={!r.exists || !!running} onClick={() => runProject(r.path)}>
              <Play aria-hidden /> {running === r.path ? "Starting…" : mate && mateFirst ? "Run in Mate" : "Run"}
            </button>
          </li>
        ))}
      </ul>
      <p className="home-actions">
        <button onClick={onCreate}>
          <Sparkles aria-hidden /> Create a new project
        </button>
        <button className="secondary" onClick={onNewProject}>
          <Plus aria-hidden /> Set up an existing project
        </button>
      </p>

      {mate && <MateList />}

      <h3>Your agent's work</h3>
      {summary.fixed_today > 0 && (
        <p className="ok">
          Your agent fixed {summary.fixed_today} problem{summary.fixed_today === 1 ? "" : "s"} in the last 24 hours.
        </p>
      )}
      {feed.length === 0 ? (
        <p className="muted">
          Nothing yet. When a connected coding agent finishes a task and the app has a problem, it is told here and keeps fixing.{" "}
          <button className="link" onClick={onAgents}>
            Connect your agent
          </button>
        </p>
      ) : (
        <ul className="home-feed">
          {feed.map((f, i) => (
            <li key={i} className={f.kind}>
              <Bot aria-hidden />
              <span className="muted small">{time(f.at_ms)}</span>
              <span>
                {f.kind === "told"
                  ? "Told your agent: "
                  : f.kind === "fixed"
                    ? `Fixed${f.seconds !== undefined ? ` after ${f.seconds < 120 ? `${f.seconds} s` : `${Math.round(f.seconds / 60)} min`}` : ""}: `
                    : ""}
                {f.message}
                {f.kind === "connected" && (
                  <>
                    {" "}
                    <button className="link" onClick={onAgents}>
                      Manage
                    </button>
                  </>
                )}
                {f.kind === "gave_up" && " Look at it yourself, or send it again from the Problems list."}
              </span>
            </li>
          ))}
        </ul>
      )}
      <PathOption />
    </section>
  );
}

type PathState = { on: boolean; changed: boolean; dir: string; chosen: boolean };

/** W9 / DEC-042 (owner, 2026-11-19): `tumr` in any terminal, off unless the user ticks it. */
function PathOption() {
  const [s, setS] = useState<PathState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    agentCli<PathState>({ action: "path_status" }).then(setS).catch(() => setS(null));
  }, []);
  if (!s) return null;
  const toggle = async (on: boolean) => {
    setBusy(true);
    setError(null);
    try {
      setS(await agentCli<PathState>({ action: on ? "path_add" : "path_remove" }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <h3>Terminal</h3>
      <label className="path-option">
        <input type="checkbox" checked={s.on} disabled={busy} onChange={(e) => toggle(e.target.checked)} />
        <span>
          Use <code>tumr</code> in any terminal (adds <code>{s.dir}</code> to your user PATH; new terminals only)
        </span>
      </label>
      {error && <p className="problem small">{error}</p>}
    </>
  );
}
