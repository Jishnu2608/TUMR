// DIA-004: Problems and Logs panels of the preview window. Problems come classified and
// deduplicated from the Core (`diagnostics.list`), logs from `logs.tail`; both already sanitised.
import { useEffect, useRef, useState } from "react";
import { Check, ClipboardCopy, Copy } from "lucide-react";
import { call, inTauri, openDocs, openInEditor, troubleshootingAnchor } from "./api";

export interface Problem {
  fingerprint: string;
  category: string;
  origin: string;
  severity: string;
  source: string;
  message: string;
  /** RN-001: what to do, for problems whose cause and fix are known */
  fix?: string;
  file?: string;
  line?: number;
  column?: number;
  count: number;
  seq: number;
  first_seen_ms: number;
  stack_frames: number;
  /** AUD-P2-25: from before a reload or rebuild that is still running ("checking the fix"). */
  checking?: boolean;
  /** TB-48: seen before the last reload, in a file that has not changed since. */
  may_remain?: boolean;
  stack?: string[];
  /** The source lines around `file:line` (`diagnostics.get` only). */
  code?: { first: number; line: number; lines: string[] };
}

interface LogLine {
  seq: number;
  source: string;
  level: string;
  tag?: string;
  pid?: number;
  text: string;
}

const ORDER = ["crash", "build", "runtime", "environment", "device", "network"];
const KEEP_LOGS = 1500;

/** Identity of a list: which problems, how often, and when last seen. */
export function listKey(entries: Problem[]): string {
  return entries.map((e) => `${e.fingerprint}:${e.count}:${e.seq}:${e.checking ? 1 : 0}${e.may_remain ? 1 : 0}`).join("|");
}

/**
 * Problems of the current run, the same list `tumr problems` shows (AUD-P1-3). Each poll reads the
 * whole list instead of only what is new: problems that were fixed (dropped when a reload starts)
 * leave the panel, and a run of another project, which starts with an empty list, replaces the
 * old one. The list is small (at most 500, deduplicated) and comes from this PC.
 */
export function useProblems(): Problem[] {
  const [items, setItems] = useState<Problem[]>([]);
  useEffect(() => {
    let shown = "";
    let stop = false;
    const tick = async () => {
      try {
        const r = await call<{ entries: Problem[] }>("diagnostics.list", { limit: 500 });
        if (stop) return;
        const entries = r.entries ?? [];
        const key = listKey(entries);
        if (key !== shown) {
          shown = key;
          setItems(entries);
        }
      } catch {
        /* Core restarting: keep what is shown and try again */
      }
    };
    const loop = async () => {
      while (!stop) {
        await tick();
        await new Promise((r) => setTimeout(r, 1500));
      }
    };
    loop();
    return () => {
      stop = true;
    };
  }, []);
  return [...items].sort((a, b) => a.first_seen_ms - b.first_seen_ms);
}

function where(p: Problem) {
  if (!p.file) return "";
  return p.line ? `${p.file}:${p.line}` : p.file;
}

const ORIGIN_TEXT: Record<string, string> = { app: "in your code", environment: "toolchain, device or network", unknown: "origin unknown" };

/** React Native frames name the dev server's bundle URL with a long query: keep the bundle name. */
export function shortFrame(f: string): string {
  return f.replace(/https?:\/\/[^\s)]*?\/([\w.-]+\.bundle)[^\s)]*?(:\d+:\d+)(?=\))/g, "$1$2");
}

/** The code around the problem, numbered, with the problem's line marked `>`. */
export function codeText(code: Problem["code"]): string[] {
  if (!code?.lines.length) return [];
  const width = String(code.first + code.lines.length - 1).length;
  return code.lines.map((l, i) => {
    const n = code.first + i;
    return `${n === code.line ? ">" : " "} ${String(n).padStart(width)} | ${l}`;
  });
}

