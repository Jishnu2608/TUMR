// TB-162: what had a command only, and belongs where people look for it: a file of the app, its tests,
// trusted folders, signing keys, what agents may do and did, and the tools TUMR installed.
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Check, CircleCheck, Copy, FolderOpen, LoaderCircle } from "lucide-react";
import { call, openFolder } from "./api";
import { projectName } from "./names";

const size = (b: number) => (b >= 1 << 30 ? `${(b / (1 << 30)).toFixed(1)} GB` : b >= 1 << 20 ? `${(b / (1 << 20)).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`);
const plain = (e: unknown) => String(e).replace(/^Error:\s*/, "");
const day = (unix: number) => new Date(unix * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
const moment = (unix: number) => new Date(unix * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

/** The command that does the same, for those who want it. */
function Same({ children }: { children: ReactNode }) {
  return <p className="small muted same">The same as a command: {children}</p>;
}

/** A button that asks in its place before it does something that cannot be taken back. */
export function Sure({ label, name, question, yes, no = "Keep it", busy, onYes }: { label: string; /** for screen readers: what it is about */ name: string; question: string; yes: string; no?: string; busy?: boolean; onYes: () => void }) {
  const [asked, setAsked] = useState(false);
  if (!asked) return <button className="secondary" disabled={busy} onClick={() => setAsked(true)} aria-label={`${label.replace("…", "")}: ${name}`}>{label}</button>;
  return (
    <span className="sure" role="alertdialog" aria-label={`${yes}: ${name}?`}>
      <span>{question}</span>
      <button className="secondary danger" disabled={busy} onClick={() => { setAsked(false); onYes(); }}>{yes}</button>
      <button className="link" autoFocus disabled={busy} onClick={() => setAsked(false)}>{no}</button>
    </span>
  );
}

function CopyText({ text, what }: { text: string; what: string }) {
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const t = window.setTimeout(() => setDone(false), 1800);
    return () => window.clearTimeout(t);
  }, [done]);
  return <button className="copy" aria-label={`Copy ${what}`} onClick={() => void navigator.clipboard.writeText(text).then(() => setDone(true), () => undefined)}>{done ? <><Check aria-hidden /> Copied</> : <><Copy aria-hidden /> Copy</>}</button>;
}

