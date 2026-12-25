// MATE-082: TUMR Mate on a phone without a cable: a QR code with the address of its signed release.
// Nothing is shown before Mate has a release (`mate.release` then has no address).

import { useEffect, useState } from "react";
import { call } from "./api";

export interface MateRelease {
  url: string;
  version: string;
  bytes: number;
  /** One string per row, `1` for a dark square. */
  rows: string[];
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
      <h3>Install TUMR Mate</h3>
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
      <p className="small muted">Or plug the phone in: TUMR installs it over USB.</p>
    </div>
  );
}