/**
 * AUD-P1-11: one problem as plain text for an agent, a forum or a colleague: what, where, how
 * often, the stack and the code around it. `p` is the full entry from `diagnostics.get`.
 */
export function problemText(p: Problem): string {
  const loc = where(p) && (p.column ? `${where(p)}:${p.column}` : where(p));
  const out = [
    `${p.category.toUpperCase()} · ${p.severity} · ${ORIGIN_TEXT[p.origin] ?? p.origin} · ${p.source}${p.count > 1 ? ` · seen ${p.count}×` : ""}`,
    p.message,
  ];
  if (loc) out.push(`at ${loc}`);
  const code = codeText(p.code);
  if (code.length) out.push("", "Code:", ...code);
  const stack = (p.stack ?? []).map(shortFrame);
  if (stack.length) {
    out.push("", "Stack:", ...stack.slice(0, 25).map((f) => `  ${f}`));
    if (stack.length > 25) out.push(`  … ${stack.length - 25} more frames`);
  }
  return out.join("\n");
}

interface RunContext {
  project?: string;
  adapter?: string;
  package?: string;
  serial?: string;
  avd?: string;
  profile?: string;
}

/** All problems, with what someone outside needs to know about the app and the device. */
export function reportText(problems: Problem[], run: RunContext, when = new Date()): string {
  const head = [`Toolchain Universal Mobile Runtime — ${problems.length} problem${problems.length === 1 ? "" : "s"} in the current run`];
  if (run.project) head.push(`Project: ${run.project}${run.adapter ? ` (${run.adapter})` : ""}`);
  if (run.package) {
    const device = [run.serial, run.avd && `emulator ${run.avd}`, run.profile && `${run.profile} size`].filter(Boolean).join(", ");
    head.push(`App: ${run.package}${device ? ` on ${device}` : ""}`);
  }
  head.push(`Copied: ${when.toISOString().replace("T", " ").slice(0, 16)} UTC`);
  const body = problems.map((p, i) => `${i + 1}. ${problemText(p).replace(/\n/g, "\n   ")}`);
  return [head.join("\n"), ...body].join("\n\n") + "\n";
}

/** The full entry (stack and code) of a listed problem; the listed one if that fails. */
async function full(p: Problem): Promise<Problem> {
  try {
    return { ...p, ...(await call<Problem>("diagnostics.get", { fingerprint: p.fingerprint })) };
  } catch {
    return p;
  }
}

/** Copies `text`; true when the clipboard took it. */
async function toClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Copy all problems with project, app and device (AUD-P1-11). */
export function CopyAll({ problems, fetch: fetchAll }: { problems?: Problem[]; fetch?: boolean }) {
  const [state, setState] = useState<"idle" | "busy" | "done" | "failed">("idle");
  const copy = async () => {
    setState("busy");
    // AUD-P2-26: the Run step has no list of its own; it reads the current run's problems here
    let list = problems ?? [];
    if (fetchAll) {
      try {
        list = (await call<{ entries: Problem[] }>("diagnostics.list", { limit: 50 })).entries ?? [];
      } catch {
        /* the problems the caller gave, if any */
      }
    }
    const run: RunContext = {};
    try {
      const l = await call<{ run?: RunContext }>("diagnostics.list", { limit: 1 });
      Object.assign(run, l.run ?? {});
    } catch {
      /* without the run: the problems alone */
    }
    try {
      const s = await call<{ session?: { avd?: string; profile?: string } | null }>("session.status");
      run.avd = s.session?.avd;
      run.profile = s.session?.profile;
    } catch {
      /* without the device name */
    }
    const all: Problem[] = [];
    for (const p of list.slice(0, 50)) all.push(await full(p));
    const ok = await toClipboard(reportText(all, run));
    setState(ok ? "done" : "failed");
    setTimeout(() => setState("idle"), 1600);
  };
  return (
    <button className="dg-copyall" onClick={copy} disabled={state === "busy"} title="Copy every problem with the project, app, device, code and stack — to paste into an agent chat, an issue or a forum">
      {state === "done" ? <Check aria-hidden /> : <ClipboardCopy aria-hidden />}
      {state === "done" ? "Copied" : state === "failed" ? "Copy failed" : state === "busy" ? "Copying…" : "Copy all"}
    </button>
  );
}