/** Work that takes minutes: what it does, the time so far and the tool's latest line. */
function Working({ what }: { what: string }) {
  const [seconds, setSeconds] = useState(0);
  const [line, setLine] = useState("");
  useEffect(() => {
    const t0 = Date.now();
    let stop = false;
    const t = window.setInterval(() => {
      setSeconds(Math.round((Date.now() - t0) / 1000));
      call<{ lines: { source: string; text: string }[] }>("logs.tail", { limit: 20, level: "I" })
        .then((l) => !stop && setLine(l.lines.filter((x) => x.source !== "logcat" && x.text.trim()).pop()?.text ?? ""))
        .catch(() => undefined);
    }, 1000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, []);
  return (
    <div className="working">
      <p role="status"><LoaderCircle className="spin" aria-hidden /> {what}</p>
      <p className="small muted">{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")} so far. You can go on with something else.</p>
      {line && <p className="small muted one-line">{line}</p>}
    </div>
  );
}

interface Failure { message: string; file?: string | null; line?: number | null }
function Failures({ list }: { list: Failure[] }) {
  return (
    <ul className="failures">
      {list.slice(0, 5).map((p, i) => <li key={i}>{p.message}{p.file && <code> {p.file}{p.line ? `:${p.line}` : ""}</code>}</li>)}
      {list.length > 5 && <li className="muted">and {list.length - 5} more</li>}
    </ul>
  );
}

const SIGNED: Record<string, string> = {
  own: "Signed with your own key. Ready for the store.",
  debug: "Signed for testing. Install it on any phone; a store asks for your own key.",
  no: "Not signed yet. Sign it with your own key before you publish or install it.",
};
interface Made { file: string; bytes: number; signed: string }

/** Framework by framework: what a file of the app is made with. */
function useFramework(path: string): string | null {
  const [f, setF] = useState<string | null>(null);
  useEffect(() => {
    let stop = false;
    setF(null);
    if (path) call<any>("project.detect", { path }).then((v) => !stop && setF(v?.detection?.framework ?? "")).catch(() => !stop && setF(""));
    return () => { stop = true; };
  }, [path]);
  return f;
}

/** Run page: the app as a file, to try it or for a store. */
export function BuildFile({ path }: { path: string }) {
  const framework = useFramework(path);
  const [store, setStore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [files, setFiles] = useState<Made[]>([]);
  const [problem, setProblem] = useState<{ text: string; list: Failure[] } | null>(null);
  useEffect(() => { setFiles([]); setProblem(null); }, [path, store]);
  if (!path || framework === null || framework === "web") return null;
  const gradle = framework === "android-native";
  const make = async () => {
    setBusy(true);
    setFiles([]);
    setProblem(null);
    try {
      // a Kotlin or Java app to try is the same build that runs; the others need the release build
      const v = await call<any>("project.build", store ? { path, release: true } : gradle ? { path } : { path, release: true, debug_key: true });
      if (v.status === "built") setFiles(v.files ?? [{ file: v.apk, bytes: v.bytes ?? 0, signed: "debug" }]);
      else setProblem({ text: v.error ?? "The build failed.", list: v.problems ?? [] });
    } catch (e) {
      setProblem({ text: plain(e), list: [] });
    }
    setBusy(false);
  };
  return (
    <details className="fold manage">
      <summary><b>Make a file of your app</b><span className="seen">To share it, or for a store</span></summary>
      <fieldset className="two-ways" disabled={busy}>
        <legend className="sr-only">What the file is for</legend>
        <label><input type="radio" name="file-for" checked={!store} onChange={() => setStore(false)} /> <span><b>To try or share</b><small>One APK that installs on any Android phone.</small></span></label>
        <label><input type="radio" name="file-for" checked={store} onChange={() => setStore(true)} /> <span><b>For a store</b><small>The release build, as an APK and an app bundle (AAB).</small></span></label>
      </fieldset>
      {busy ? <Working what="Making the file…" /> : <button className="secondary" onClick={make}>Make the file</button>}
      {files.length > 0 && (
        <ul className="rows" role="status">
          {files.map((f) => (
            <li key={f.file}>
              <span><b>{f.file.split(/[\\/]/).pop()}</b> {f.bytes > 0 && <span className="muted">{size(f.bytes)}</span>}<small>{SIGNED[f.signed] ?? SIGNED.no}</small></span>
              <button className="secondary" onClick={() => openFolder(f.file.replace(/[\\/][^\\/]*$/, "")).catch((e) => setProblem({ text: plain(e), list: [] }))}><FolderOpen aria-hidden /> Show in folder</button>
            </li>
          ))}
        </ul>
      )}
      {problem && <div className="problem" role="alert"><strong>{problem.text}</strong><Failures list={problem.list} /></div>}
      <Same><code>tumr build{store ? " --release" : gradle ? "" : " --release --debug-key"}</code></Same>
    </details>
  );
}

/** Run page: the project's own unit tests. */
export function RunTests({ path }: { path: string }) {
  const [busy, setBusy] = useState(false);
  const [v, setV] = useState<any>(null);
  const [error, setError] = useState("");
  useEffect(() => { setV(null); setError(""); }, [path]);
  if (!path) return null;
  const run = async () => {
    setBusy(true);
    setV(null);
    setError("");
    try {
      setV(await call<any>("project.test", { path }));
    } catch (e) {
      setError(plain(e));
    }
    setBusy(false);
  };
  const good = v?.status === "passed";
  const said = !v ? "" : good ? (v.passed == null ? "The project's test script passed." : `All ${v.passed} tests passed${v.skipped ? `, ${v.skipped} skipped` : ""}.`) : v.status === "no_tests" ? "This project has no unit tests yet." : v.status === "failed" ? `${v.failed} failed, ${v.passed ?? 0} passed.` : v.error ?? "The tests did not build.";
  return (
    <details className="fold manage">
      <summary><b>Run its tests</b><span className={good ? "seen ok" : "seen"}>{good ? <><CircleCheck aria-hidden /> {said}</> : "On this PC, no phone needed"}</span></summary>
      {busy ? <Working what="Running the tests…" /> : <button className="secondary" onClick={run}>{v ? "Run them again" : "Run the tests"}</button>}
      {v && (good || v.status === "no_tests" ? <p role="status">{said} {v.seconds != null && <span className="muted">{v.seconds} s</span>}</p> : <div className="problem" role="alert"><strong>{said}</strong><Failures list={v.failures ?? []} /></div>)}
      {error && <div className="problem" role="alert">{error}</div>}
      <Same><code>tumr test</code></Same>
    </details>
  );
}

interface Trusted { path: string; trusted_unix: number; exists: boolean }
/** Settings: the folders TUMR may build, and the way to take that back. */
export function TrustedFolders() {
  const [all, setAll] = useState<Trusted[] | null>(null);
  const [whole, setWhole] = useState(false);
  const [said, setSaid] = useState("");
  const load = useCallback(() => void call<{ folders: Trusted[] }>("project.trusted").then((v) => setAll(v.folders), (e) => setSaid(plain(e))), []);
  useEffect(load, [load]);
  if (!all) return said ? <p className="small warn">{said}</p> : null;
  return (
    <section className="manage">
      <h3>Trusted folders</h3>
      <p className="why">TUMR builds only projects you trust, as a build runs their own code. This covers everything inside the folder.</p>
      {all.length === 0 && <p className="muted">None yet. TUMR asks when you run a project for the first time.</p>}
      <ul className="rows">
        {(whole || all.length <= 6 ? all : all.slice(0, 5)).map((f) => (
          <li key={f.path}>
            <span><b>{projectName(f.path)}</b><small className="folder-line">{f.path}</small><small>{f.exists ? `Trusted since ${day(f.trusted_unix)}` : "This folder is gone"}</small></span>
            <Sure label="Take trust back…" name={f.path} question="TUMR asks again before it builds this project. Nothing in the folder changes." yes="Take it back" no="Keep trust" onYes={() => call("project.trust", { path: f.path, trusted: false }).then(() => { setSaid(`${projectName(f.path)} is not trusted any more.`); load(); }, (e) => setSaid(plain(e)))} />
          </li>
        ))}
      </ul>
      {!whole && all.length > 6 && <button className="link" onClick={() => setWhole(true)}>Show all {all.length}</button>}
      <p className="small" role="status">{said}</p>
      {all.length > 0 && <Same><code>tumr trust --revoke &lt;folder&gt;</code></Same>}
    </section>
  );
}

interface Key { id: string; file?: string | null; sha1?: string | null; sha256?: string | null }
const KEY_NAME: Record<string, string> = { tumr: "TUMR's key", studio: "Android Studio's key", chosen: "Your own choice" };
/** Settings: which debug key signs a project, and the fingerprints that Google's services ask for. */
export function SigningKeys({ projects }: { projects: { path: string; exists: boolean; adapter?: string }[] }) {
  const mine = projects.filter((p) => p.exists && p.adapter !== "web");
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState("");
  const [v, setV] = useState<{ uses: string; keys: Key[] } | null>(null);
  const [said, setSaid] = useState("");
  const [busy, setBusy] = useState(false);
  const at = path || mine[0]?.path || "";
  const ask = (use_key?: string) => {
    setBusy(true);
    setSaid("");
    call<any>("project.debug_key", { path: at, ...(use_key ? { use_key } : {}) })
      .then((r) => { setV(r); if (use_key) setSaid("Changed. An app installed with the other key has to be uninstalled once before the next run."); }, (e) => setSaid(plain(e)))
      .finally(() => setBusy(false));
  };
  useEffect(() => { setV(null); if (open && at) ask(); }, [open, at]); // eslint-disable-line react-hooks/exhaustive-deps
  if (mine.length === 0) return null;
  const used = v?.uses === "default" ? "tumr" : v?.uses;
  return (
    <details className="fold manage" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary><b>Signing key and fingerprints</b><span className="seen">For Google sign-in, Firebase and Maps</span></summary>
      <p className="why">Google's services ask for the fingerprint of the key that signs your app while you build it. Your store key is not touched here.</p>
      <label className="field-line">Project{" "}
        <select className="field" value={at} disabled={busy} onChange={(e) => setPath(e.target.value)}>
          {mine.map((p) => <option key={p.path} value={p.path}>{projectName(p.path)}</option>)}
        </select>
      </label>
      {!v && !said && <p className="busy">Reading the keys…</p>}
      {v && (
        <ul className="rows keys">
          {v.keys.map((k) => (
            <li key={k.id}>
              <span>
                <b>{KEY_NAME[k.id] ?? k.id}</b> {used === k.id && <span className="ok small">signs this project</span>}
                {k.sha1 && k.sha256 ? (
                  <span className="prints">
                    <span>SHA-1</span><code>{k.sha1}</code><CopyText text={k.sha1} what={`SHA-1 of ${KEY_NAME[k.id] ?? k.id}`} />
                    <span>SHA-256</span><code>{k.sha256}</code><CopyText text={k.sha256} what={`SHA-256 of ${KEY_NAME[k.id] ?? k.id}`} />
                  </span>
                ) : <small>It does not exist yet: it is made with the first build.</small>}
              </span>
              {used !== k.id && k.id !== "chosen" && k.sha1 && <button className="secondary" disabled={busy} onClick={() => ask(k.id)}>Use this key</button>}
            </li>
          ))}
        </ul>
      )}
      <p className="small" role="status">{said}</p>
      <Same><code>tumr key show</code></Same>
    </details>
  );
}

interface Client { id: string; name: string; scopes: string[]; grants: string[] }
interface Entry { at_unix: number; client_id: string; action: string; detail?: string | null }
const SCOPE: Record<string, string> = { observe: "see the app and its problems", interact: "tap and type", control: "run and reload your projects" };
const DONE: Record<string, string> = {
  "project.run": "Ran a project", "project.reload": "Reloaded the app", "project.stop": "Stopped the app", "project.test": "Ran tests", "project.status": "Asked how the app is doing", "runtime.digest": "Asked how the app is doing", "session.status": "Asked how the app is doing", "project.detect": "Looked at a project", "project.plan": "Looked at what a project needs",
  "device.screenshot": "Took a screenshot", "device.ui": "Read the screen", "device.input": "Tapped or typed", "device.list": "Looked at the devices", "device.select": "Chose a device",
  "diagnostics.list": "Read the problems", "diagnostics.get": "Read a problem", "logs.tail": "Read the log", "session.start": "Switched the device", "app.clear_data": "Cleared the app's data", "app.uninstall": "Uninstalled the app",
  "app.launch": "Opened the app", "app.restart": "Started the app again", "app.stop": "Stopped the app", "app.perf": "Measured the app", "app.permissions": "Looked at the app's permissions", "device.rotate": "Turned the phone", "device.posture": "Folded the phone", "device.logs": "Read the phone's log", "project.build": "Built a file of the app", "mate.check": "Checked a project for TUMR Mate",
};
/** Each start of an agent's connection: says nothing about what it did. */
const QUIET = new Set(["auth.login", "core.info", "session.wait"]);
/** `{"path":"D:\\app"} → ok`: the part a person wants to know, and what went wrong. */
function detailText(e: Entry): { what: string; wrong: string } {
  const [asked = "", answer = ""] = (e.detail ?? "").split(" → ");
  let what = asked;
  try {
    const p = JSON.parse(asked) as Record<string, unknown>;
    const said = p.path ?? p.project ?? p.package ?? p.text ?? p.key ?? p.kind ?? p.profile ?? p.device;
    what = typeof said === "string" ? said : typeof p.x === "number" ? `at ${p.x}, ${p.y}` : "";
  } catch {
    /* plain text already */
  }
  return { what, wrong: /^error/.test(answer) ? answer.replace(/^error\s*-?\d*:\s*/, "") : "" };
}
const grantText = (g: string) => (g === "device:switch" ? "Switch the device" : g.startsWith("project:") ? `Run ${projectName(g.slice(8))}` : g);

/** Agent page: what agents may do without asking, and what they did. */
export function AgentRights() {
  const [clients, setClients] = useState<Client[] | null>(null);
  const [log, setLog] = useState<Entry[]>([]);
  const [who, setWho] = useState("");
  const [said, setSaid] = useState("");
  const load = useCallback(() => void call<Client[]>("auth.client.list").then(setClients, () => setClients([])), []);
  useEffect(load, [load]);
  useEffect(() => {
    call<{ entries: Entry[] }>("audit.list", { limit: 200, ...(who ? { client: who } : {}) }).then((v) => setLog(v.entries.filter((e) => !QUIET.has(e.action))), () => setLog([]));
  }, [who, clients]);
  if (!clients || clients.length === 0) return null;
  const name = (id: string) => clients.find((c) => c.id === id)?.name ?? "A removed agent";
  const take = (c: Client, g: string) => call("auth.client.grants", { id: c.id, grants: c.grants.filter((x) => x !== g) }).then(() => { setSaid(`${c.name} asks you again before it does that.`); load(); }, (e) => setSaid(plain(e)));
  return (
    <details className="fold manage">
      <summary><b>Permissions and history</b><span className="seen">What your agents may do, and what they did</span></summary>
      <ul className="rows">
        {clients.map((c) => (
          <li key={c.id} className="client">
            <span>
              <b>{c.name}</b>
              <small>It may {c.scopes.map((s) => SCOPE[s] ?? s).join(", ") || "do nothing"}. A new folder or another device needs your yes.</small>
              {c.grants.map((g) => (
                <span key={g} className="grant" title={g}>Always allowed: {grantText(g)} <button className="link" onClick={() => void take(c, g)} aria-label={`Take back: ${grantText(g)}, ${c.name}`}>Take back</button></span>
              ))}
            </span>
            <Sure label="Remove access…" name={c.name} question={`${c.name} cannot reach TUMR any more until you connect it again. Your projects stay as they are.`} yes="Remove access" no="Keep access" onYes={() => void call("auth.client.revoke", { id: c.id }).then(() => { setSaid(`${c.name} has no access any more.`); load(); }, (e) => setSaid(plain(e)))} />
          </li>
        ))}
      </ul>
      <p className="small" role="status">{said}</p>
      <div className="history-head">
        <h3>What they did</h3>
        {clients.length > 1 && (
          <select className="field" aria-label="Whose history" value={who} onChange={(e) => setWho(e.target.value)}>
            <option value="">All agents</option>
            {clients.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
          </select>
        )}
      </div>
      {log.length === 0 ? <p className="muted">Nothing yet.</p> : (
        <ol className="history" tabIndex={0} aria-label="History, the newest first">
          {log.map((e, i) => {
            const d = detailText(e);
            return <li key={i}><time>{moment(e.at_unix)}</time><span><b>{name(e.client_id)}</b> {DONE[e.action] ?? e.action}{d.what && <small title={d.what}>{d.what}</small>}{d.wrong && <small className="warn" title={d.wrong}>It did not work: {d.wrong}</small>}</span></li>;
          })}
        </ol>
      )}
      <Same><code>tumr agent list</code> and <code>tumr agent audit</code></Same>
    </details>
  );
}

interface Component { id: string; version?: string; ok: boolean; source?: string; problem?: string | null; size_bytes: number }
const TOOL: [RegExp, string][] = [
  [/^jdk/, "Java (JDK)"], [/system-images/, "Android for the emulator"], [/platform-tools/, "Android platform tools"], [/build-tools/, "Android build tools"], [/platforms/, "Android platform"],
  [/emulator/, "Android emulator"], [/cmdline/, "Android command-line tools"], [/ndk/, "Android NDK"], [/cmake/, "CMake"], [/flutter/, "Flutter"], [/node/, "Node.js"], [/git/, "Git"], [/mate/, "TUMR Mate of your own"],
];
const toolName = (id: string) => TOOL.find(([re]) => re.test(id))?.[1] ?? id;

/** Tools page: each tool TUMR brought, with repair and remove. */
export function InstalledTools({ onChanged }: { onChanged?: () => void }) {
  const [all, setAll] = useState<Component[] | null>(null);
  const [busy, setBusy] = useState("");
  const [said, setSaid] = useState("");
  const load = useCallback(() => void call<{ components: Component[] }>("components.list", { sizes: false }).then((v) => setAll(v.components.filter((c) => (c.source ?? "managed") === "managed")), (e) => setSaid(plain(e))), []);
  useEffect(load, [load]);
  if (!all || all.length === 0) return said ? <p className="note" role="status">{said}</p> : null;
  const broken = all.filter((c) => !c.ok);
  const does = async (what: string, method: () => Promise<any>, done: (v: any) => string) => {
    setBusy(what);
    setSaid("");
    try {
      setSaid(done(await method()));
      load();
      onChanged?.();
    } catch (e) {
      setSaid(plain(e));
    }
    setBusy("");
  };
  return (
    <details className="fold manage" open={broken.length > 0 || undefined}>
      <summary><b>Tools TUMR installed</b><span className="seen">{broken.length ? <span className="warn">{broken.length} {broken.length === 1 ? "needs" : "need"} a repair</span> : `${all.length}, all in order`}</span></summary>
      {broken.length > 0 && (
        <div className="note" role="status">
          <p>TUMR takes the broken {broken.length === 1 ? "tool" : "tools"} away. Then this page lists {broken.length === 1 ? "it" : "them"} as missing, and one click installs {broken.length === 1 ? "it" : "them"} again.</p>
          <button className="go" disabled={!!busy} onClick={() => void does("repair", () => call("components.repair"), (v) => `Removed ${v.removed?.length ?? 0} broken ${v.removed?.length === 1 ? "tool" : "tools"}. Install what is missing now.`)}>{busy === "repair" ? "Repairing…" : "Repair"}</button>
        </div>
      )}
      <ul className="rows">
        {all.map((c) => (
          <li key={c.id}>
            <span><b>{toolName(c.id)}</b> <span className="muted">{c.version}</span><small>{c.problem ? <span className="warn">{c.problem}</span> : <code>{c.id}</code>}</small></span>
            <Sure label={busy === c.id ? "Removing…" : "Remove…"} name={`${toolName(c.id)} ${c.version ?? ""}`} busy={!!busy} question="Projects that need it cannot build until TUMR installs it again. Your projects stay as they are." yes="Remove it" onYes={() => void does(c.id, () => call("components.remove", { id: c.id }), (v) => `Removed ${toolName(c.id)}${v.freed_bytes ? `, ${size(v.freed_bytes)} are free again` : ""}.`)} />
          </li>
        ))}
      </ul>
      <p className="small" role="status">{said}</p>
      <Same><code>tumr components</code>, <code>tumr repair</code> and <code>tumr remove</code></Same>
    </details>
  );
}

const SIZE_OF = (avd: string) => avd.replace(/^tumr_/, "").replace(/_api.*$/, "");
const sizeName = (avd: string) => { const n = SIZE_OF(avd); return n.charAt(0).toUpperCase() + n.slice(1); };

/** Device page: the emulators that run or sleep now, and how to stop them. */
export function EmulatorsNow() {
  const [up, setUp] = useState<string[]>([]);
  const [rest, setRest] = useState<string[]>([]);
  const [said, setSaid] = useState("");
  useEffect(() => {
    const look = () => {
      if (document.hidden) return;
      call<any>("device.list").then((v) => { setUp((v.emulators ?? []).map((e: any) => e.avd)); setRest(v.resting ?? []); }).catch(() => undefined);
    };
    look();
    const t = window.setInterval(look, 4000);
    return () => window.clearInterval(t);
  }, []);
  if (up.length + rest.length === 0) return said ? <p className="small" role="status">{said}</p> : null;
  const stop = (avd: string, now: boolean) => {
    // the session ends with its run; an emulator beside it is stopped by itself
    call("session.status").then((s: any) => (s?.boot?.avd === avd ? call("session.stop") : null)).then(() => call("device.stop", { profile: SIZE_OF(avd), now }))
      .then(() => { setSaid(now ? `${sizeName(avd)} ends and frees its memory.` : `${sizeName(avd)} is stopped. Start it again within 15 minutes, and it is back in a second.`); setUp((u) => u.filter((x) => x !== avd)); setRest((r) => (now ? r.filter((x) => x !== avd) : r.includes(avd) ? r : [...r, avd])); }, (e) => setSaid(plain(e)));
  };
  return (
    <div className="manage emulators-now">
      <ul className="rows">
        {up.map((a) => (
          <li key={a}>
            <span><b>{sizeName(a)}</b><small>The emulator runs now</small></span>
            <span className="does"><button className="secondary" onClick={() => stop(a, false)}>Stop</button><button className="link" onClick={() => stop(a, true)}>Stop and free its memory</button></span>
          </li>
        ))}
        {rest.map((a) => (
          <li key={a}>
            <span><b>{sizeName(a)}</b><small>Sleeps, ready to be back in a second. It uses no processor, but about 5 GB of memory.</small></span>
            <button className="secondary" onClick={() => stop(a, true)}>Free its memory</button>
          </li>
        ))}
      </ul>
      <p className="small" role="status">{said}</p>
      <Same><code>tumr device stop &lt;size&gt;</code>, with <code>--now</code> to free its memory</Same>
    </div>
  );
}
