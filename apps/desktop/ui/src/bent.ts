/** The pose of a bent foldable's two halves, in degrees each half is turned from flat. */
export type Pose = { kind: "book" | "flip"; a: number; b: number };

/** `perspective` of `.pv-phone.bent` in styles.css. */
export const PERSPECTIVE = 3600;
/** `perspective-origin` of `.pv-phone.bent.flip`: this share of the height above the phone. */
const FLIP_EYE = 0.3;

/**
 * TB-136: how far a bent phone of `w` × `h` (flat, bezel included) reaches from its centre on the
 * screen. The halves turn toward the viewer, so the perspective draws their free edges larger than
 * the flat phone.
 */
export function bentReach(w: number, h: number, pose: Pose): { x: number; y: number } {
  const reach = { x: 0, y: 0 };
  for (const [turn, side] of [[pose.a, -1], [pose.b, 1]] as const) {
    const t = (turn * Math.PI) / 180;
    const half = (pose.kind === "book" ? w : h) / 2;
    const near = PERSPECTIVE / (PERSPECTIVE - half * Math.sin(t));
    const edge = side * half * Math.cos(t);
    if (pose.kind === "book") {
      reach.x = Math.max(reach.x, Math.abs(edge) * near);
      reach.y = Math.max(reach.y, (h / 2) * near);
    } else {
      const eye = -h / 2 - FLIP_EYE * h;
      reach.x = Math.max(reach.x, (w / 2) * near);
      reach.y = Math.max(reach.y, Math.abs(eye + (edge - eye) * near));
    }
  }
  return reach;
}

/** How much smaller (0 to 1) the bent phone is drawn, so that it stays in the room the flat one has. */
export function bentScale(w: number, h: number, room: { w: number; h: number }, pose: Pose | null): number {
  if (!pose) return 1;
  const r = bentReach(w, h, pose);
  return Math.min(1, room.w / 2 / r.x, room.h / 2 / r.y);
}