/** A request an agent can act on: what to fix, where, the code and the stack. */
export function agentRequest(p: Problem): string {
  return `Please fix this problem in my app (reported by Toolchain Universal Mobile Runtime):\n\n${problemText(p)}\n`;
}

type BannerKind = "crashed" | "build" | "runtime";

/**
 * AUD-P1-7: what the phone shows is not the current code: the app crashed (the phone shows the
 * home screen), the last build failed (it still shows the previous version), or the app reported
 * an error. One line above the phone with "Open problem" and "Send to agent".
 */
export function RunBanner({ problems, onOpen }: { problems: Problem[]; onOpen: (fingerprint: string) => void }) {
  const [state, setState] = useState<string>("");
  const [hidden, setHidden] = useState<string>("");
  const [sent, setSent] = useState<string>("");
  useEffect(() => {
    let stop = false;
    const tick = async () => {
      try {
        const s = await call<{ session?: { state?: string } | null }>("session.status");
        if (!stop) setState(s.session?.state ?? "");
      } catch {
        /* Core restarting */
      }
    };
    tick();
    const t = window.setInterval(tick, 2000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, []);
  const newest = (cat: string) => [...problems].filter((p) => p.category === cat).sort((a, b) => b.seq - a.seq)[0];
  let kind: BannerKind | null = null;
  let p: Problem | undefined;
  if (state === "crashed" && (p = newest("crash"))) kind = "crashed";
  else if (state === "build_failed" && (p = newest("build"))) kind = "build";
  else if ((state === "running" || state === "reloading") && (p = newest("runtime")) && p.severity === "error") kind = "runtime";
  // AUD-P2-25: while the saved fix builds, say so instead of hiding the banner
  else if ((state === "building" || state === "reloading" || state === "launching") && (p = [...problems].filter((x) => x.checking).sort((a, b) => b.seq - a.seq)[0])) kind = p.category === "build" ? "build" : "runtime";
  if (!kind || !p || hidden === p.fingerprint) return null;
  const title = p.checking
    ? "Checking your fix — building the saved code"
    : kind === "crashed" ? "App crashed" : kind === "build" ? "Build failed — showing the last working version" : "Error in the app";
  const send = async () => {
    const full = await call<Problem>("diagnostics.get", { fingerprint: p!.fingerprint }).catch(() => p!);
    let flagged = false;
    try {
      await call("diagnostics.flag", { fingerprint: p!.fingerprint });
      flagged = true;
    } catch {
      /* without the hook: the copy still works */
    }
    const copied = await toClipboard(agentRequest({ ...p!, ...full }));
    setSent(
      [flagged && "your agent gets it when it finishes its current task", copied && "copied — paste it into your agent's chat to start now"]
        .filter(Boolean)
        .join("; ") || "could not send",
    );
    window.setTimeout(() => setSent(""), 6000);
  };
  return (
    <div className={`pv-banner ${kind}`} role="alert">
      <div className="pv-banner-text">
        <strong>{title}</strong>
        <span title={p.message}>{p.message.split("\n")[0]}</span>
        {/* the file and the line have their own line: a narrow window never cuts them off */}
        {where(p) && <span className="pv-banner-where">{where(p)}</span>}
        {sent && <span className="pv-banner-sent">Sent: {sent}.</span>}
      </div>
      <div className="pv-banner-actions">
        <button onClick={() => onOpen(p!.fingerprint)}>Open problem</button>
        <button className="primary" onClick={send} title="Your agent gets this problem with its code and stack at the end of its current task; it is also copied to paste into the agent's chat">
          Send to agent
        </button>
        <button className="pv-banner-close" title="Hide until something else happens" aria-label="Hide" onClick={() => setHidden(p!.fingerprint)}>✕</button>
      </div>
    </div>
  );
}

function ProblemRow({ p, focus }: { p: Problem; focus?: boolean }) {
  const [open, setOpen] = useState(!!focus);
  const rowRef = useRef<HTMLDivElement>(null);
  // the full entry (stack and code), fetched when the row opens or is copied
  const [detail, setDetail] = useState<Problem | null>(null);
  const [copied, setCopied] = useState<"" | "done" | "failed">("");
  const load = async () => {
    const d = await full(p);
    setDetail(d);
    return d;
  };
  const toggle = () => {
    setOpen(!open);
    if (!open && !detail) load();
  };
  // "Open problem" in the banner: this row opens, with its code and stack, and comes into view
  useEffect(() => {
    if (!focus) return;
    setOpen(true);
    if (!detail) load();
    rowRef.current?.scrollIntoView({ block: "nearest" });
  }, [focus]); // eslint-disable-line react-hooks/exhaustive-deps
  const copy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    const ok = await toClipboard(problemText(detail ?? (await load())));
    setCopied(ok ? "done" : "failed");
    setTimeout(() => setCopied(""), 1400);
  };
  const code = codeText(detail?.code);
  const stack = (detail?.stack ?? []).map(shortFrame);
  return (
    <div ref={rowRef} className={`dg-row ${p.severity}${focus ? " focus" : ""}`} onClick={toggle}>
      <div className="dg-head">
        <span className={`dg-origin ${p.origin}`} title={ORIGIN_TEXT[p.origin] ?? p.origin}>
          {p.origin === "app" ? "code" : p.origin === "environment" ? "env" : "?"}
        </span>
        <span className="dg-msg">{p.message.split("\n")[0]}</span>
        {p.checking && <span className="dg-checking" title="You saved a change; this stays until the new build shows whether it is fixed">checking the fix…</span>}
        {p.may_remain && !p.checking && <span className="dg-remains" title="Seen before the last reload. Its file has not changed since, so it can happen again">may still happen</span>}
        {p.count > 1 && <span className="dg-count">×{p.count}</span>}
        <button className={`dg-copy${copied ? " " + copied : ""}`} title="Copy this problem with its place, code and stack — for your agent, an issue or a forum" onClick={copy}>
          {copied === "done" ? <Check aria-hidden /> : <Copy aria-hidden />}
          {copied === "done" ? "Copied" : copied === "failed" ? "Failed" : "Copy"}
        </button>
      </div>
      {(where(p) || open) && (
        <div className="dg-where">
          {where(p) && <FileLink p={p} />}
          {where(p) && " · "}
          {p.source}
        </div>
      )}
      {p.fix && <p className="dg-fix">{p.fix}</p>}
      {open && (
        <pre className="dg-stack">
          {p.message.includes("\n") && p.message + "\n"}
          {!detail ? "loading…" : [...(code.length ? [...code, ""] : []), ...stack].join("\n")}
        </pre>
      )}
    </div>
  );
}

/** AUD-P3-23: the problem's file:line opens in VS Code (or Notepad) at that line. */
function FileLink({ p }: { p: Problem }) {
  const [note, setNote] = useState("");
  if (!inTauri || !p.file) return <>{where(p)}</>;
  const open = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      const file = p.file!;
      let root: string | undefined;
      if (!/^([A-Za-z]:[\\/]|[\\/]{2})/.test(file)) {
        // relative to the project, or a bare name from a crash frame: the app finds it there
        const l = await call<{ run?: { project?: string } }>("diagnostics.list", { limit: 1 });
        root = l.run?.project;
        if (!root) throw new Error("the project folder is not known");
      }
      setNote(`opened in ${await openInEditor(file, p.line, root)}`);
    } catch (err) {
      setNote(String(err).replace(/^Error:\s*/, ""));
    }
    setTimeout(() => setNote(""), 2500);
  };
  return (
    <>
      <button className="link dg-file" title="Open this file at this line (VS Code, else Notepad)" onClick={open}>
        {where(p)}
      </button>
      {note && <span className="muted"> ({note})</span>}
    </>
  );
}

