// UPD-004, MATE-171: a newer TUMR, or a newer TUMR Mate for a phone: one card in the corner of the main
// window and of the phone window, once per version. "Later" closes it for good; the side bar of the main
// window keeps an entry, so that it can be found again.
//
// TUMR: Update now is `tumr update --yes --relaunch` (download, size and SHA-256 check, install over
// this copy; settings, toolchains and emulators stay; the app opens again). The terminal and the
// installer's file stand under "Other ways".
// TUMR Mate: installed over the one on the phone, so its projects and the pairing stay; the phone asks.
//
// Asked at start and again every few hours; with `[update] manifest_url = "off"` nothing is contacted
// and nothing shows. When no window of the app is in front, one Windows notification per version says
// so. The windows are separate processes and agree through `localStorage`.
import { useEffect, useState, useSyncExternalStore } from "react";
import { CircleArrowUp, Smartphone } from "lucide-react";
import { applyUpdate, call, checkUpdate, notifyUpdate, openUpdateLink, type UpdateInfo } from "./api";
import { listed } from "./Devices";

/** How often an open app checks again. */
const RECHECK_MS = 60 * 60 * 1000;
/** What the user said "Later" to. */
const LATER_KEY = "tumr.update.later";
const COMMAND = "tumr update";
/** The version a toast was seen for, or a notification was shown for. */
const SEEN_KEY = "tumr.update.seen";
/** How long a background window waits for a window in front to see the toast. */
const NOTIFY_WAIT_MS = 3000;

function readKey(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeKey(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* storage off: at worst a second notification */
  }
}

/** Marks the version seen when this window is in front, else notifies once (see above). */
function announce(version: string): () => void {
  if (readKey(SEEN_KEY) === version) return () => undefined;
  const inFront = () => document.visibilityState === "visible" && document.hasFocus();
  if (inFront()) {
    writeKey(SEEN_KEY, version);
    return () => undefined;
  }
  const t = window.setTimeout(() => {
    if (readKey(SEEN_KEY) === version) return;
    writeKey(SEEN_KEY, version);
    if (!inFront()) notifyUpdate(news.mate?.version ?? null).catch(() => undefined);
  }, NOTIFY_WAIT_MS);
  // coming to the front before the wait ends counts as seen
  const onFocus = () => writeKey(SEEN_KEY, version);
  window.addEventListener("focus", onFocus, { once: true });
  return () => {
    window.clearTimeout(t);
    window.removeEventListener("focus", onFocus);
  };
}

interface MateNews { version: string | null; devices: { id: string; name: string; installed: string; here: boolean }[] }
interface News { tumr: UpdateInfo | null; mate: MateNews | null; open: boolean }

/** One for the whole window: the card and the side bar show the same. */
let news: News = { tumr: null, mate: null, open: false };
const seers = new Set<() => void>();
const tell = (n: Partial<News>) => {
  news = { ...news, ...n };
  seers.forEach((f) => f());
};
const useNews = (): News => useSyncExternalStore((f) => { seers.add(f); return () => seers.delete(f); }, () => news);

/** What there is now; the same words mean "said Later to this". */
const mark = (n: News): string => [n.tumr?.available && `tumr ${n.tumr.available.version}`, n.mate?.version && `mate ${n.mate.version}`].filter(Boolean).join(", ");
const refused = (n: News): boolean => {
  const later = (readKey(LATER_KEY) ?? "").split(", ");
  return mark(n).split(", ").every((m) => later.includes(m));
};

async function check(): Promise<void> {
  const [tumr, mate] = await Promise.all([checkUpdate().catch(() => null), call<MateNews>("mate.updates", {}).catch(() => null)]);
  const next = { ...news, tumr, mate: mate?.version ? mate : null };
  tell({ tumr: next.tumr, mate: next.mate, open: news.open || (!!mark(next) && !refused(next)) });
}

/** The entry in the side bar, as long as something newer is there. */
export function UpdateEntry() {
  const n = useNews();
  if (!mark(n)) return null;
  return (
    <button className="side-item side-update" aria-expanded={n.open} onClick={() => tell({ open: !n.open })}>
      <CircleArrowUp aria-hidden />
      <span className="side-text"><b>Update</b><small>{n.tumr?.available ? `TUMR ${n.tumr.available.version}` : `TUMR Mate ${n.mate!.version}`}</small></span>
    </button>
  );
}

