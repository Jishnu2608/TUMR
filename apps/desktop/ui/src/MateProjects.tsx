// TMW-07: TUMR Mate in the Desktop app: open a project in it, see what will not work there before
// anything is built, and the list of the projects on the device with its clean-up. The same Core
// methods as `tumr mate …`. Shown only when TUMR Mate is at hand (`mate.release`).

import { useCallback, useEffect, useState } from "react";
import { Hammer, Smartphone, Trash2 } from "lucide-react";
import { call, openPreview } from "./api";

export interface Reason {
  text: string;
  file: string;
  silent?: boolean;
}
export interface Choice {
  reason: "limits" | "no-mate" | "custom-mate" | "flutter" | "packages" | "not-in-mate" | "android" | "prebuild";
  message: string;
  /** `flutter`: the version TUMR Mate carries */
  flutter?: string;
  /** false: a web project, which has no app of its own */
  own_app?: boolean;
  reasons?: Reason[] | null;
}
interface Plan {
  name: string;
  projects: string[];
  parts: { name: string; version: string; projects: string[] }[];
  react_native?: string | null;
  tools_missing?: string | null;
  engine?: string;
  needless?: boolean;
  last_seconds: number;
}
interface Install {
  device: string;
  version: string;
  installed: string | null;
  bytes: number;
  refused: string | null;
}
type Route = "preview" | "full";
type Run = { status: string; error?: string; seconds?: number; choice?: Choice; note?: string };

/** Whether TUMR Mate has a release, or was installed from a file. */
export function useMateAtHand(): boolean {
  const [at, setAt] = useState(false);
  useEffect(() => {
    call<{ at_hand?: boolean }>("mate.release", {})
      .then((r) => setAt(r?.at_hand === true))
      .catch(() => undefined);
  }, []);
  return at;
}

const minutes = (s: number) => (s < 90 ? `${s} s` : `${Math.round(s / 60)} min`);

function Reasons({ all }: { all: Reason[] }) {
  return (
    <ul className="mate-reasons">
      {all.map((r) => (
        <li key={r.text}>
          {r.text}
          {r.silent && " (TUMR may not notice this while the project runs)"} <span className="muted small">{r.file}</span>
        </li>
      ))}
    </ul>
  );
}

const ANSWER: Record<string, string> = {
  ready: "Ready for TUMR Mate: nothing was found that it cannot do.",
  limited: "Opens in TUMR Mate. These parts work only in the app itself:",
  "custom-mate": "Needs a TUMR Mate made for it:",
  "full-only": "Runs as its own app:",
  "not-on-this-device": "Needs a newer Android than this device has.",
  "not-known-yet": "Not known yet:",
};

/** Where `project.run` starts: a phone by its id, an emulator by its size (the one in use, else the standard one). */
export async function runTarget(device: string | undefined, emulator: boolean): Promise<{ device?: string; profile?: string }> {
  if (!emulator) return { device };
  const now = await call<{ session?: { profile?: string; serial?: string } | null }>("session.status").catch(() => null);
  const s = now?.session;
  return { profile: s?.serial?.startsWith("emulator-") && s.profile ? s.profile : "standard" };
}

