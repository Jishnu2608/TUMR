// "Connect your agent" (Phase 10.5, CON-005): the wizard's last step. Every action runs
// `tumr agent … --json` through the desktop app (agents.rs), so the page shows exactly what the
// CLI would do: the files it changes, as a diff, before anything is written.
import { type ReactNode, useEffect, useState } from "react";
import { CircleCheck, CircleHelp, CircleX, Hand } from "lucide-react";
import { Why } from "./why";
import { ConnectCard } from "./MatePhone";
import { agentCli, call } from "./api";
import { moveInside, stop } from "./a11y";
import { AgentRights } from "./Manage";

/** Where an agent is connected: this project privately (Claude Code), a file in the project, or every project. */
type Scope = "local" | "project" | "user";
const SCOPE_NAME: Record<Scope, string> = { local: "this project, private", project: "this project, shared file", user: "all projects" };

type ClientRow = {
  id: string;
  name: string;
  installed: boolean;
  user_connected: boolean;
  project_connected: boolean;
  local_connected: boolean;
  /** The scope `tumr agent setup` uses by itself: the connected one, else the agent's default. */
  default_scope: Scope;
  user_config: string | null;
  project_config: string | null;
  local_config: string | null;
};
type Plan = { name: string; scope: Scope; remove: boolean; client_exists: boolean; changes: { path: string; action: string; diff: string; warning?: string | null }[]; applied: boolean; note?: string | null; next_step: string };
type Check = { result: "ok" | "warn" | "fail"; what: string; fix: string | null };
type Report = { client: string; checks: Check[]; fixed: string[] }[];

/** Agents whose connection also installs the stop hook: the automatic error loop (HOOK-001). */
const LOOP: Record<string, true> = { "claude-code": true, codex: true, cursor: true, antigravity: true, vscode: true };

/** AUD-P1-8: whether the automatic error loop is on for this agent, in one sentence. */
function loopLine(row: ClientRow, connected: boolean): { ok: boolean; text: string } {
  if (!LOOP[row.id]) {
    return { ok: true, text: `No automatic loop for ${row.name}: ask it to check the app's problems (its runtime tools include them).` };
  }
  // AUD-P1-32: Claude Code also hears after each file edit; the others only when they finish
  const during = row.id === "claude-code" ? " It also hears about problems the app already shows after each file edit, while it works." : "";
  return connected
    ? { ok: true, text: `Automatic error loop set up: when ${row.name} finishes a task, it is told about build errors, crashes and runtime errors in the running app and keeps fixing them, as the fix loop setting above allows (Auto, Ask or Off).${during}` }
    : { ok: false, text: `Automatic error loop off: ${row.name} is not told about errors in the running app until you connect it.` };
}

/** Installed, or connected although TUMR cannot see it: worth a card of its own. */
const here = (r: ClientRow): boolean => r.installed || r.local_connected || r.project_connected || r.user_connected;

/** The last folder name of a path. */
function folderName(p: string): string {
  return p.split(/[\\/]/).filter(Boolean).pop() ?? "";
}

export function AgentsStep({ project, onBack, onDone }: { project: string; onBack?: () => void; onDone?: () => void }) {
  const [rows, setRows] = useState<ClientRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = () => {
    setError(null);
    agentCli<ClientRow[]>({ action: "clients", project })
      .then(setRows)
      .catch((e) => setError(String(e)));
  };
  useEffect(load, [project]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <section>
      <h2>Bring your coding agent</h2>
      <Why step="agents" />
      {rows && rows.some((r) => LOOP[r.id] && r.installed) && !rows.some((r) => LOOP[r.id] && (r.local_connected || r.project_connected || r.user_connected)) && (
        <div className="problem" role="status">
          <strong>The automatic error loop is off.</strong> None of your coding agents is connected, so errors in the running app reach them
          only when you paste them in. Connect one below.
        </div>
      )}
      {error && <div className="problem" role="alert">{error} <button className="secondary" onClick={load}>Try again</button></div>}
      {!rows && !error && <p className="busy">Looking for coding agents on this PC…</p>}
      {rows && rows.filter(here).map((r) => <AgentCard key={r.id} row={r} project={project} onChanged={load} />)}
      {rows && rows.some((r) => !here(r)) && (
        <details className="found" open={!rows.some(here) || undefined}>
          <summary>Not on this PC yet: {rows.filter((r) => !here(r)).map((r) => r.name).join(", ")}</summary>
          {rows.filter((r) => !here(r)).map((r) => <AgentCard key={r.id} row={r} project={project} onChanged={load} />)}
        </details>
      )}
      <p className="muted small">
        Another MCP client: <code>tumr agent add &lt;name&gt;</code>, then start <code>tumr.exe mcp --client &lt;name&gt;</code>.
      </p>
      {/* MATE-101: once an agent can work with it */}
      {rows?.some((r) => r.local_connected || r.project_connected || r.user_connected) && <ConnectCard />}
      <AgentRights />
      {onBack && (
        <div className="nav">
          <button className="secondary" onClick={onBack}>Back</button>
          {onDone ? <button className="go" onClick={onDone}>Finish</button> : <span />}
        </div>
      )}
    </section>
  );
}

