// MATE-166: the owner's own devices with TUMR Mate, on one shelf: each drawn in its shape and size,
// lit while it is here. The order from left to right is the priority: the first one that is here
// gets a project. Home's Run uses the same names and the same order (`useMyDevices`).
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ArrowLeft, ArrowRight, Pencil, Plus } from "lucide-react";
import { call } from "./api";
import { moveInside, stop } from "./a11y";

export type Form = "phone" | "foldable" | "tablet";

export interface MyDevice {
  /** The pairing; empty for a device that is only here over a cable. */
  pair: string;
  /** Its id for a run; `null` while TUMR cannot tell it. */
  id: string | null;
  name: string;
  form: Form;
  wifi: boolean;
  cable: boolean;
  seen: number;
  /** The project that runs is open there too (MATE-167). */
  beside: boolean;
}

interface Paired { id: string; name: string; connected: boolean; device?: string | null; model?: string; form?: Form; seen_unix?: number; beside?: boolean }
interface Seen { id: string; kind: string; status: string; model?: string | null; name?: string; /** its pairing, once Mate has said it */ pair?: string }

/** Paired devices in the owner's order, then those on a cable that are not paired. A device that is
 *  here both ways is one: Mate tells which; from an older one its model, when only one of each has it. */
function join(paired: Paired[], all: Seen[]): MyDevice[] {
  const cables = all.filter((d) => d.kind === "usb" && d.status === "authorised");
  const mine = paired.map((p) => {
    const twins = paired.filter((q) => q.model && q.model === p.model);
    // a pairing from before TUMR noted the model is told by its name
    const sure = cables.find((c) => c.pair === p.id);
    const usb = cables.filter((c) => !c.pair && (p.model ? c.model === p.model : c.name === p.name));
    const cable = sure ? sure : twins.length === 1 && usb.length === 1 ? usb[0] : null;
    return { pair: p.id, id: p.connected ? p.device ?? null : cable?.id ?? null, name: p.name, form: p.form ?? "phone", wifi: p.connected, cable: !!cable, seen: p.seen_unix ?? 0, beside: !!p.beside, usb: cable?.id };
  });
  const known = new Set(mine.map((m) => m.usb));
  return [
    ...mine.map(({ usb: _, ...m }) => m),
    ...cables.filter((c) => !known.has(c.id)).map((c) => ({ pair: "", id: c.id, name: c.name ?? c.model ?? "Your phone", form: "phone" as Form, wifi: false, cable: true, seen: 0, beside: false })),
  ];
}
export const here = (d: MyDevice) => (d.wifi || d.cable) && !!d.id;

type Change = { order?: string[]; rename?: [string, string]; forget?: string; together?: boolean };
const after = (all: MyDevice[], c: Change): MyDevice[] => {
  const place = (d: MyDevice) => (d.pair ? (c.order?.indexOf(d.pair) ?? 0) : 999);
  const kept = all.filter((d) => !c.forget || d.pair !== c.forget).map((d) => (c.rename && d.pair === c.rename[0] ? { ...d, name: c.rename[1] } : d));
  return c.order ? [...kept].sort((a, b) => place(a) - place(b)) : kept;
};

