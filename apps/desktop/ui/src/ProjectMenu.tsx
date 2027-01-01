// What a right-click on a project of Home offers (owner, 2027-01-01): take it off Home, or delete it.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Copy, FolderOpen, Pencil, Pin, PinOff, Play, Trash2, X } from "lucide-react";
import { Modal, moveInside } from "./a11y";
import { call, openFolder } from "./api";
import { projectName } from "./names";

export interface At { path: string; x: number; y: number }

export function ProjectMenu({ at, exists, live, busy, named, pinned, full, onClose, onRun, onRename, onPin, onRemove, onDelete, onSaid }: { at: At; exists: boolean; live: boolean; busy: boolean; named: boolean; pinned: boolean; full: boolean; onClose: () => void; onRun: () => void; onRename: () => void; onPin: () => void; onRemove: () => void; onDelete: () => void; onSaid: (text: string) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: at.x, top: at.y });
  const close = useRef(onClose);
  close.current = onClose;
  const from = useRef<HTMLElement | null>(null);
  // never over the edge of the window
  useLayoutEffect(() => {
    const m = ref.current!.getBoundingClientRect();
    setPlace({ left: Math.max(8, Math.min(at.x, window.innerWidth - m.width - 8)), top: Math.max(8, at.y + m.height > window.innerHeight - 8 ? at.y - m.height : at.y) });
  }, [at]);
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    if (before && !ref.current!.contains(before)) from.current = before;
    ref.current!.querySelector<HTMLElement>("button:not(:disabled)")?.focus({ preventScroll: true });
    const end = () => close.current();
    const away = (e: Event) => { if (!ref.current?.contains(e.target as Node)) end(); };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" && e.key !== "Tab") return;
      e.preventDefault();
      e.stopPropagation();
      end();
      from.current?.focus({ preventScroll: true });
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", key, true);
    window.addEventListener("blur", end);
    window.addEventListener("resize", end);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", end);
      window.removeEventListener("resize", end);
    };
  }, [at]);
  const does = (what: () => void) => () => { onClose(); what(); };
  const stopFirst = live ? "It runs now. Stop it first." : undefined;
  return (
    <div className="project-menu" role="menu" aria-label={projectName(at.path)} ref={ref} style={place} onKeyDown={(e) => moveInside(e, "walk")} onContextMenu={(e) => e.preventDefault()}>
      <button role="menuitem" disabled={!exists || busy} onClick={does(onRun)}><Play aria-hidden /> {live ? "Run again" : "Run"}</button>
      <button role="menuitem" disabled={!named} onClick={does(onRename)}><Pencil aria-hidden /> Rename</button>
      <button role="menuitem" disabled={!pinned && full} onClick={does(onPin)}>{pinned ? <><PinOff aria-hidden /> Unpin</> : <><Pin aria-hidden /> Pin</>}</button>
      <hr />
      <button role="menuitem" disabled={!exists} onClick={does(() => openFolder(at.path).catch((e) => onSaid(String(e))))}><FolderOpen aria-hidden /> Open folder</button>
      <button role="menuitem" onClick={does(() => navigator.clipboard.writeText(at.path).then(() => onSaid("Path copied."), (e) => onSaid(String(e))))}><Copy aria-hidden /> Copy path</button>
      <hr />
      <button role="menuitem" disabled={live || busy} title={stopFirst ?? "Its folder stays on your PC"} onClick={does(onRemove)}><X aria-hidden /> Remove from Home</button>
      {exists && <button role="menuitem" className="danger" disabled={live || busy} title={stopFirst ?? "Its folder goes to the Recycle Bin"} onClick={does(onDelete)}><Trash2 aria-hidden /> Delete project…</button>}
    </div>
  );
}

/** The question before a whole project goes. */
export function DeleteProject({ path, onClose, onGone, onRemove }: { path: string; onClose: () => void; onGone: () => void; onRemove: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const go = async () => {
    setBusy(true);
    setError("");
    try {
      await call("home.delete", { path, confirm: true });
      onGone();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Modal title={`Delete ${projectName(path)}?`} className="delete-project" onClose={() => !busy && onClose()}>
      <p>The whole folder with your code goes to the Windows Recycle Bin. Until you empty it, you can bring the project back from there.</p>
      <p className="folder-line"><code>{path}</code></p>
      {error && <p className="warn" role="alert">{error}</p>}
      <div className="row">
        <button className="link" disabled={busy} onClick={onRemove}>Only remove it from Home</button>
        <span>
          <button className="secondary" data-first disabled={busy} onClick={onClose}>Keep it</button>{" "}
          <button className="secondary danger" disabled={busy} onClick={go}>{busy ? "Deleting…" : "Delete project"}</button>
        </span>
      </div>
    </Modal>
  );
}
