// What makes the windows work without a mouse and with a screen reader, in one place: the keys of
// choices and menus, dialogs that hold the focus, and a page change that is said and followed.
import { useEffect, useRef, type KeyboardEvent, type ReactNode, type RefObject } from "react";

/** One stop for Tab in a group of choices: the chosen one, or the first while none is. */
export const stop = (checked: boolean, first: boolean, none: boolean): 0 | -1 => (checked || (none && first) ? 0 : -1);

const STEP: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

/**
 * Arrow keys, Home and End in a group (`onKeyDown` of its element). A radio or tab is chosen as the
 * focus reaches it, as Windows does; `walk` only moves, for choices that ask or save at once.
 */
export function moveInside(e: KeyboardEvent<HTMLElement>, how: "choose" | "walk" = "choose") {
  if (e.ctrlKey || e.altKey || e.metaKey || (e.target as HTMLElement).tagName === "INPUT") return;
  const all = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"], [role="tab"], [role="menuitem"], [role="menuitemradio"]')].filter((b) => !b.disabled);
  const at = all.indexOf((e.target as HTMLElement).closest("button") as HTMLButtonElement);
  if (at < 0) return;
  const by = STEP[e.key];
  const to = by ? all[(at + by + all.length) % all.length] : e.key === "Home" ? all[0] : e.key === "End" ? all[all.length - 1] : null;
  if (!to) return;
  e.preventDefault();
  to.focus();
  if (how === "choose") to.click();
}

/** A question over the page. The browser's own dialog keeps Tab inside, makes the page behind it
 *  unreachable, closes with Escape and gives the focus back to where it was. */
export function Modal({ title, className = "", onClose, children }: { title: string; className?: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const d = ref.current!;
    const from = document.activeElement as HTMLElement | null;
    if (!d.open) d.showModal();
    d.querySelector<HTMLElement>("[data-first]")?.focus();
    return () => {
      d.close();
      from?.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={`modal card ${className}`.trim()}
      aria-labelledby="modal-title"
      onCancel={(e) => { e.preventDefault(); close.current(); }}
      // the backdrop belongs to the dialog element itself
      onClick={(e) => { if (e.target === e.currentTarget) onClose(); }}
    >
      <div className="modal-in">
        <h3 id="modal-title">{title}</h3>
        {children}
      </div>
    </dialog>
  );
}

/** A list that opens under its button: the first entry gets the focus, Escape or a click elsewhere
 *  closes it, and the button has the focus again. */
export function usePopup(open: boolean, close: () => void): RefObject<HTMLSpanElement> {
  const ref = useRef<HTMLSpanElement>(null);
  const end = useRef(close);
  end.current = close;
  useEffect(() => {
    if (!open) return;
    const root = ref.current!;
    const button = root.querySelector<HTMLButtonElement>("button");
    const first = root.querySelector<HTMLButtonElement>('[aria-checked="true"]:not(:disabled), [role="menuitem"]:not(:disabled), [role="menuitemradio"]:not(:disabled)');
    // opened with a key: then it goes on with keys
    if (button?.matches(":focus-visible")) first?.focus();
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      end.current();
      button?.focus();
    };
    const away = (e: Event) => { if (!root.contains(e.target as Node)) end.current(); };
    root.addEventListener("keydown", key);
    document.addEventListener("pointerdown", away);
    document.addEventListener("focusin", away);
    return () => {
      root.removeEventListener("keydown", key);
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("focusin", away);
    };
  }, [open]);
  return ref;
}

/** The new page has the focus and its name is the window's title, so a screen reader says where one
 *  is and Tab goes on from the top of it. Not at the start, and not when a field took the focus. */
export function usePageFocus(page: RefObject<HTMLElement>, name: string, key: string) {
  const seen = useRef(key);
  useEffect(() => {
    document.title = `${name} - TUMR`;
    if (seen.current === key) return;
    seen.current = key;
    const el = page.current;
    if (el && !el.contains(document.activeElement)) el.focus({ preventScroll: true });
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
}