function ProblemsTab({ problems, focus }: { problems: Problem[]; focus?: string }) {
  if (!problems.length) return <div className="dg-empty">No problems in the current run.</div>;
  return (
    <div className="dg-list">
      {ORDER.map((cat) => {
        const group = problems.filter((p) => p.category === cat);
        if (!group.length) return null;
        return (
          <div key={cat}>
            <div className="dg-cat">
              {cat} · {group.length}
              {troubleshootingAnchor(cat) && (
                <button className="dg-help" title="Open the troubleshooting guide for this category" onClick={() => openDocs("troubleshooting", troubleshootingAnchor(cat)).catch(() => undefined)}>
                  How to fix ↗
                </button>
              )}
            </div>
            {group.map((p) => <ProblemRow key={p.fingerprint} p={p} focus={p.fingerprint === focus} />)}
          </div>
        );
      })}
    </div>
  );
}

function LogsTab() {
  const [lines, setLines] = useState<LogLine[]>([]);
  const [filter, setFilter] = useState("");
  const [source, setSource] = useState("");
  const [level, setLevel] = useState("");
  const [paused, setPaused] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const pausedRef = useRef(paused);
  pausedRef.current = paused;
  // USB-401: the whole device log (logcat) instead of the run's lines
  const device = source === "device";
  const [exportNote, setExportNote] = useState("");
  // USB-502-Q1: "this phone keeps only about N s of log"
  const [windowNote, setWindowNote] = useState("");
  useEffect(() => {
    let cursor = 0;
    let stop = false;
    setLines([]);
    const loop = async () => {
      while (!stop) {
        if (!pausedRef.current) {
          try {
            const r = device
              ? await call<{ lines: LogLine[]; cursor: number; note?: string | null }>("device.logs", { since: cursor, limit: KEEP_LOGS }).then((v) => {
                  setWindowNote(v.note ?? "");
                  return v;
                })
              : await call<{ lines: LogLine[]; cursor: number }>("logs.tail", { since: cursor, limit: KEEP_LOGS });
            if (stop) return;
            if (r.cursor < cursor) cursor = 0;
            else if (r.lines.length) {
              setLines((old) => [...old, ...r.lines].slice(-KEEP_LOGS));
              cursor = r.cursor;
            }
          } catch {
            /* Core restarting */
          }
        }
        await new Promise((r) => setTimeout(r, 1000));
      }
    };
    loop();
    return () => {
      stop = true;
    };
  }, [device]);
  // follow the end unless the user scrolled up
  useEffect(() => {
    const b = box.current;
    if (b && b.scrollHeight - b.scrollTop - b.clientHeight < 60) b.scrollTop = b.scrollHeight;
  }, [lines]);
  const rank = (l: string) => "VDIWEF".indexOf(l.toUpperCase());
  const f = filter.toLowerCase();
  const shown = lines.filter(
    (l) =>
      (!source || device || l.source === source) &&
      (!level || rank(l.level) >= rank(level)) &&
      (!f || l.text.toLowerCase().includes(f) || (l.tag ?? "").toLowerCase().includes(f)),
  );
  return (
    <div className="dg-logs">
      <div className="dg-filters">
        <input placeholder="filter" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <select value={source} onChange={(e) => setSource(e.target.value)} title="Source">
          <option value="">all</option>
          <option value="logcat">app</option>
          <option value="tool">tool</option>
          <option value="tumr">tumr</option>
          <option value="device">whole device</option>
        </select>
        <select value={level} onChange={(e) => setLevel(e.target.value)} title="Lowest level">
          <option value="">any</option>
          <option value="I">I+</option>
          <option value="W">W+</option>
          <option value="E">E+</option>
        </select>
        <button onClick={() => setPaused(!paused)} title={paused ? "Resume" : "Pause"}>{paused ? "▶" : "❚❚"}</button>
        <button
          onClick={() => {
            setLines([]);
            // USB-D6: Clear empties the view only; the phone's log and retained files stay
            if (device) call("device.logs_clear", {}).catch(() => undefined);
          }}
          title="Clear the view (the phone's own log and the kept files are not touched)"
        >✕</button>
        {device && (
          <button
            title="Save a sanitised copy of the kept device logs (this run and the previous one)"
            onClick={() =>
              call<{ path: string; warning: string }>("device.logs_export", {})
                .then((r) => setExportNote(`${r.warning} Saved: ${r.path}`))
                .catch((e) => setExportNote(`Export failed: ${e}`))
            }
          >Export</button>
        )}
        {device && (
          <button
            title="Delete the kept device logs of this device (asks first; cannot be undone)"
            onClick={() => {
              if (!window.confirm("Delete the kept device logs of this device? This cannot be undone. The phone's own log is not touched.")) return;
              call<{ deleted: number }>("device.logs_delete", { confirm: true })
                .then((r) => setExportNote(`Deleted ${r.deleted} kept log file(s).`))
                .catch((e) => setExportNote(`Delete failed: ${e}`));
            }}
          >Delete kept logs</button>
        )}
      </div>
      {exportNote && <div className="dg-empty">{exportNote}</div>}
      {device && windowNote && <div className="dg-empty">{windowNote}</div>}
      <div className="dg-lines" ref={box}>
        {shown.map((l) => (
          <div key={l.seq} className={`dg-line lv-${l.level}`}>
            <span className="dg-lv">{l.level}</span>
            {l.tag && <span className="dg-tag">{l.tag}</span>}
            {l.text}
          </div>
        ))}
        {!shown.length && <div className="dg-empty">No log lines yet.</div>}
      </div>
    </div>
  );
}