export function useMyDevices(): { devices: MyDevice[]; together: boolean; change: (what: Change) => Promise<void> } {
  const [devices, setDevices] = useState<MyDevice[]>([]);
  const [together, setTogether] = useState(false);
  const turn = useRef(0);
  const cables = useRef<Seen[] | null>(null);
  const look = useCallback(async (what: Change = {}) => {
    // a change shows at once, and an answer from before it does not take it back
    const mine = Object.keys(what).length > 0 ? ++turn.current : turn.current;
    setDevices((old) => after(old, what));
    if (what.together !== undefined) setTogether(what.together);
    // MATE-169: in the back only who is here and what is open there; the device list would keep
    // TUMR's adb running
    const front = !document.hidden && document.hasFocus();
    const w = await call<{ phones: Paired[]; together?: boolean }>("mate.wifi", what);
    if (front || !cables.current) cables.current = (await call<{ registry?: Seen[] }>("device.list").catch(() => ({ registry: [] }))).registry ?? [];
    const next = join(w.phones, cables.current);
    if (mine !== turn.current) return;
    setDevices((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    setTogether(!!w.together);
  }, []);
  useEffect(() => {
    const ask = () => { if (!document.hidden) look().catch(() => undefined); };
    look().catch(() => undefined);
    const t = window.setInterval(ask, 4000);
    window.addEventListener("focus", ask);
    return () => {
      window.clearInterval(t);
      window.removeEventListener("focus", ask);
    };
  }, [look]);
  return { devices, together, change: look };
}

const ago = (unix: number) => {
  const min = Math.floor(Date.now() / 60_000 - unix / 60);
  if (!unix) return "";
  if (min < 2) return "a moment ago";
  if (min < 60) return `${min} min ago`;
  if (min < 48 * 60) return `${Math.floor(min / 60)} h ago`;
  return `${Math.floor(min / 1440)} days ago`;
};
const how = (d: MyDevice) => (d.wifi && d.cable ? "Here, by network and cable" : d.wifi ? "Here, by network" : d.cable ? "Here, by cable" : `Not here${d.seen ? `, seen ${ago(d.seen)}` : ""}`);

/** "A", "A and B", "A, B and C". */
export const listed = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);
/** Where the project that runs is open now: the run's own device `on`, then those beside it. */
export const openOn = (all: MyDevice[], on?: string) => all.filter((d) => (!!on && d.id === on) || d.beside);

/** MATE-168: all devices in a row, small, those with the open project lit with its letter. */
export function WhereOpen({ devices, on, project }: { devices: MyDevice[]; on?: string; project: string }) {
  const open = openOn(devices, on);
  return (
    <ul className="where-open" aria-label={`Where ${project} is open`}>
      {devices.map((d) => {
        const live = open.includes(d);
        return (
          <li key={d.pair || d.id || d.name} className={`dev ${d.form}${here(d) ? " is-here" : ""}${live ? " live" : ""}`}>
            <Shape form={d.form} letter={live ? project.slice(0, 1).toUpperCase() : undefined} />
            <span><b>{d.name}</b><small>{live ? "Open" : here(d) ? "Here, not open" : "Not here"}</small></span>
          </li>
        );
      })}
    </ul>
  );
}

/** The device as an outline, sizes true to each other. */
function Shape({ form, letter }: { form: Form; letter?: string }) {
  const [w, h] = form === "tablet" ? [96, 67] : form === "foldable" ? [64, 72] : [33, 69];
  return (
    <svg className="shape" style={{ width: w, height: h }} viewBox={`0 0 ${w} ${h}`} aria-hidden="true">
      <rect className="body" x="1" y="1" width={w - 2} height={h - 2} rx={form === "phone" ? 8 : 7} />
      <rect className="glass" x="4.5" y="4.5" width={w - 9} height={h - 9} rx="4.5" />
      {form === "foldable" && <path className="crease" d={`M${w / 2} 5V${h - 5}`} />}
      {letter && <text x={w / 2} y={h / 2} dominantBaseline="central" textAnchor="middle">{letter}</text>}
    </svg>
  );
}

export function Shelf({ devices, together, change, run, onAdd, onOpen, busy }: {
  devices: MyDevice[];
  /** A project opens on all of them that are here, not only on the first one. */
  together: boolean;
  change: (what: Change) => Promise<void>;
  /** What runs now: the device it is on and the project's name. */
  run: { device: string; project: string } | null;
  onAdd: () => void;
  /** Opens the project of this page there; absent without one. */
  onOpen?: (d: MyDevice) => void;
  busy: boolean;
}) {
  const [picked, setPicked] = useState("");
  const [name, setName] = useState<string | null>(null);
  const [asked, setAsked] = useState(false);
  const [note, setNote] = useState("");
  const row = useRef<HTMLDivElement>(null);
  const key = (d: MyDevice) => d.pair || d.id || d.name;
  const first = devices.find(here);
  const d = devices.find((x) => key(x) === picked) ?? first ?? devices[0];
  const paired = devices.filter((x) => x.pair);
  const at = d ? paired.findIndex((x) => x.pair === d.pair) : -1;
  const act = async (what: Change, said: string) => {
    try {
      await change(what);
      setNote(said);
    } catch (e) {
      setNote(String(e));
    }
  };
  const move = (by: number) => {
    const ids = paired.map((x) => x.pair);
    ids.splice(at + by, 0, ...ids.splice(at, 1));
    setPicked(key(d));
    act({ order: ids }, `${d.name} is number ${at + by + 1} now.`);
  };
  const pick = (x: MyDevice) => { setPicked(key(x)); setName(null); setAsked(false); setNote(""); };
  const keys = (e: KeyboardEvent<HTMLDivElement>) => moveInside(e);
  if (!d) return null;
  const shows = (x: MyDevice) => !!run && (run.device === x.id || x.beside);
  const runs = shows(d);
  return (
    <div className="shelf">
      <h3>Your devices</h3>
      {paired.length > 1 && (
        <div className="shelf-mode">
          <span id="shelf-mode">A project opens on</span>
          <div className="segmented" role="radiogroup" aria-labelledby="shelf-mode" onKeyDown={moveInside}>
            <button type="button" role="radio" aria-checked={!together} tabIndex={stop(!together, true, false)} className={together ? "" : "on"} onClick={() => act({ together: false }, "")}>First one here</button>
            <button type="button" role="radio" aria-checked={together} tabIndex={stop(together, false, false)} className={together ? "on" : ""} onClick={() => act({ together: true }, "")}>All together</button>
          </div>
        </div>
      )}
      <p className="small muted">
        {together && paired.length > 1
          ? "Every device that is here shows the project at the same time, and each saved change reaches all of them. One that joins later gets it too."
          : "All of them can be connected at once. A project opens on the first one from the left that is here; a tap in TUMR Mate opens it on the device you tapped."}
      </p>
      <div className="shelf-row" ref={row} role="radiogroup" aria-label="Your devices, the first one comes first" onKeyDown={keys}>
        {devices.map((x, i) => {
          const live = shows(x);
          return (
            <button key={key(x)} type="button" role="radio" aria-checked={x === d} tabIndex={stop(x === d, i === 0, false)} className={`dev ${x.form}${here(x) ? " is-here" : ""}${live ? " live" : ""}`} onClick={() => pick(x)}>
              <Shape form={x.form} letter={live ? run!.project.slice(0, 1).toUpperCase() : undefined} />
              <span className="dev-name">{x.name}</span>
              <span className="dev-how">{live ? "Open" : x === first && !together ? "First choice" : here(x) ? "Here" : "Not here"}</span>
            </button>
          );
        })}
        <button type="button" className="dev add" onClick={onAdd}>
          <span className="shape-add"><Plus aria-hidden /></span>
          <span className="dev-name">Add a device</span>
          <span className="dev-how">with a code</span>
        </button>
      </div>
      <div className="dev-about">
        {name === null ? (
          <p className="dev-line"><b>{d.name}</b> <span className="muted">{how(d)}{runs ? `. Runs ${run!.project}` : ""}</span></p>
        ) : (
          <form className="dev-line" onSubmit={(e) => { e.preventDefault(); if (name.trim()) act({ rename: [d.pair, name.trim()] }, "Renamed.").then(() => setName(null)); }}>
            <input className="field" autoFocus value={name} maxLength={40} aria-label="Name of this device" onChange={(e) => setName(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); setName(null); } }} />
            <button className="secondary" type="submit" disabled={!name.trim()}>Save</button>
            <button className="link" type="button" onClick={() => setName(null)}>Cancel</button>
          </form>
        )}
        {asked ? (
          <p className="dev-line" role="alertdialog" aria-label="Forget this device?">
            It needs a new code afterwards. Projects on it stay.
            <button className="secondary" onClick={() => { setAsked(false); setPicked(""); act({ forget: d.pair }, `${d.name} is forgotten.`); }}>Forget it</button>
            <button className="link" autoFocus onClick={() => setAsked(false)}>Keep</button>
          </p>
        ) : (
          name === null && (
            <p className="dev-line">
              {onOpen && here(d) && !runs && <button className="secondary" disabled={busy} onClick={() => onOpen(d)}>Open the project here</button>}
              {d.pair ? (
                <>
                  {paired.length > 1 && (
                    <>
                      <button className="copy" disabled={at <= 0} onClick={() => move(-1)}><ArrowLeft aria-hidden /> Earlier</button>
                      <button className="copy" disabled={at >= paired.length - 1} onClick={() => move(1)}>Later <ArrowRight aria-hidden /></button>
                    </>
                  )}
                  <button className="copy" onClick={() => setName(d.name)}><Pencil aria-hidden /> Rename</button>
                  <button className="link" onClick={() => setAsked(true)}>Forget</button>
                </>
              ) : (
                <span className="muted">Pair it with a code, and it works without the cable too.</span>
              )}
            </p>
          )
        )}
        {!here(d) && !asked && name === null && <p className="small muted">Open TUMR Mate on it: it finds this PC by itself in the same Wi-Fi, on a hotspot or over USB tethering.</p>}
        <p className="small" role="status">{note}</p>
      </div>
    </div>
  );
}