function AgentCard({ row, project, onChanged }: { row: ClientRow; project: string; onChanged: () => void }) {
  const scopes = (["local", "project", "user"] as const).filter((s) => row[`${s}_config`]);
  const [scope, setScope] = useState<Scope>(row.default_scope);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [report, setReport] = useState<Report | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const connected = row.local_connected || row.project_connected || row.user_connected;
  const needsProject = scope !== "user" && !project;

  const run = async <T,>(label: string, f: () => Promise<T>, then: (v: T) => void) => {
    setBusy(label);
    setError(null);
    try {
      then(await f());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };
  const preview = (remove: boolean) =>
    run("Preparing", () => agentCli<Plan>({ action: "plan", client: row.id, project, scope, remove }), (p) => {
      setReport(null);
      setDone(null);
      setPlan(p);
    });
  const apply = () =>
    run(plan?.remove ? "Disconnecting" : "Connecting", () => agentCli<Plan>({ action: "apply", client: row.id, project, scope, remove: plan?.remove }), (p) => {
      setPlan(null);
      setDone(p.next_step);
      onChanged();
    });
  const doctor = (fix: boolean) =>
    run(fix ? "Repairing" : "Testing the connection", () => agentCli<Report>({ action: fix ? "fix" : "doctor", client: row.id, project }), (r) => {
      setPlan(null);
      setReport(r);
      if (fix) onChanged();
    });

  // UI-009: with the error loop's settings, the connection is the first field of their row;
  // without them it stays next to the name. Either way a row fills the card from edge to edge.
  const settings = !!LOOP[row.id] && connected;
  const connect = (
    <div className="agent-connect">
      {scopes.length > 1 && (
        <select className="field" aria-label={`Where to connect ${row.name}`} title={`${row.local_config ? "This project, private: only for you, nothing with this PC's path goes into the project. Shared file: .mcp.json in the project. " : "This project: only when the agent works in this folder. "}All projects: in every folder on this PC.${row.user_connected && !row.project_connected && !row.local_connected ? " Already connected for all projects." : ""}`} value={scope} onChange={(e) => { setScope(e.target.value as Scope); setPlan(null); }}>
          {row.local_config && <option value="local">This project (private)</option>}
          <option value="project">{row.local_config ? "This project (shared file)" : "This project"}</option>
          <option value="user">All projects</option>
        </select>
      )}
      {/* UX-AUDIT-01 A-06: an agent that is not on this PC cannot be connected yet */}
      <button onClick={() => preview(false)} disabled={!!busy || needsProject || (!row.installed && !connected)} title={!row.installed && !connected ? `Install ${row.name} first, then come back to connect it` : undefined}>
        {connected ? "Update" : "Connect"}
      </button>
    </div>
  );

  return (
    <div className="card agent">
      <div className="agent-head">
        <div className="agent-id">
          <h3 className="agent-name">{row.name}</h3>
          <div className="agent-tags">
            <span className={`tag ${row.installed ? "reuse" : "plain"}`}>{row.installed ? "Installed" : "Not found on this PC"}</span>
            <span className={`tag ${connected ? "install" : "plain"}`}>
              {connected ? `Connected · ${scopes.filter((s) => row[`${s}_connected`]).map((s) => (scopes.length > 2 ? SCOPE_NAME[s] : s === "user" ? "all projects" : "this project")).join("; ")}` : "Not connected"}
            </span>
            {connected && LOOP[row.id] && (
              <span className="tag install" title={loopLine(row, true).text}>Error loop on</span>
            )}
          </div>
        </div>
        <div className="agent-actions">
          {!settings && connect}
          {connected && (
            <button className="secondary" onClick={() => doctor(false)} disabled={!!busy} title="Starts the runtime's MCP server as this agent does, checks its settings, token and stop hook, and asks the runtime what the hook would report now">
              Test connection
            </button>
          )}
          {connected && <button className="secondary" onClick={() => preview(true)} disabled={!!busy}>Disconnect</button>}
        </div>
      </div>
      {settings && <LoopControls id={row.id} name={row.name} connect={connect} />}
      {settings && project && row.installed && <OpenAgent id={row.id} name={row.name} project={project} />}
      {row.installed && !connected && (
        // AUD-P2-29: the status is for this folder; another project may well be connected
        <p className="muted small agent-note" title={row.project_config && project ? `Connections are per folder: ${row.name} may be connected in another project, but not in ${folderName(project)}.` : undefined}>
          {LOOP[row.id] ? `Connect to send ${row.name} the app's errors automatically.` : "Ask it to check the app's problems: its runtime tools include them."}
          {row.id === "claude-desktop" && " Quit Claude Desktop fully first, also from the tray."}
        </p>
      )}
      {row.installed && connected && !LOOP[row.id] && <p className="muted small agent-note">Ask it to check the app's problems: its runtime tools include them.</p>}
      {needsProject && <p className="muted small">Choose a project first, or connect for all projects.</p>}
      {busy && <p className="muted small">{busy}…</p>}
      {error && <div className="problem" role="alert">{error}</div>}
      {done && <p className="ok small">{done}</p>}
      {plan && (
        <div className="agent-plan">
          {plan.changes.length === 0 && plan.client_exists ? (
            <p className="small">Nothing to change: {row.name} is already {plan.remove ? "disconnected" : "connected"} here.</p>
          ) : (
            <>
              <p className="small">
                {plan.remove ? "Disconnecting" : "Connecting"} {row.name} ({row.local_config ? SCOPE_NAME[plan.scope] : plan.scope === "user" ? "all projects" : "this project"}) changes:
              </p>
              {!plan.remove && !plan.client_exists && <p className="small">• a new agent client <code>{row.id}</code> with its own token (no admin rights; new folders and device switches ask you first)</p>}
              {plan.changes.map((c) => (
                // AUD-P2-28: every file's change is shown, not only its name
                <details key={c.path} open>
                  <summary className="small">
                    {c.action} <code>{c.path}</code>
                  </summary>
                  <pre className="diff" tabIndex={0}>{c.diff || "(no text change)"}</pre>
                  {c.warning && <p className="small warn agent-commit-warn">{c.warning}.</p>}
                </details>
              ))}
              {plan.note && <p className="small agent-commit-warn">{plan.note}</p>}
              <div className="row">
                <span />
                <span>
                  <button className="secondary" onClick={() => setPlan(null)}>Cancel</button>{" "}
                  <button onClick={apply} disabled={!!busy}>{plan.remove ? "Disconnect" : "Apply"}</button>
                </span>
              </div>
            </>
          )}
        </div>
      )}
      {report && (
        <div className="agent-plan">
          {report.length === 0 && <p className="small">Not connected.</p>}
          {report.length > 0 && (() => {
            const all = report.flatMap((r) => r.checks);
            const fails = all.filter((k) => k.result === "fail").length;
            const warns = all.filter((k) => k.result === "warn").length;
            return (
              <p className={`small loop ${fails ? "off" : "on"}`}>
                {fails
                  ? `Not working: ${fails} problem${fails === 1 ? "" : "s"} below.`
                  : `Working: ${row.name} reaches the runtime${LOOP[row.id] ? " and its stop hook answers" : ""}.${warns ? ` ${warns} warning${warns === 1 ? "" : "s"} below.` : ""}`}
              </p>
            );
          })()}
          {report.map((r) => (
            <ul key={r.client} className="readiness">
              {r.checks.map((k, i) => (
                <li key={i}>
                  <span className={k.result === "ok" ? "ok" : "warn"}>{k.result === "ok" ? "OK" : k.result === "warn" ? "Warning" : "Problem"}</span>
                  {k.what}
                  {k.result !== "ok" && k.fix && <span className="muted small"> — fix: <code>{k.fix}</code></span>}
                </li>
              ))}
              {r.fixed.map((s) => (
                <li key={s}><span className="ok">Fixed</span>{s} scope now points at this tumr.exe</li>
              ))}
            </ul>
          ))}
          {report.some((r) => r.checks.some((k) => k.fix?.includes("--fix"))) && (
            <button onClick={() => doctor(true)} disabled={!!busy}>Repair</button>
          )}
        </div>
      )}
    </div>
  );
}

interface OpenStep {
  step: string;
  label: string;
  status: "verified" | "not-verified" | "manual" | "failed";
  detail: string;
}

function StepIcon({ s }: { s: OpenStep["status"] }) {
  if (s === "verified") return <CircleCheck aria-label="TUMR saw it" className="ok-icon" />;
  if (s === "failed") return <CircleX aria-label="failed" className="bad-icon" />;
  if (s === "manual") return <Hand aria-label="a step for you" className="warn-icon" />;
  return <CircleHelp aria-label="TUMR could not see it" className="muted-icon" />;
}

/** CRT-D: opens the connected agent in the project, and says what TUMR saw of it. */
function OpenAgent({ id, name, project }: { id: string; name: string; project: string }) {
  const [opening, setOpening] = useState(false);
  const [steps, setSteps] = useState<OpenStep[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const open = () => {
    setOpening(true);
    setError(null);
    agentCli<{ steps: OpenStep[] }>({ action: "open", client: id, project })
      .then((v) => setSteps(v.steps))
      .catch((e) => setError(String(e).replace(/^Error:\s*/, "")))
      .finally(() => setOpening(false));
  };
  return (
    <div className="open-agent">
      {!steps && (
        <button className="secondary" onClick={open} disabled={opening}>
          {opening ? `Opening ${name}… (up to a minute)` : `Open ${name} in ${folderName(project)}`}
        </button>
      )}
      {error && <div className="problem" role="alert">{error}</div>}
      {steps && (
        <>
          <ul className="open-steps">
            {steps.map((s) => (
              <li key={s.step}>
                <StepIcon s={s.status} />
                <strong>{s.label}</strong>
                <span className="small muted">{s.detail}</span>
              </li>
            ))}
          </ul>
          <p className="small muted">Only what TUMR could see is marked done; a question mark means it may have happened, or not yet.</p>
        </>
      )}
    </div>
  );
}

/** AG-01: how the stop hook may send this agent back: Auto / Ask / Off and a cap. */
function LoopControls({ id, name, connect }: { id: string; name: string; connect: ReactNode }) {
  const [s, setS] = useState<{ mode: string; cap: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    call<any>("agent.loop", { client: id })
      .then(setS)
      .catch((e) => setError(String(e)));
  }, [id]);
  const save = (next: NonNullable<typeof s>) => {
    setS(next);
    setSaved(false);
    call<any>("agent.loop.set", { client: id, ...next })
      .then((v) => {
        setS(v);
        setError(null);
        setSaved(true);
      })
      .catch((e) => setError(String(e)));
  };
  const connection = (
    <div className="lc-field lc-connect">
      <span className="lc-label">Connected for</span>
      {connect}
    </div>
  );
  if (!s) {
    return (
      <div className="loop-controls">
        {connection}
        {error && <span className="field-error small lc-error">{error}</span>}
      </div>
    );
  }
  const off = s.mode === "off";
  return (
    <div className="loop-controls" role="group" aria-label={`How ${name} is sent back to fix the app`}>
      {connection}
      <div className="lc-field lc-mode">
        <span className="lc-label">
          Error loop
          <span className={`lc-saved ${saved ? "show" : ""}`} aria-live="polite">{saved ? "Saved" : ""}</span>
        </span>
        <div className="segmented" role="radiogroup" aria-label="Error loop mode" onKeyDown={(e) => moveInside(e, "walk")}>
          {([["auto", "Auto", "Sends the agent back by itself"], ["ask", "Ask me", "Asks you in this window before each send-back"], ["off", "Off", "Never; problems are only listed"]] as const).map(([v, label, t]) => (
            <button key={v} type="button" role="radio" aria-checked={s.mode === v} tabIndex={stop(s.mode === v, false, false)} className={s.mode === v ? "on" : ""} title={t} onClick={() => s.mode !== v && save({ ...s, mode: v })}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <label className="lc-field">
        <span className="lc-label">Max per prompt</span>
        <input className="field num" type="number" min={1} max={100} value={s.cap} onChange={(e) => save({ ...s, cap: Math.max(1, Math.min(100, Number(e.target.value) || 1)) })} disabled={off} />
      </label>
      {error && <span className="field-error small lc-error">{error}</span>}
    </div>
  );
}