interface Perf {
  package: string;
  pid?: number;
  pss_kb?: number;
  rss_kb?: number;
  java_heap_kb?: number;
  native_heap_kb?: number;
  cpu_percent?: number;
  processes?: { name: string; pid: number; pss_kb?: number }[];
}

/** USB-404: a basic snapshot of the running app (every 3 s), with its limits stated. */
function PerfTab() {
  const [v, setV] = useState<{ perf: Perf; startup_ms?: number | null; limits: string } | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    let stop = false;
    const tick = () =>
      call<{ perf: Perf; startup_ms?: number | null; limits: string }>("app.perf", { package: "" })
        .then((r) => {
          if (!stop) {
            setV(r);
            setErr("");
          }
        })
        .catch((e) => !stop && setErr(String(e)));
    tick();
    const id = window.setInterval(tick, 3000);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
  }, []);
  const mb = (kb?: number) => (kb == null ? "—" : `${(kb / 1024).toFixed(1)} MB`);
  if (!v) return <div className="dg-empty">{err || "Reading the app's numbers…"}</div>;
  const p = v.perf;
  return (
    <div className="dg-logs">
      <div className="dg-lines">
        <div className="dg-line"><strong>{p.package}</strong>{p.pid ? ` · process ${p.pid}` : " · not running"}</div>
        <div className="dg-line">Memory: {mb(p.pss_kb)} PSS · {mb(p.rss_kb)} RSS · Java heap {mb(p.java_heap_kb)} · native heap {mb(p.native_heap_kb)}</div>
        <div className="dg-line">CPU: {p.cpu_percent == null ? "—" : `${p.cpu_percent.toFixed(1)} % of one core`}</div>
        {p.processes && p.processes.length > 1 && <div className="dg-line">Processes: {p.processes.map((x) => `${x.name.includes(":") ? x.name.slice(x.name.indexOf(":")) : "main"} ${mb(x.pss_kb)}`).join(" · ")}</div>}
        <div className="dg-line">Last start-up: {v.startup_ms == null ? "— (start the app while TUMR reads the device log)" : `${v.startup_ms} ms`}</div>
        <div className="dg-empty">{v.limits}</div>
      </div>
    </div>
  );
}

