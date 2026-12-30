// MATE-135: TUMR Mate where people look for a phone: a choice of the setup, a tab of the phone window
// and a card on the home screen. All three show the same steps: get the app, connect, open a project.
// Shown only when TUMR Mate is at hand (`mate.release`): before its first release a code would lead nowhere.

import { useCallback, useEffect, useState } from "react";
import { Smartphone, X } from "lucide-react";
import { call, editorMate, inEditor, openDocs } from "./api";
import { ConnectPhone, InstallMate, useMateRelease } from "./MatePhone";
import { listed, openOn, useMyDevices, WhereOpen } from "./Devices";
import { MateProject, runTarget } from "./MateProjects";
import { projectName } from "./names";

export interface Device {
  id: string;
  kind: string;
  status: string;
  model?: string | null;
  /** What its owner calls it. */
  name?: string;
  /** Its pairing with this PC. */
  pair?: string;
}

const isEmulator = (d: Device) => d.kind === "emulator";
export const deviceName = (d: Device) => (isEmulator(d) ? "the emulator" : `${d.name ?? d.model ?? "your phone"} (${d.kind === "usb" ? "cable" : "Wi-Fi"})`);

/** The devices that can be used now, looked at while the window is in front. */
export function useDevices(): Device[] {
  const [list, setList] = useState<Device[]>([]);
  useEffect(() => {
    const look = () => {
      if (document.hidden) return;
      call<{ registry?: Device[] }>("device.list")
        .then((v) => {
          const now = (v.registry ?? []).filter((d) => d.status === "authorised").map(({ id, kind, status, model, name, pair }) => ({ id, kind, status, model, name, pair }));
          setList((old) => (JSON.stringify(old) === JSON.stringify(now) ? old : now));
        })
        .catch(() => undefined);
    };
    look();
    const t = window.setInterval(look, 4000);
    return () => window.clearInterval(t);
  }, []);
  return list;
}

/** Whether TUMR Mate is on `device`; `null` while it is not known. */
function useHasMate(device?: string): [boolean | null, () => void] {
  const [has, setHas] = useState<boolean | null>(null);
  const look = useCallback(() => {
    if (!device) return setHas(null);
    call<{ device: string | null; mates: unknown[] }>("mate.status", { target: device })
      .then((v) => setHas(v.device ? v.mates.length > 0 : null))
      .catch(() => setHas(null));
  }, [device]);
  useEffect(look, [look]);
  return [has, look];
}

/** Puts TUMR Mate on a phone that is plugged in, after saying what will happen. */
function CableInstall({ device }: { device: Device }) {
  const [has, look] = useHasMate(device.id);
  const [plan, setPlan] = useState<{ version: string; bytes: number; refused: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const act = async (what: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await what();
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const phone = device.model ?? "your phone";
  return (
    <div className="mate-code">
      {has && !plan && <p className="small ok">TUMR Mate is on {phone}. <button className="link" disabled={busy} onClick={() => act(async () => setPlan(await call("mate.install", { confirmed: false, target: device.id })))}>Install the newest over it</button></p>}
      {plan ? (
        <>
          <p className="small">
            {plan.refused ?? `TUMR installs TUMR Mate ${plan.version} (${Math.round(plan.bytes / 1_000_000)} MB) on ${phone}. The phone may ask you to allow it. Install starts it.`}
          </p>
          <p className="mate-line">
            {!plan.refused && (
              <button className="primary" disabled={busy} onClick={() => act(async () => {
                await call("mate.install", { confirmed: true, target: device.id });
                setPlan(null);
                look();
              })}>
                {busy ? "Installing…" : "Install"}
              </button>
            )}
            <button className="link" disabled={busy} onClick={() => setPlan(null)}>Not now</button>
          </p>
        </>
      ) : !has && (
        <button className="secondary" disabled={busy} onClick={() => act(async () => setPlan(await call("mate.install", { confirmed: false, target: device.id })))}>
          <Smartphone aria-hidden /> Install on {phone} over the cable
        </button>
      )}
      {error && <p className="problem small" role="alert">{error}</p>}
    </div>
  );
}

/** The three steps. Without `project` (in the setup, before one is chosen) only the first two. */
export function MateSteps({ project, busy = false, shelf = false, onBusy, onOpened }: { /** the devices stand above, on their shelf */ shelf?: boolean; project?: string | null; busy?: boolean; onBusy?: (busy: boolean) => void; onOpened?: (on: Device) => void }) {
  const release = useMateRelease();
  const devices = useDevices();
  const phones = devices.filter((d) => !isEmulator(d));
  const cable = phones.find((d) => d.kind === "usb");
  const [chosen, setChosen] = useState("");
  const [result, setResult] = useState("");
  const [paired, setPaired] = useState<string[]>([]);
  const { devices: mine, together } = useMyDevices();
  // in the owner's order; all together: the first one, and TUMR opens it on the others too
  const order = (d: Device) => (mine.findIndex((m) => m.id === d.id) + 1 || 99);
  phones.sort((a, b) => order(a) - order(b));
  const all = together && phones.length > 1;
  const target = (all ? devices.filter(isEmulator) : devices).find((d) => d.id === chosen) ?? phones[0] ?? devices[0];
  return (
    <ol className="mate-steps">
      <li>
        <h3>Get the app</h3>
        {!cable && paired.length > 0 && <p className="small ok">TUMR Mate is on {listed(paired)}. This step is done.</p>}
        {release && <InstallMate release={release} />}
        {cable ? (
          <CableInstall key={cable.id} device={cable} />
        ) : (
          !release && <p className="small">{paired.length > 0 ? "For another phone: plug it in" : "Plug your phone in"} with a data cable and allow USB debugging. An Install button for it then appears here; nothing is installed before you press it.</p>
        )}
      </li>
      <li>
        <h3>Connect</h3>
        <p className="small">{cable ? `Connected over the cable: ${cable.model ?? "your phone"}. Work without it:` : "Plug the phone in, or work without a cable:"}</p>
        <ConnectPhone onPhones={setPaired} list={!shelf} />
      </li>
      {project !== undefined && (
        <li>
          <h3>Open your project</h3>
          {project && target ? (
            <>
              <label className="small mate-line">
                On
                <select className="field" value={target.id} disabled={busy} onChange={(e) => setChosen(e.target.value)}>
                  {all && <option value={phones[0].id}>All {phones.length} together</option>}
                  {[...(all ? [] : phones), ...devices.filter(isEmulator)].map((d) => <option key={d.id} value={d.id}>{deviceName(d)}</option>)}
                </select>
              </label>
              <MateProject
                key={`${project}|${target.id}`}
                path={project}
                device={target.id}
                emulator={isEmulator(target)}
                exists
                main
                busy={busy}
                onBusy={(p) => onBusy?.(p !== null)}
                onResult={setResult}
                onRunning={onOpened && (() => onOpened(target))}
              />
              {result && <p className="small" role="status">{result}</p>}
            </>
          ) : (
            <p className="small muted">{project ? "Waiting for a phone…" : "Run a project once, then you can open it here."}</p>
          )}
        </li>
      )}
    </ol>
  );
}

const remember = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* no storage: it is said again next time */
  }
};
const recall = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const CARD = "tumr.mateCard";
const ASKED = "tumr.mateAsked";

