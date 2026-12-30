// MATE-170: a project in a list: its own icon, or the first letter of its name.
import { useEffect, useState } from "react";
import { call } from "./api";
import { iconMark, projectName } from "./names";

export const firstLetter = (n: string) => (n.match(/[\p{L}\p{N}]/u)?.[0] ?? "T").toUpperCase();
const drawn = new Map<string, string>();

export function ProjectGlyph({ path }: { path: string }) {
  const mark = iconMark(path);
  const [, setDone] = useState(0);
  useEffect(() => {
    if (!mark || drawn.has(mark)) return;
    let here = true;
    call<{ png?: string | null }>("home.icon", { path })
      .then((v) => {
        if (v.png) drawn.set(mark, `data:image/png;base64,${v.png}`);
        if (here) setDone((n) => n + 1);
      })
      .catch(() => undefined);
    return () => { here = false; };
  }, [mark, path]);
  const src = drawn.get(mark);
  return <span className={`glyph${src ? " own" : ""}`} aria-hidden="true">{src ? <img src={src} alt="" /> : firstLetter(projectName(path))}</span>;
}