interface HwRow {
  capability: string;
  name: string;
  phone: string;
  permission?: string;
  permission_state: string;
  app_use: string;
}
interface PermFinding {
  case: number;
  kind: string;
  permission: string;
  message: string;
  fix: string;
}

const PHONE: Record<string, string> = {
  available: "has it",
  unavailable: "not on this phone",
  user_action_required: "switched off",
  permission_required: "needs permission",
  restricted: "restricted",
  unknown: "unknown",
  unsupported: "not checked",
};
const PERM: Record<string, string> = {
  granted: "granted",
  denied: "denied",
  not_asked: "not asked yet",
  install: "granted at install",
  not_declared: "not declared",
  none: "no permission needed",
};
const USE: Record<string, string> = {
  used: "✓ used by the app",
  refused: "refused by Android",
  not_used: "not used yet",
  not_tracked: "Android keeps no record",
};

/**
 * USB-504: the phone's hardware, the app's permission and what the app really used, kept apart:
 * only hardware Android recorded the app using gets a tick. Read on demand (not polled).
 */
function HardwareTab() {
  const [v, setV] = useState<{ package: string; hardware: HwRow[]; findings: PermFinding[] } | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const load = () => {
    setBusy(true);
    call<{ package: string; hardware: HwRow[]; findings: PermFinding[] }>("app.permissions", { package: "" })
      .then((r) => {
        setV(r);
        setErr("");
      })
      .catch((e) => setErr(String(e)))
      .finally(() => setBusy(false));
  };
  useEffect(load, []);
  return (
    <div className="dg-logs">
      <div className="dg-line">
        <button onClick={load} disabled={busy}>{busy ? "Reading…" : "Refresh"}</button>{" "}
        <span className="muted">Read from the phone; TUMR never grants permissions or changes settings.</span>
      </div>
      {!v ? (
        <div className="dg-empty">{err || "Reading the app's permissions…"}</div>
      ) : (
        <div className="dg-lines">
          <div className="dg-line"><strong>{v.package}</strong></div>
          {v.findings.map((f) => (
            <div key={f.kind + f.permission} className="dg-line warn" title={f.fix}>
              {f.message}. <span className="muted">{f.fix}</span>
            </div>
          ))}
          <table className="hw-table">
            <thead>
              <tr><th>Hardware</th><th>Phone</th><th>App permission</th><th>Tested by this app</th></tr>
            </thead>
            <tbody>
              {v.hardware.map((h) => (
                <tr key={h.capability}>
                  <td>{h.name}</td>
                  <td className={h.phone === "available" ? "" : "muted"}>{PHONE[h.phone] ?? h.phone}</td>
                  <td className={h.permission_state === "denied" ? "warn" : ""}>{PERM[h.permission_state] ?? h.permission_state}</td>
                  <td className={h.app_use === "used" ? "ok" : h.app_use === "refused" ? "warn" : "muted"}>{USE[h.app_use] ?? h.app_use}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

export function DiagnosticsPanel({ problems, onClose, focus }: { problems: Problem[]; onClose: () => void; focus?: string }) {
  const [tab, setTab] = useState<"problems" | "logs" | "perf" | "hw">("problems");
  return (
    <div className="dg">
      <div className="dg-tabs">
        <button className={tab === "problems" ? "on" : ""} onClick={() => setTab("problems")}>Problems {problems.length ? `(${problems.length})` : ""}</button>
        <button className={tab === "logs" ? "on" : ""} onClick={() => setTab("logs")}>Logs</button>
        <button className={tab === "perf" ? "on" : ""} onClick={() => setTab("perf")} title="Memory, CPU and start-up time of the running app (basic, not a profiler)">App</button>
        <button className={tab === "hw" ? "on" : ""} onClick={() => setTab("hw")} title="The phone's hardware, the app's permissions and what the app really used">Hardware</button>
        {tab === "problems" && problems.length > 0 && <CopyAll problems={problems} />}
        <button className="dg-close" title="Close" onClick={onClose}>✕</button>
      </div>
      {tab === "problems" ? <ProblemsTab problems={problems} focus={focus} /> : tab === "logs" ? <LogsTab /> : tab === "perf" ? <PerfTab /> : <HardwareTab />}
    </div>
  );
}

interface Approval {
  id: string;
  client: string;
  action: string;
  detail: string;
  /** MCP-008: an "Always" answer is remembered (deleting and the fix loop ask every time) */
  can_always?: boolean;
  /** MCP-008: the runtime asks (the fix loop), not the agent */
  from_runtime?: boolean;
}

/** MCP-003: agent requests waiting for the user (polls `approvals.list`). Shown in the preview
 * window and (#54) in the main window, so a request is seen wherever the user looks. */
// UX-AUDIT-01 A-05: people read the agent's name, not its client id
const AGENT_NAME: Record<string, string> = { "claude-code": "Claude Code", "claude-desktop": "Claude Desktop", codex: "Codex", cursor: "Grok Build", vscode: "VS Code", antigravity: "Antigravity" };
const agentName = (id: string) => AGENT_NAME[id] ?? id;

export function Approvals({ className = "" }: { className?: string }) {
  const [pending, setPending] = useState<Approval[]>([]);
  const [busy, setBusy] = useState(false);
  // MCP-008: when a request runs out, the next one takes its place under the mouse: its buttons
  // work only after a moment, so a click meant for the first never answers the second
  const [settled, setSettled] = useState("");
  const shownId = pending[0]?.id ?? "";
  useEffect(() => {
    const t = setTimeout(() => setSettled(shownId), 700);
    return () => clearTimeout(t);
  }, [shownId]);
  useEffect(() => {
    let stop = false;
    const look = async () => {
      try {
        const r = await call<{ pending: Approval[] }>("approvals.list");
        if (!stop) setPending(r.pending ?? []);
      } catch {
        /* Core restarting */
      }
    };
    const loop = async () => {
      while (!stop) {
        await look();
        await new Promise((r) => setTimeout(r, 1500));
      }
    };
    loop();
    // TB-66: the timers of a covered window are slowed; look at once when it comes to the front
    window.addEventListener("focus", look);
    return () => {
      stop = true;
      window.removeEventListener("focus", look);
    };
  }, []);
  const decide = async (id: string, decision: "allow" | "deny", always = false) => {
    setBusy(true);
    try {
      await call("approvals.decide", { id, decision, always });
      setPending((p) => p.filter((a) => a.id !== id));
    } catch {
      /* already answered or timed out */
    } finally {
      setBusy(false);
    }
  };
  if (!pending.length) return null;
  const a = pending[0];
  const wait = busy || settled !== a.id;
  return (
    <div className={`ap ${className}`.trim()} role="alertdialog" aria-label="Agent request">
      <div className="ap-text">
        {a.from_runtime ? (
          <b>{a.action.charAt(0).toUpperCase() + a.action.slice(1)}?</b>
        ) : (
          <>
            <b>{agentName(a.client)}</b> wants to {a.action}:
          </>
        )}{" "}
        <span className="ap-detail">{a.detail}</span>
        {pending.length > 1 && <span className="ap-more"> (+{pending.length - 1} more)</span>}
      </div>
      <div className="ap-actions">
        <button disabled={wait} onClick={() => decide(a.id, "allow")}>Allow</button>
        {a.can_always !== false && (
          <button disabled={wait} onClick={() => decide(a.id, "allow", true)} title="Do not ask again for this agent">Always</button>
        )}
        <button disabled={wait} className="ap-deny" onClick={() => decide(a.id, "deny")}>Deny</button>
      </div>
    </div>
  );
}