function TumrPart({ info }: { info: UpdateInfo }) {
  const next = info.available!;
  const [state, setState] = useState<"idle" | "updating">("idle");
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState("");
  const fail = (e: unknown) => setError(String(e).replace(/^Error:\s*/, ""));
  // the browser demo has no file list; a real release lists its installer
  const hasInstaller = next.files ? next.files.some((f) => f.kind === "installer") : true;
  if (state === "updating") return <section><h3>TUMR {next.version}</h3><p role="status">Downloading and installing. The app closes and opens again by itself.</p></section>;
  return (
    <section>
      <h3>TUMR {next.version} is here</h3>
      <p className="muted">
        You have {info.current}. Your projects and tools stay.{" "}
        {next.notes_url && <button className="link" onClick={() => openUpdateLink("notes").catch(fail)}>What's new</button>}
      </p>
      {info.last_attempt && (
        // UPD-005: an update that did not install says so, instead of offering the same version again silently
        <p className={info.last_attempt.state === "failed" ? "upd-error" : "muted"}>{info.last_attempt.message}</p>
      )}
      <button className="primary" onClick={() => {
        setState("updating");
        setError("");
        applyUpdate().catch((e) => { fail(e); setState("idle"); });
      }}>Update now</button>
      <details open={info.last_attempt?.state === "failed"}>
        <summary>Other ways</summary>
        <p>In PowerShell: <code>{COMMAND}</code> <button className="link" onClick={() => navigator.clipboard.writeText(COMMAND).then(() => setCopied(true)).catch(() => undefined)}>{copied ? "Copied" : "Copy"}</button></p>
        {hasInstaller && <p>Or <button className="link" onClick={() => openUpdateLink("installer").catch(fail)}>download the installer</button> and open it.</p>}
      </details>
      {error && <p className="upd-error" role="alert">{error}</p>}
    </section>
  );
}

function MatePart({ mate }: { mate: MateNews }) {
  const [busy, setBusy] = useState("");
  const [said, setSaid] = useState<Record<string, string>>({});
  const install = async (d: MateNews["devices"][0]) => {
    setBusy(d.id);
    setSaid((s) => ({ ...s, [d.id]: "Installing. The phone may ask you to allow it." }));
    try {
      const v = await call<{ done: boolean; refused: string | null }>("mate.install", { confirmed: true, target: d.id });
      setSaid((s) => ({ ...s, [d.id]: v.done ? "Up to date" : v.refused ?? "It was not installed." }));
    } catch (e) {
      setSaid((s) => ({ ...s, [d.id]: String(e) }));
    }
    setBusy("");
  };
  return (
    <section>
      <h3>TUMR Mate {mate.version} is here</h3>
      <p className="muted">For {listed(mate.devices.map((d) => d.name))}. Your projects on the phone and its connection stay.</p>
      <ul className="upd-devices">
        {mate.devices.map((d) => (
          <li key={d.id || d.name}>
            <Smartphone aria-hidden />
            <span><b>{d.name}</b><small role="status">{said[d.id] ?? (d.here ? `Has ${d.installed}` : `Has ${d.installed}. Open TUMR Mate on it first.`)}</small></span>
            {said[d.id] !== "Up to date" && <button className="secondary" disabled={!d.here || !!busy} onClick={() => install(d)}>Update</button>}
          </li>
        ))}
      </ul>
    </section>
  );
}

export function UpdateToast({ compact = false }: { compact?: boolean }) {
  const n = useNews();
  useEffect(() => {
    check();
    const id = window.setInterval(check, RECHECK_MS);
    // the other window said "Later": close here too
    const onStorage = (e: StorageEvent) => { if (e.key === LATER_KEY && refused(news)) tell({ open: false }); };
    window.addEventListener("storage", onStorage);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("storage", onStorage);
    };
  }, []);
  const m = mark(n);
  const wanted = m && !refused(n) ? m : "";
  useEffect(() => (wanted ? announce(wanted) : undefined), [wanted]);
  if (!m || !n.open) return null;
  return (
    <div className={compact ? "upd-toast compact" : "upd-toast"} role="region" aria-label="Updates" aria-live="polite">
      {n.tumr?.available && <TumrPart info={n.tumr} />}
      {n.mate && <MatePart mate={n.mate} />}
      <button className="link upd-later" onClick={() => { writeKey(LATER_KEY, m); tell({ open: false }); }}>Later</button>
    </div>
  );
}
