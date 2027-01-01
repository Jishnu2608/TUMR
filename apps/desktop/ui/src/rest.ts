/**
 * TB-159: whether somebody is at this window. What only decorates moves then, and rests otherwise:
 * TUMR stays open all day beside an editor, and a picture that nobody looks at cost 6 % of the PC.
 */
import { useSyncExternalStore } from "react";

/** So long after the last move of the mouse or press of a key the window still counts as looked at. */
export const REST_AFTER_MS = 30_000;

/** The rule by itself, for the test. */
export const awakeAt = (now: number, touched: number, visible: boolean, front: boolean) => visible && front && now - touched < REST_AFTER_MS;

let touched = Date.now();
let awake = true;
let timer = 0;
const told = new Set<() => void>();

function look() {
  window.clearTimeout(timer);
  const now = awakeAt(Date.now(), touched, !document.hidden, document.hasFocus());
  if (now) timer = window.setTimeout(look, touched + REST_AFTER_MS - Date.now() + 20);
  if (now === awake) return;
  awake = now;
  told.forEach((f) => f());
}
function touch() {
  touched = Date.now();
  // the timer that runs already finds the later time by itself
  if (!awake) look();
}

if (typeof window !== "undefined") {
  for (const e of ["pointermove", "pointerdown", "keydown", "wheel", "focus"]) window.addEventListener(e, touch, { passive: true, capture: true });
  window.addEventListener("blur", look);
  document.addEventListener("visibilitychange", look);
  look();
}

export const isAwake = () => awake;
export function onAwake(f: () => void): () => void {
  told.add(f);
  return () => void told.delete(f);
}
export const useAwake = () => useSyncExternalStore(onAwake, isAwake);