/** Home: what TUMR Mate is, once. With a phone plugged in that does not have it, once per phone. */
export function MateCard({ project }: { project?: string }) {
  const [closed, setClosed] = useState(() => recall(CARD) === "closed");
  const [open, setOpen] = useState(false);
  const [asked, setAsked] = useState<string[]>(() => (recall(ASKED) ?? "").split(",").filter(Boolean));
  const cable = useDevices().find((d) => d.kind === "usb");
  const [has] = useHasMate(cable?.id);
  const missing = !!cable && has === false && !asked.includes(cable.id);
  if (closed && !missing && !open) return null;
  const close = () => {
    remember(CARD, "closed");
    if (cable && missing) {
      const all = [...asked, cable.id].slice(-20);
      remember(ASKED, all.join(","));
      setAsked(all);
    }
    setClosed(true);
    setOpen(false);
  };
  return (
    <div className="card mate-card">
      <button type="button" className="mate-close" aria-label="Close" onClick={close}><X aria-hidden /></button>
      <h3>{missing ? `Put TUMR Mate on ${cable.model ?? "your phone"}` : "Your projects on your own phone"}</h3>
      <p>TUMR Mate opens your projects without installing each one, over a cable or Wi-Fi. Changes show as you save.</p>
      {open ? (
        <MateSteps project={project ?? null} />
      ) : (
        <p className="mate-line">
          <button className="primary" onClick={() => setOpen(true)}><Smartphone aria-hidden /> Use TUMR Mate</button>
          <button className="link" onClick={() => openDocs("tumr-mate")}>How it works</button>
        </p>
      )}
    </div>
  );
}

/**
 * MATE-136: the same tab in VS Code. The panel may only look; every button starts a `tumr` command in
 * VS Code's terminal, which asks there and says what happens.
 */
