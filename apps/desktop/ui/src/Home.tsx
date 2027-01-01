// The home screen (AUD-P3-24; new on 2026-12-30): a launcher. The chosen project fills the window with
// its name and a phone made of pixels, the others wait in the dock below, then the agent's work.
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { ChevronLeft, ChevronRight, CircleAlert, FolderOpen, Package, Pencil, Pin, PinOff, Play, Plus, Smartphone, Sparkles } from "lucide-react";
import { agentCli, call, openPreview, openProblems } from "./api";
import { TrustPrompt } from "./App";
import { NextHint, type Journey, type Phase } from "./Journey";
import { here, listed, openOn, useMyDevices, type MyDevice } from "./Devices";
import { folderName, projectName } from "./names";
import { firstLetter, ProjectGlyph } from "./ProjectGlyph";
import { DeleteProject, ProjectMenu, type At } from "./ProjectMenu";
import { MateProject, useMateAtHand, type Choice } from "./MateProjects";
import { PixelPhone, type Mode, type Tone } from "./PixelPhone";

export interface Recent {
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

const FRAMEWORK: Record<string, string> = { "gradle-android": "Kotlin / Java", flutter: "Flutter", "react-native": "React Native", web: "Web" };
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

export function ago(unixSeconds: number): string {
  const s = Math.max(0, Date.now() / 1000 - unixSeconds);
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} d ago`;
}

const name = projectName;

function time(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

const PINS = "tumr.pins";
export const MOST_PINS = 3;

/** Up to three projects that stay in front. Kept with what was last known of them, because the
 * Core remembers only the latest projects. */
function usePins(recent: Recent[]): { list: Recent[]; pinned: (path: string) => boolean; full: boolean; toggle: (r: Recent) => void; drop: (path: string) => void } {
  const [pins, setPins] = useState<Recent[]>(() => {
    try {
      const v = JSON.parse(localStorage.getItem(PINS) ?? "[]");
      return Array.isArray(v) ? v.filter((r) => typeof r?.path === "string").slice(0, MOST_PINS) : [];
    } catch {
      return [];
    }
  });
  const save = (next: Recent[]) => {
    setPins(next);
    try {
      localStorage.setItem(PINS, JSON.stringify(next));
    } catch {
      /* pinned for this time only */
    }
  };
  const now = pins.map((p) => recent.find((r) => r.path === p.path) ?? p);
  const pinned = (path: string) => pins.some((p) => p.path === path);
  return {
    list: [...now, ...recent.filter((r) => !pinned(r.path))],
    pinned,
    full: pins.length >= MOST_PINS,
    drop: (path) => save(now.filter((p) => p.path !== path)),
    toggle: (r) => (pinned(r.path) ? save(now.filter((p) => p.path !== r.path)) : pins.length < MOST_PINS && save([...now, r])),
  };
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

/** TB-94, MATE-166: the owner's devices that are here, in the owner's order, and the one the buttons
 * of this screen use (`undefined`: the emulator). "phone" is the first one that is here. */
function useOpenOn(mateFirst: boolean): { phones: MyDevice[]; all: MyDevice[]; together: boolean; device?: string; chosen: string; choose: (id: string) => void } {
  const { devices, together } = useMyDevices();
  const [chosen, setChosen] = useState<string>(() => localStorage.getItem("tumr.openOn") ?? "");
  useEffect(() => {
    if (!localStorage.getItem("tumr.openOn"))
      call<{ run_on?: string }>("settings.run_on")
        .then((v) => v.run_on === "phone" && setChosen("phone"))
        .catch(() => undefined);
  }, []);
  const choose = (id: string) => {
    localStorage.setItem("tumr.openOn", id || "emulator");
    setChosen(id);
  };
  const phones = devices.filter(here);
  // all together: no single one is chosen
  const own = together ? undefined : phones.find((p) => p.id === chosen);
  // a device that was chosen and is not here gives way to the next one, not to an emulator
  const first = chosen === "phone" || (together && !!chosen && chosen !== "emulator") || (mateFirst && !own && chosen !== "emulator" && chosen !== "");
  return { phones, all: devices, together, device: (own ?? (first ? phones[0] : undefined))?.id ?? undefined, chosen: own ? own.id! : first ? "phone" : "", choose };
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

/** What a start does now: the session's stage, the time so far and the latest lines of the tools. */
const STAGES: { id: string; label: string; states: string[]; from: number; to: number }[] = [
  { id: "device", label: "Waking the phone", states: ["preparing", "env_blocked", "booting"], from: 0.03, to: 0.34 },
  { id: "build", label: "Building your app", states: ["building"], from: 0.34, to: 0.84 },
  { id: "launch", label: "Opening it", states: ["launching"], from: 0.84, to: 1 },
];

function useStart(active: boolean): { label: string; progress: number; clock: string; lines: string[] } {
  const [state, setState] = useState("");
  const [lines, setLines] = useState<string[]>([]);
  const [seconds, setSeconds] = useState(0);
  const since = useRef({ stage: -1, at: 0 });
  useEffect(() => {
    if (!active) return;
    const t0 = Date.now();
    since.current = { stage: -1, at: t0 };
    setState("");
    setLines([]);
    let stop = false;
    const tick = async () => {
      setSeconds(Math.round((Date.now() - t0) / 1000));
      try {
        const v = await call<{ session?: { state?: string } | null }>("session.status");
        if (!stop) setState(v.session?.state ?? "");
        const l = await call<{ lines: { source: string; text: string }[] }>("logs.tail", { limit: 40, level: "I" });
        if (!stop) setLines(l.lines.filter((x) => x.source !== "logcat" && x.text.trim()).slice(-3).map((x) => x.text.slice(0, 160)));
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
  }, [active]);
  // a stage never goes back: a second look at the device is still the build
  const found = STAGES.findIndex((x) => x.states.includes(state));
  if (active && found > since.current.stage) since.current = { stage: found, at: Date.now() };
  const stage = STAGES[Math.max(0, since.current.stage)];
  const inStage = (Date.now() - since.current.at) / 1000;
  const progress = stage.from + (stage.to - stage.from) * (1 - Math.exp(-inStage / 24)) * 0.94;
  return { label: stage.label, progress, clock: `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`, lines };
}

const TONE: Record<string, Tone> = { flutter: "signal", "react-native": "coral", "gradle-android": "sage", web: "bone" };
const tone = (adapter?: string): Tone => TONE[adapter ?? ""] ?? "signal";
/** The folder's name as a title: `Maison-Vale-React_Native` breaks between its words. */
const title = (path: string) => name(path).replace(/[-_]+/g, " ");
/** How wide a title sets: its longest word decides, a long whole one takes two lines. */
const setting = (t: string) => Math.max(...t.split(" ").map((w) => w.length), Math.ceil(t.length / 2.4), 4);

export function Home({ summary, journey, picked, onPick, onPhase, onAdd }: { summary: HomeSummary | null; journey: Journey; picked: string; onPick: (path: string) => void; onPhase: (p: Phase, path?: string) => void; onAdd: (way: "choose" | "open" | "new") => void }) {
  const [running, setRunning] = useState<string | null>(null);
  const [result, setResult] = useState<Record<string, string>>({});
  const [naming, setNaming] = useState<string | null>(null);
  const restart = useRestartNeeded();
  const mate = useMateAtHand();
  // MATE-135: "TUMR Mate" was chosen: Run opens a project there
  const [mateFirst, setMateFirst] = useState(false);
  const { phones, all, together, device, chosen, choose } = useOpenOn(mateFirst);
  const [asked, setAsked] = useState<{ path: string; choice: Choice } | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [late, setLate] = useState(false);
  // a start by the agent or a terminal is shown as well
  const coming = !!summary?.run && ["booting", "building", "launching"].includes(summary.session?.state ?? "");
  const start = useStart(running !== null || coming);
  const dock = useRef<HTMLUListElement>(null);
  useEffect(() => {
    call<{ chosen?: boolean; mate?: boolean }>("settings.run_on").then((v) => setMateFirst(!!v?.chosen && !!v.mate)).catch(() => undefined);
    const t = window.setTimeout(() => setLate(true), 5000);
    return () => window.clearTimeout(t);
  }, []);

  // the picked project comes into the row's view. Only the row moves: `scrollIntoView` moved the
  // whole page too, and a low window then opened without its top
  useEffect(() => {
    const d = dock.current;
    const tile = d?.querySelector<HTMLElement>(".tile[aria-pressed=true]")?.parentElement;
    if (d && tile) d.scrollTo({ left: tile.offsetLeft - (d.clientWidth - tile.clientWidth) / 2 });
  }, [picked]);

  // the right-click menu; what was taken off stays away until it runs again
  const [menu, setMenu] = useState<At | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [gone, setGone] = useState<Record<string, number>>({});
  const [told, setTold] = useState("");
  const pins = usePins((summary?.recent ?? []).filter((r) => gone[r.path] !== r.last_run_unix));
  const recent = pins.list;
  // which way the row of projects goes on
  const [ends, setEnds] = useState({ left: false, right: false });
  const measure = () => {
    const d = dock.current;
    if (!d) return;
    const next = { left: d.scrollLeft > 8, right: d.scrollLeft + d.clientWidth < d.scrollWidth - 8 };
    setEnds((o) => (o.left === next.left && o.right === next.right ? o : next));
  };
  const slide = (by: number) => { dock.current?.scrollBy({ left: by * dock.current.clientWidth * 0.75, behavior: "smooth" }); };
  useEffect(() => {
    const d = dock.current;
    if (!d) return;
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(d);
    return () => ro.disconnect();
  }, [recent.length > 0, recent.map((r) => r.path).join("|")]);
  const run = summary?.run ?? null;
  const session = summary?.session ?? null;
  const live = !!run && !!session && !["stopped", "idle"].includes(session.state);
  if (!summary && !late) return <div className="hero" aria-busy="true"><div className="hero-text"><p className="hero-status">Starting…</p></div></div>;
  if (recent.length === 0)
    return (
      <section>
        <h2>Your projects live here</h2>
        <p className="why">Bring the first one. TUMR goes with you from the folder to the running app.</p>
        <StartChoice onPick={onAdd} />
      </section>
    );

  const now = recent.find((r) => r.path === (running ?? picked)) ?? recent.find((r) => live && r.path === run!.project) ?? recent.find((r) => r.exists) ?? recent[0];
  const isLive = live && run!.project === now.path;
  const problems = summary?.problems ?? { total: 0, by_category: {} };
  const starting = running === now.path || (isLive && coming);
  const said = result[now.path] ?? "";
  const missing = /still missing for this project/.test(said);
  const untrusted = /not trusted yet/.test(said);
  const mode: Mode = starting ? "starting" : isLive ? (problems.total > 0 ? "problem" : "running") : "idle";

  const forget = (path: string, text: string) => {
    const r = recent.find((x) => x.path === path);
    pins.drop(path);
    if (r) setGone((g) => ({ ...g, [path]: r.last_run_unix }));
    setDeleting(null);
    setTold(text);
  };
  const remove = async (path: string) => {
    try {
      await call("home.remove", { path });
      forget(path, `${name(path)} is off Home. Its folder is still on your PC; bring it back with "Add a project".`);
    } catch (e) {
      setDeleting(null);
      setTold(String(e));
    }
  };

  const runProject = async (path: string) => {
    const inMate = mate && mateFirst;
    setAsked(null);
    setCancelling(false);
    if (inMate && !device && phones.length === 0) {
      return setResult((r) => ({ ...r, [path]: "No phone is connected. Open TUMR Mate on your phone, or plug the phone in." }));
    }
    onPick(path);
    setRunning(path);
    setResult((r) => ({ ...r, [path]: "" }));
    try {
      const v = await call<{ status: string; error?: string; seconds?: number; choice?: Choice }>("project.run", { path, watch: true, device, ...(inMate ? { route: "preview" } : {}) });
      if (v.status === "needs_choice" && v.choice) return setAsked({ path, choice: v.choice });
      if (v.status === "running") {
        openPreview().catch(() => undefined);
        setResult((r) => ({ ...r, [path]: `Up in ${v.seconds ?? "?"} s. Save a file and it reloads by itself.` }));
      } else setResult((r) => ({ ...r, [path]: v.status === "cancelled" ? "Stopped. Run it again whenever you like." : `Did not start: ${v.error ?? v.status}` }));
    } catch (e) {
      setResult((r) => ({ ...r, [path]: String(e) }));
    } finally {
      setRunning(null);
    }
  };
  const walk = (e: KeyboardEvent, i: number) => {
    const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    const to = recent[i + by];
    if (!by || !to || running) return;
    e.preventDefault();
    onPick(to.path);
    dock.current?.querySelectorAll<HTMLButtonElement>("button.tile")[i + by]?.focus({ preventScroll: true });
  };

  // MATE-170: the owner's name for it; an empty one is the folder's again
  const rename = async () => {
    try {
      await call("home.rename", { path: now.path, name: (naming ?? "").trim() === folderName(now.path) ? "" : naming });
      await call("home.summary");
    } catch (e) {
      setResult((r) => ({ ...r, [now.path]: String(e) }));
    }
    setNaming(null);
  };
  const t = title(now.path);
  const status = starting
    ? start.label
    : isLive
      ? problems.total > 0
        ? `${problems.total} problem${problems.total === 1 ? "" : "s"} right now`
        : `${STATE[session!.state] ?? session!.state}${run!.route === "preview" ? " in TUMR Mate" : ""} on ${listed(openOn(all, session!.serial ?? run!.serial).map((x) => x.name)) || (session!.serial ?? run!.serial)}`
      : now.exists
        ? "Ready when you are"
        : "This folder is not there any more";

  return (
    <>
      <section className={`hero is-${mode}`} style={{ "--letters": setting(t) } as CSSProperties}>
        <div className="hero-text">
          <p className="hero-status" role="status">
            <span className="lamp" /> {status}
          </p>
          {naming === null ? (
            <h1 className="hero-name" key={now.path}>{t}</h1>
          ) : (
            <form className="hero-rename" onSubmit={(e) => { e.preventDefault(); rename(); }}>
              <input className="field" autoFocus value={naming} maxLength={60} placeholder={folderName(now.path)} aria-label="Name of this project" onChange={(e) => setNaming(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); setNaming(null); } }} />
              <button className="secondary" type="submit">Save</button>
              <button className="link" type="button" onClick={() => setNaming(null)}>Cancel</button>
            </form>
          )}
          <p className="hero-meta" title={now.path}>
            <span>{FRAMEWORK[now.adapter] ?? now.adapter}</span>
            {now.runs > 0 ? <><span>{now.runs} run{now.runs === 1 ? "" : "s"}</span><span>last {ago(now.last_run_unix)}</span></> : <span>not run yet</span>}
            {naming === null && now.runs > 0 && <button className="copy rename" onClick={() => setNaming(name(now.path))} title="A name for TUMR and TUMR Mate; the folder keeps its own"><Pencil aria-hidden /> Rename</button>}
          </p>
          {starting ? (
            <div className="hero-start">
              <p className="clock">{start.clock}</p>
              <pre className="tail" aria-hidden="true">{start.lines.join("\n") || " "}</pre>
              <button className="secondary" disabled={cancelling} onClick={() => { setCancelling(true); call("project.stop").catch(() => undefined); }}>
                {cancelling ? "Stopping…" : "Stop"}
              </button>
            </div>
          ) : (
            <>
              <div className="hero-do">
                {isLive && problems.total > 0 ? (
                  <button className="go" onClick={() => openProblems().catch(() => undefined)}><CircleAlert aria-hidden /> See the problem{problems.total === 1 ? "" : "s"}</button>
                ) : isLive ? (
                  <button className="go" onClick={() => openPreview().catch(() => undefined)}><Smartphone aria-hidden /> Show the phone</button>
                ) : missing || (journey.path === now.path && !!journey.missing) ? (
                  <button className="go" onClick={() => onPhase("tools", now.path)}><Package aria-hidden /> Get what is missing</button>
                ) : (
                  <button className="go" disabled={!now.exists || running !== null} onClick={() => runProject(now.path)}><Play aria-hidden /> {mate && mateFirst ? "Run in Mate" : "Run"}</button>
                )}
                {isLive && <button className="secondary" disabled={running !== null} onClick={() => runProject(now.path)}>Run again</button>}
                <button className="secondary" aria-pressed={pins.pinned(now.path)} disabled={!pins.pinned(now.path) && pins.full} onClick={() => pins.toggle(now)} title={pins.pinned(now.path) ? "Take it out of the front row" : pins.full ? "Unpin one first" : `Keep it in front (up to ${MOST_PINS})`}>
                  {pins.pinned(now.path) ? <><PinOff aria-hidden /> Unpin</> : <><Pin aria-hidden /> {pins.full ? `${MOST_PINS} pinned already` : "Pin"}</>}
                </button>
                {(phones.length > 0 || all.some((x) => x.pair)) && (
                  <label className="on">
                    on{" "}
                    <select value={chosen} disabled={running !== null} onChange={(e) => (e.target.value === "manage" ? onPhase("device") : choose(e.target.value))} aria-label="Where it runs">
                      <option value="">the emulator</option>
                      {(phones.length > 1 || chosen === "phone") && <option value="phone">{together && phones.length > 1 ? `All ${phones.length} together` : phones[0] ? `First: ${phones[0].name}` : "First one here"}</option>}
                      {!together && phones.map((p) => (
                        <option key={p.id} value={p.id!}>{p.name}</option>
                      ))}
                      {!together && all.filter((x) => !here(x)).map((x) => <option key={x.pair} disabled>{x.name}, not here</option>)}
                      <option value="manage">Manage devices…</option>
                    </select>
                  </label>
                )}
              </div>
              {untrusted ? (
                <TrustPrompt onTrust={() => call("project.trust", { path: now.path, trusted: true }).then(() => runProject(now.path), (e) => setResult((r) => ({ ...r, [now.path]: String(e) })))} onCancel={() => setResult((r) => ({ ...r, [now.path]: "" }))} />
              ) : (
                said && <p className="hero-said" role="status">{said}</p>
              )}
              {now.exists && journey.path === now.path && <NextHint journey={journey} live={isLive ? (problems.total > 0 ? "problem" : "running") : "no"} onPhase={(p) => onPhase(p, now.path)} />}
              {mate && now.exists && <MateProject key={now.path} path={now.path} device={device} exists={now.exists} busy={running !== null} instead={mateFirst} given={asked?.path === now.path ? asked.choice : null} onBusy={(p) => { setRunning(p); if (p) onPick(p); }} onResult={(x) => setResult((r) => ({ ...r, [now.path]: x }))} />}
            </>
          )}
        </div>
        <div className="hero-phone">
          <PixelPhone label={firstLetter(name(now.path))} tone={tone(now.adapter)} mode={mode} progress={start.progress} />
        </div>
      </section>

      <div className="dock-row">
      {ends.left && <button className="dock-go" onClick={() => slide(-1)} aria-label="Projects before these"><ChevronLeft aria-hidden /></button>}
      <ul className={`dock${ends.left ? " cut-left" : ""}${ends.right ? " cut-right" : ""}`} ref={dock} onScroll={measure} onFocus={(e) => { if (e.target.matches(":focus-visible")) e.target.closest("li")?.scrollIntoView({ block: "nearest", inline: "center" }); }} aria-label="Your projects" onWheel={(e) => { if (!e.deltaX) dock.current?.scrollBy({ left: e.deltaY, behavior: "auto" }); }}>
        {recent.map((r, i) => (
          <li key={r.path} className={pins.pinned(r.path) ? `pinned${recent[i + 1] && !pins.pinned(recent[i + 1].path) ? " last-pin" : ""}` : undefined} onContextMenu={(e) => {
            e.preventDefault();
            // the menu key has no place of its own: the middle of the tile
            const b = e.currentTarget.getBoundingClientRect();
            const inside = e.clientX >= b.left && e.clientX <= b.right && e.clientY >= b.top && e.clientY <= b.bottom && e.button === 2;
            setTold("");
            // Escape comes back to it
            e.currentTarget.querySelector<HTMLElement>(".tile")?.focus({ preventScroll: true });
            setMenu({ path: r.path, x: inside ? e.clientX : b.left + b.width / 2, y: inside ? e.clientY : b.top + b.height / 2 });
          }}>
            <button className={`tile ${tone(r.adapter)}`} aria-pressed={r.path === now.path} disabled={running !== null && r.path !== now.path} onClick={() => onPick(r.path)} onDoubleClick={() => r.exists && !running && runProject(r.path)} onKeyDown={(e) => walk(e, i)} title={r.path}>
              <ProjectGlyph path={r.path} />
              <span className="tile-name">{name(r.path)}</span>
              <span className="tile-kind">{live && r.path === run!.project ? "running" : r.exists ? (FRAMEWORK[r.adapter] ?? r.adapter) : "not found"}</span>
            </button>
            {/* the same at the tile itself, for those who look there */}
            <button className="pin" aria-pressed={pins.pinned(r.path)} disabled={!pins.pinned(r.path) && pins.full} onClick={() => pins.toggle(r)} aria-label={`${pins.pinned(r.path) ? "Unpin" : "Pin"} ${name(r.path)}`} title={pins.pinned(r.path) ? "Unpin" : pins.full ? `${MOST_PINS} projects are pinned. Unpin one first.` : "Pin: keep it in front"}><Pin aria-hidden /></button>
          </li>
        ))}
      </ul>
      {ends.right && <button className="dock-go" onClick={() => slide(1)} aria-label="More projects"><ChevronRight aria-hidden /></button>}
      {/* outside the row that slides, so it is always in sight */}
      <button className="tile plain dock-new" onClick={() => onAdd("choose")}><span className="glyph" aria-hidden="true"><Plus /></span><span className="tile-name">Add a project</span><span className="tile-kind">yours or a new one</span></button>
      </div>

      <p className="dock-said" role="status">{told}</p>
      {menu && (() => {
        const r = recent.find((x) => x.path === menu.path);
        if (!r) return null;
        return <ProjectMenu at={menu} exists={r.exists} live={live && run!.project === r.path} busy={running !== null || coming} named={r.runs > 0} pinned={pins.pinned(r.path)} full={pins.full} onClose={() => setMenu(null)} onRun={() => runProject(r.path)} onRename={() => { onPick(r.path); setNaming(name(r.path)); }} onPin={() => pins.toggle(r)} onRemove={() => remove(r.path)} onDelete={() => setDeleting(r.path)} onSaid={setTold} />;
      })()}
      {deleting && <DeleteProject path={deleting} onClose={() => setDeleting(null)} onRemove={() => remove(deleting)} onGone={() => forget(deleting, `${name(deleting)} is in the Recycle Bin.`)} />}

      {restart.map((app) => (
        <div key={app} className="note" role="status">
          <strong>Start {app} again to use the new TUMR.</strong>
          <p>Right-click its icon in the Windows tray, choose Quit, then open it. Its chats reach your app again after that.</p>
        </div>
      ))}

      <AgentWork summary={summary!} onAgents={() => onPhase("agent", now.path)} />
    </>
  );
}

function AgentWork({ summary, onAgents }: { summary: HomeSummary; onAgents: () => void }) {
  const { feed, fixed_today: fixed } = summary;
  return (
    <section className="work">
      <div className="work-sum">
        {fixed > 0 ? (
          <>
            <p className="number">{fixed}</p>
            <p>problem{fixed === 1 ? "" : "s"} fixed by your agent in the last 24 hours</p>
          </>
        ) : (
          <>
            <h2>Your agent's work</h2>
            {feed.length === 0 && (
              <>
                <p className="muted">When your coding agent finishes a task and the app has a problem, TUMR hands it back. What it fixed shows up here.</p>
                <button className="secondary" onClick={onAgents}>Connect your agent</button>
              </>
            )}
          </>
        )}
      </div>
      {feed.length > 0 && (
        <ol className="home-feed">
          {feed.map((f, i) => (
            <li key={i} className={f.kind}>
              <time>{time(f.at_ms)}</time>
              <span className="what">{f.kind === "told" ? "told" : f.kind === "fixed" ? `fixed${f.seconds !== undefined ? ` in ${f.seconds < 120 ? `${f.seconds} s` : `${Math.round(f.seconds / 60)} min`}` : ""}` : f.kind === "connected" ? "connected" : "gave up"}</span>
              <span>
                {f.message}
                {f.kind === "connected" && <> <button className="link" onClick={onAgents}>Manage</button></>}
                {f.kind === "gave_up" && " Look at it yourself, or send it again from the Problems list."}
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

/** The two ways to begin. */
export function StartChoice({ onPick }: { onPick: (way: "open" | "new") => void }) {
  return (
    <div className="start">
      <button onClick={() => onPick("open")}>
        <FolderOpen aria-hidden />
        <b>I have a project</b>
        <span>Pick its folder. TUMR finds out what it is and what it needs.</span>
      </button>
      <button onClick={() => onPick("new")}>
        <Sparkles aria-hidden />
        <b>Start a new one</b>
        <span>Choose Flutter, Expo, React Native, Kotlin or Java. TUMR makes it with you.</span>
      </button>
    </div>
  );
}

type PathState = { on: boolean; changed: boolean; dir: string; chosen: boolean };

/** W9 / DEC-042 (owner, 2026-11-19): `tumr` in any terminal, off unless the user ticks it. */
export function PathOption() {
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
