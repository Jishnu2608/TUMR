"use client";

import { useSyncExternalStore } from "react";

/**
 * MATE-101: the QR code of a PC opens `/pair/#h=…&p=…&k=…&f=…&n=…`. What stands after `#` never
 * leaves the phone: browsers do not send it. The button hands it to TUMR Mate, which asks the person.
 */
const WANTED = ["h", "p", "k", "f"];

function mateLink(hash: string): string | null {
  const given = new URLSearchParams(hash.replace(/^#/, ""));
  if (WANTED.some((k) => !given.get(k))) return null;
  const parts = [...WANTED, "n"].filter((k) => given.get(k)).map((k) => `${k}=${encodeURIComponent(given.get(k)!)}`);
  return `tumrmate://pair?${parts.join("&")}`;
}

function follow(changed: () => void) {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
}

export function PairPhone() {
  const hash = useSyncExternalStore(follow, () => window.location.hash, () => "");
  const link = mateLink(hash);
  return (
    <div className="prose max-w-[var(--reading-max)]">
      {link ? (
        <>
          <p>
            <a className="btn btn-primary" href={link}>
              Connect
            </a>
          </p>
          <p>TUMR Mate opens and shows the name of your PC and a number. The same number stands on your PC.</p>
        </>
      ) : (
        <p>
          On your PC, press <strong>Phone</strong> in TUMR&apos;s preview window, or run <code>tumr mate pair</code> in a terminal. Then scan the
          code with this phone&apos;s camera.
        </p>
      )}
      <p>The code works once, for five minutes. It stays on this phone: this page sends nothing to anybody.</p>
    </div>
  );
}