export function EditorMateTab() {
  const release = useMateRelease();
  const devices = useDevices();
  const phones = devices.filter((d) => !isEmulator(d));
  const cable = phones.find((d) => d.kind === "usb");
  const [has] = useHasMate(cable?.id);
  const [chosen, setChosen] = useState("");
  const [started, setStarted] = useState("");
  const target = devices.find((d) => d.id === chosen) ?? phones[0] ?? devices[0];
  const run = (action: "open" | "install" | "pair", device?: string) => {
    editorMate(action, device);
    setStarted("Go on in VS Code's terminal.");
  };
  return (
    <section className="mate-tab" aria-label="TUMR Mate">
      <h2>Use your phone with TUMR Mate</h2>
      <p>Your project opens on your phone without installing it. Changes show as you save.</p>
      <ol className="mate-steps">
        <li>
          <h3>Get the app</h3>
          {release && <InstallMate release={release} />}
          {cable && has && <p className="small ok">TUMR Mate is on {cable.model ?? "your phone"}.</p>}
          {cable && has === false && (
            <button className="secondary" onClick={() => run("install", cable.id)}>
              <Smartphone aria-hidden /> Install on {cable.model ?? "your phone"} over the cable
            </button>
          )}
          {!cable && !release && <p className="small">Plug your phone in with a data cable and allow USB debugging. An Install button for it then appears here; nothing is installed before you press it.</p>}
        </li>
        <li>
          <h3>Connect</h3>
          <p className="small">{cable ? `Connected over the cable: ${cable.model ?? "your phone"}. Work without it:` : "Plug the phone in, or work without a cable:"}</p>
          <button className="secondary" onClick={() => run("pair")}>Show a code in the terminal</button>
        </li>
        <li>
          <h3>Open your project</h3>
          {target ? (
            <>
              <label className="small mate-line">
                On
                <select className="field" value={target.id} onChange={(e) => setChosen(e.target.value)}>
                  {[...phones, ...devices.filter(isEmulator)].map((d) => <option key={d.id} value={d.id}>{deviceName(d)}</option>)}
                </select>
              </label>
              <button className="primary" onClick={() => run("open", isEmulator(target) ? undefined : target.id)}>
                <Smartphone aria-hidden /> Open this folder in TUMR Mate
              </button>
            </>
          ) : (
            <p className="small muted">Waiting for a phone…</p>
          )}
        </li>
      </ol>
      {started && <p className="small" role="status">{started}</p>}
    </section>
  );
}

/** The phone window's second tab. */
export function MateTab({ onOpened }: { onOpened: () => void }) {
  return inEditor ? <EditorMateTab /> : <WindowMateTab onOpened={onOpened} />;
}

function WindowMateTab({ onOpened }: { onOpened: () => void }) {
  const [run, setRun] = useState<{ project: string; route?: string; serial?: string } | null>(null);
  const [recent, setRecent] = useState<{ path: string; exists: boolean }[]>([]);
  const [picked, setPicked] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const look = useCallback(() => {
    call<{ run: { project: string; route?: string; serial?: string } | null; recent: { path: string; exists: boolean }[] }>("home.summary")
      .then((h) => {
        setRun(h.run);
        setRecent(h.recent.filter((r) => r.exists).slice(0, 8));
      })
      .catch(() => undefined);
  }, []);
  useEffect(() => {
    look();
    const t = window.setInterval(look, 4000);
    return () => window.clearInterval(t);
  }, [look]);
  const name = projectName;
  const project = picked || run?.project || recent[0]?.path || null;
  const inMate = run?.route === "preview";
  const { devices: mine } = useMyDevices();
  const open = openOn(mine, run?.serial);
  const back = async () => {
    if (!run) return;
    setBusy(true);
    setNote("Starting as its own app…");
    try {
      const v = await call<{ status: string; error?: string }>("project.run", { path: run.project, watch: true, route: "app", ...(await runTarget(undefined, true)) });
      setNote(v.status === "running" ? "" : `Did not start: ${v.error ?? v.status}`);
      if (v.status === "running") onOpened();
    } catch (e) {
      setNote(String(e));
    }
    setBusy(false);
    look();
  };
  return (
    <section className="mate-tab" aria-label="TUMR Mate">
      <h2>Use your phone with TUMR Mate</h2>
      <p>Your project opens on your phone without installing it. Changes show as you save.</p>
      {inMate && (
        <div className="note" role="status">
          <strong>{name(run!.project)} is open in TUMR Mate{open.length > 0 ? ` on ${listed(open.map((d) => d.name))}` : ""}.</strong>
          {mine.length > 1 && <WhereOpen devices={mine} on={run!.serial} project={name(run!.project)} />}
          <p className="mate-line">
            <button className="secondary" disabled={busy} onClick={back}>Switch back to the emulator</button>
          </p>
        </div>
      )}
      {recent.length > 1 && (
        <label className="small mate-line">
          Project
          <select className="field" value={project ?? ""} disabled={busy} onChange={(e) => setPicked(e.target.value)}>
            {[...new Set([...(run ? [run.project] : []), ...recent.map((r) => r.path)])].map((p) => <option key={p} value={p}>{name(p)}</option>)}
          </select>
        </label>
      )}
      <MateSteps project={project} busy={busy} onBusy={setBusy} onOpened={(on) => (isEmulator(on) ? onOpened() : look())} />
      {note && <p className="small" role="status">{note}</p>}
      <p className="small"><button className="link" onClick={() => openDocs("tumr-mate")}>How TUMR Mate works</button></p>
    </section>
  );
}