/** The TUMR Mate part of one project: its button, the check, and what a person has to choose. */
export function MateProject({ path, device, exists, busy, onBusy, onResult, emulator = false, main = false, instead = false, given, onRunning }: {
  path: string;
  device?: string;
  exists: boolean;
  busy: boolean;
  onBusy: (path: string | null) => void;
  onResult: (text: string) => void;
  /** `device` is an emulator. */
  emulator?: boolean;
  /** MATE-135: opening it here is what the person came for. */
  main?: boolean;
  /** The main button beside it opens TUMR Mate: this one is the other way. */
  instead?: boolean;
  /** What a run started elsewhere asks. */
  given?: Choice | null;
  onRunning?: () => void;
}) {
  const [choice, setChoice] = useState<Choice | null>(given ?? null);
  useEffect(() => setChoice(given ?? null), [given]);
  const [checked, setChecked] = useState<{ answer: string; reasons: Reason[] } | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [install, setInstall] = useState<Install | null>(null);
  const [step, setStep] = useState("");

  const work = async (text: string, act: () => Promise<void>) => {
    onBusy(path);
    setStep(text);
    onResult("");
    try {
      await act();
    } catch (e) {
      onResult(String(e));
    } finally {
      setStep("");
      onBusy(null);
    }
  };
  const open = async (route: Route, accept_limits = false, prebuild = false) => {
    setChoice(null);
    setChecked(null);
    setPlan(null);
    setInstall(null);
    const v = await call<Run>("project.run", { path, watch: true, route, accept_limits, prebuild, ...(await runTarget(device, emulator)) });
    if (v.status === "needs_choice" && v.choice) return setChoice(v.choice);
    if (v.status !== "running") return onResult(`Did not start: ${v.error ?? v.status}`);
    if (onRunning) onRunning();
    else openPreview().catch(() => undefined);
    onResult(`${route === "preview" ? "Open in TUMR Mate" : "Running as its own app"} (${v.seconds ?? "?"} s)${v.note ? `. ${v.note}` : ""}`);
  };
  const start = (route: Route, accept = false, prebuild = false) =>
    work(route === "preview" ? "Opening in TUMR Mate…" : prebuild ? "Making the android folder, then building…" : "Starting as its own app…", () => open(route, accept, prebuild));
  const check = () =>
    work("Checking…", async () => {
      setChoice(null);
      setChecked(await call("mate.check", { path, target: device }));
    });
  const lookInstall = () => work("Looking at the device…", async () => setInstall(await call("mate.install", { confirmed: false, target: device })));
  const doInstall = () =>
    work("Installing TUMR Mate…", async () => {
      await call("mate.install", { confirmed: true, target: device });
      await open("preview");
    });
  const installFlutter = (version: string) =>
    work(`Installing Flutter ${version}…`, async () => {
      const { job_id } = await call<{ job_id: string }>("install.start", { path, mate_flutter: true });
      for (;;) {
        const job = await call<{ state: string; message?: string | null }>("install.status", { job_id });
        if (job.state !== "running") {
          if (job.state !== "done") throw new Error(job.message ?? `Flutter ${version} was not installed (${job.state})`);
          break;
        }
        await new Promise((r) => setTimeout(r, 1000));
      }
      await open("preview");
    });
  const lookBuild = () => work("Looking what is needed…", async () => setPlan(await call("mate.build", { paths: [path], target: device })));
  const doBuild = () =>
    work("Building a TUMR Mate for this project…", async () => {
      await call("mate.build", { paths: [path], confirmed: true, target: device });
      await open("preview");
    });
  const ownApp = (
    <button className="secondary" disabled={busy} onClick={() => start("full")}>
      Run as its own app
    </button>
  );

  return (
    <div className="mate-project">
      <p className="mate-line">
        {instead ? (
          <button className="secondary" disabled={!exists || busy} onClick={() => start("full")}>
            Run as its own app
          </button>
        ) : (
          <button className={main ? "primary" : "secondary"} disabled={!exists || busy} onClick={() => start("preview")} title="Open it in TUMR Mate, without installing it">
            <Smartphone aria-hidden /> Open in TUMR Mate
          </button>
        )}
        <button className="link" disabled={!exists || busy} onClick={check}>
          What works there?
        </button>
        <span className="small muted" role="status">
          {step}
        </span>
      </p>
      {checked && (
        <div className="note" role="status">
          <p>{ANSWER[checked.answer] ?? checked.answer}</p>
          <Reasons all={checked.reasons} />
        </div>
      )}
      {choice && !plan && !install && (
        <div className="note" role="alert">
          <p>{choice.message[0].toUpperCase() + choice.message.slice(1)}.</p>
          <Reasons all={choice.reasons ?? []} />
          <p className="mate-line">
            {choice.reason === "limits" && (
              <button className="primary" disabled={busy} onClick={() => start("preview", true)}>
                Open it anyway
              </button>
            )}
            {choice.reason === "no-mate" && (
              <button className="primary" disabled={busy} onClick={lookInstall}>
                Install TUMR Mate
              </button>
            )}
            {choice.reason === "custom-mate" && (
              <button className="primary" disabled={busy} onClick={lookBuild}>
                <Hammer aria-hidden /> Build a TUMR Mate for it
              </button>
            )}
            {choice.reason === "flutter" && choice.flutter && (
              <button className="primary" disabled={busy} onClick={() => installFlutter(choice.flutter ?? "")}>
                Install Flutter {choice.flutter} and open
              </button>
            )}
            {choice.reason === "prebuild" && (
              <button className="primary" disabled={busy} onClick={() => start("full", false, true)}>
                Make the folder and run
              </button>
            )}
            {!["packages", "prebuild"].includes(choice.reason) && choice.own_app !== false && ownApp}
            <button className="link" onClick={() => setChoice(null)}>
              Not now
            </button>
          </p>
        </div>
      )}
      {install && (
        <div className="note" role="alert">
          <p>
            {install.refused ??
              `${install.installed ? `Update TUMR Mate ${install.installed} to ${install.version}` : `Install TUMR Mate ${install.version}`} on ${install.device} (${Math.round(install.bytes / 1_000_000)} MB)? A phone may ask you to allow it.`}
          </p>
          <p className="mate-line">
            {!install.refused && (
              <button className="primary" disabled={busy} onClick={doInstall}>
                Install and open
              </button>
            )}
            <button className="link" onClick={() => setInstall(null)}>
              Not now
            </button>
          </p>
        </div>
      )}
      {plan && (
        <div className="note" role="alert">
          <p>
            {plan.name} for {plan.projects.join(", ")}, with:
          </p>
          <ul className="mate-reasons">
            {plan.react_native && <li>React Native {plan.react_native}, the project's own</li>}
            {plan.parts.map((p) => (
              <li key={p.name}>
                {p.name} {p.version} <span className="muted small">for {p.projects.join(", ")}</span>
              </li>
            ))}
          </ul>
          <p className="small muted">
            An app of its own on the device; the standard TUMR Mate stays as it is. {plan.last_seconds > 0 ? `The last build took ${minutes(plan.last_seconds)}.` : "The first build takes some minutes; later ones are shorter."}
          </p>
          {plan.tools_missing && <p className="problem small">{plan.tools_missing}</p>}
          <p className="mate-line">
            {!plan.tools_missing && (
              <button className="primary" disabled={busy} onClick={doBuild}>
                Build and open
              </button>
            )}
            {ownApp}
            <button className="link" onClick={() => setPlan(null)}>
              Not now
            </button>
          </p>
        </div>
      )}
    </div>
  );
}

interface Listed {
  id: string;
  name: string;
  folder: string;
  kind: string;
  route: string;
  in_mate?: string | null;
  mate_gone?: boolean;
  app?: string | null;
}
interface Cleaned {
  items: { name: string; app?: string | null; data?: boolean; mate?: string | null }[];
  done: boolean;
}

/** The projects that TUMR opened in TUMR Mate or installed as their own app on the device in use. */
export function MateList() {
  const [list, setList] = useState<{ device: string; projects: Listed[] } | null>(null);
  const [ask, setAsk] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const look = useCallback(() => {
    call<{ device: string; projects: Listed[] }>("mate.list", {})
      .then(setList)
      .catch(() => setList(null));
  }, []);
  useEffect(() => {
    look();
    const t = window.setInterval(look, 5000);
    return () => window.clearInterval(t);
  }, [look]);
  if (!list || list.projects.length === 0) return null;
  const remove = async (p: Listed) => {
    setBusy(true);
    setError("");
    try {
      const v = await call<Cleaned>("mate.clean", { projects: [p.id], forget: true, confirmed: true });
      if (!v.done) setError(`${p.name} was not removed.`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      setAsk(null);
      look();
    }
  };
  return (
    <>
      <h3>TUMR Mate on {list.device}</h3>
      <ul className="home-list">
        {list.projects.map((p) => (
          <li key={p.id} className="card home-row">
            <Smartphone aria-hidden />
            <div className="home-grow">
              <p className="big">{p.name}</p>
              <p className="small muted" title={p.folder}>
                {[p.in_mate ? (p.mate_gone ? "was in TUMR Mate, which is not installed any more" : "in TUMR Mate") : "", p.app ? `own app ${p.app}` : ""].filter(Boolean).join(" · ")}
                {` · opens next ${p.route === "full" ? "as its own app" : "in TUMR Mate"}`}
              </p>
              {ask === p.id && (
                <div className="note" role="alert">
                  <p>
                    Remove {p.name} from {list.device}? {p.app ? "Its own app and what it saved there go. " : ""}
                    {p.in_mate ? "What it saved in TUMR Mate goes. " : ""}The project on this PC stays.
                  </p>
                  <p className="mate-line">
                    <button className="primary" disabled={busy} onClick={() => remove(p)}>
                      Remove
                    </button>
                    <button className="link" onClick={() => setAsk(null)}>
                      Keep it
                    </button>
                  </p>
                </div>
              )}
            </div>
            <button className="secondary" disabled={busy} onClick={() => setAsk(p.id)} aria-label={`Remove ${p.name} from the device`}>
              <Trash2 aria-hidden /> Remove
            </button>
          </li>
        ))}
      </ul>
      {error && <p className="problem small">{error}</p>}
    </>
  );
}
