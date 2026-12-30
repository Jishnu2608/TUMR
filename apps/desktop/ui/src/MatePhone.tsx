// MATE-082: TUMR Mate on a phone without a cable: a QR code with the address of its signed release.
// Nothing is shown before Mate has a release (`mate.release` then has no address).

import { useCallback, useEffect, useRef, useState } from "react";
import { call } from "./api";

export interface MateRelease {
  url: string;
  version: string;
  bytes: number;
  /** One string per row, `1` for a dark square. */
  rows: string[];
}

/** Whether TUMR Mate can be on a phone: it has a release, or this PC installed it from a file. */
export function useMateAtHand(): boolean {
  const [there, setThere] = useState(false);
  useEffect(() => {
    call<{ url?: string | null; at_hand?: boolean }>("mate.release", {})
      .then((r) => setThere(!!r?.url || !!r?.at_hand))
      .catch(() => undefined);
  }, []);
  return there;
}

/** Mate's release; `null` while it is asked for and when there is none. */
export function useMateRelease(): MateRelease | null {
  const [release, setRelease] = useState<MateRelease | null>(null);
  useEffect(() => {
    call<Partial<MateRelease>>("mate.release", {})
      .then((r) => setRelease(r?.url && r.rows ? (r as MateRelease) : null))
      .catch(() => undefined);
  }, []);
  return release;
}

/** Black on white in both themes, with the empty border a camera needs. */
function QrCode({ rows, label }: { rows: string[]; label: string }) {
  const n = rows.length + 8;
  const path = rows.flatMap((row, y) => [...row.matchAll(/1+/g)].map((run) => `M${run.index + 4} ${y + 4}h${run[0].length}v1h-${run[0].length}z`)).join("");
  return (
    <svg className="qr" viewBox={`0 0 ${n} ${n}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <rect width={n} height={n} fill="#fff" />
      <path d={path} fill="#000" />
    </svg>
  );
}

/** Code 1, "Install TUMR Mate", with its cable alternative. */
export function InstallMate({ release }: { release: MateRelease }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="mate-code">
      <QrCode rows={release.rows} label="QR code: install TUMR Mate" />
      <p className="small">Scan with the phone's camera. Android asks to allow installs from your browser.</p>
      <p className="small muted">
        Version {release.version}, {Math.round(release.bytes / 1_000_000)} MB.{" "}
        <button
          type="button"
          className="link"
          onClick={() => navigator.clipboard.writeText(release.url).then(() => setCopied(true)).catch(() => undefined)}
        >
          {copied ? "Address copied" : "Copy the address"}
        </button>
      </p>
    </div>
  );
}

interface Phone {
  id: string;
  name: string;
  connected: boolean;
}
interface Wifi {
  on: boolean;
  phones: Phone[];
  code_seconds: number | null;
  paired: number;
  last: string;
  /** Windows Firewall keeps phones out of a network this PC is in now. */
  blocked?: boolean;
}
interface Offer {
  rows: string[];
  digits: string;
}

/**
 * MATE-101, code 2: "Connect to this PC". The code is a key, so it shows only after a click, and it
 * stops working when this card goes away.
 */
export function ConnectPhone({ onPhones, list = true }: { onPhones?: (names: string[]) => void; /** the paired phones stand elsewhere on the page */ list?: boolean }) {
  const [wifi, setWifi] = useState<Wifi | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [asked, setAsked] = useState("");
  const before = useRef(0);
  const shown = useRef(false);
  const look = useCallback(async (params: object = {}) => {
    const w = await call<Wifi>("mate.wifi", params);
    setWifi(w);
    return w;
  }, []);
  // a paired phone has TUMR Mate already: the step before this one says so
  const names = wifi?.phones.map((p) => p.name).join("\n") ?? "";
  useEffect(() => onPhones?.(names ? names.split("\n") : []), [names]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    look().catch(() => undefined);
    return () => {
      if (shown.current) call("mate.wifi", { hide_code: true }).catch(() => undefined);
    };
  }, [look]);
  useEffect(() => {
    const id = window.setInterval(async () => {
      try {
        const w = await look();
        if (!shown.current) return;
        if (w.paired > before.current) {
          setNote(`Paired: ${w.last}`);
        } else if (w.code_seconds === null) {
          setNote("Code expired. Show a new one.");
        } else return;
        shown.current = false;
        setOffer(null);
      } catch {
        /* TUMR is starting again: next tick */
      }
    }, offer ? 1000 : 5000);
    return () => window.clearInterval(id);
  }, [look, offer]);
  const act = async (what: () => Promise<unknown>) => {
    setBusy(true);
    setNote("");
    try {
      await what();
    } catch (e) {
      setNote(String(e));
    }
    setBusy(false);
  };
  const show = () =>
    act(async () => {
      before.current = (await look()).paired;
      const o = await call<Offer>("mate.pair", {});
      shown.current = true;
      setOffer(o);
    });
  return (
    <div className="mate-code">
      <p className="small">Both in one network: the same Wi-Fi, your phone's hotspot, or USB tethering. Open the code in TUMR Mate. It works once, for 5 minutes, and TUMR Mate finds this PC again in other networks.</p>
      {wifi?.blocked && !wifi.phones.some((p) => p.connected) && (
        <div className="note" role="status">
          <strong>Windows Firewall may keep your phone out.</strong>
          <p>TUMR needs a rule for the local network. Only a phone you have paired gets an answer, and nothing from the internet.</p>
          <button type="button" className="secondary" disabled={busy} onClick={() => act(async () => {
            const r = await call<{ status: string; message: string }>("admin.run", { action: "allow-phones" });
            setNote(r.status === "done" || r.status === "already-on" ? "Your phone may connect now." : r.message);
            await look();
          })}>Allow it (Windows asks)</button>
        </div>
      )}
      {offer ? (
        <>
          <QrCode rows={offer.rows} label="QR code: connect TUMR Mate to this PC" />
          <p className="small">
            Your phone shows the number <strong className="mate-digits">{offer.digits}</strong>
          </p>
          <p className="small muted" role="status">Waiting for the phone…</p>
        </>
      ) : (
        <button type="button" className="secondary" disabled={busy} onClick={show}>Show code</button>
      )}
      <p className="small" role="status">{note}</p>
      {list && wifi?.phones.map((p) => (
        <div key={p.id} className="mate-line">
          <span className="small">
            <strong>{p.name}</strong> <span className="muted">{p.connected ? "connected" : "not here now"}</span>
          </span>
          {asked === p.id ? (
            <>
              <button type="button" className="secondary" disabled={busy} onClick={() => act(async () => { await look({ forget: p.id }); setAsked(""); })}>Forget it</button>
              <button type="button" className="link" onClick={() => setAsked("")}>Keep</button>
            </>
          ) : (
            <button type="button" className="link" onClick={() => setAsked(p.id)}>Forget this phone</button>
          )}
        </div>
      ))}
    </div>
  );
}

/** The setup's last step: "Work without the cable", which nobody has to do. */
export function ConnectCard() {
  const there = useMateAtHand();
  const [open, setOpen] = useState(true);
  if (!there || !open) return null;
  return (
    <div className="card">
      <h3>Work without the cable</h3>
      <ConnectPhone />
      <button type="button" className="link" onClick={() => setOpen(false)}>Not now</button>
    </div>
  );
}
