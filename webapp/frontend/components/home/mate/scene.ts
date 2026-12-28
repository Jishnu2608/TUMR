import { ease, gsap } from "@/design-system/motion";
import { chair, filmEnd, marks, OPENS, projects, row } from "./mate-data";
import { pointOn, type Flight, type PixelState } from "./pixels";

export type Layout = {
  /** each project's way, in the stage's pixels */ flights: Flight[];
  /** how far the phone moves aside for the editor */ aside: number;
};

/** How far the new cloth has spread over the screen; 105 covers its farthest corner. */
const spread = (r: number) => `circle(${r}% at ${chair.x * 100}% ${chair.y * 100}%)`;
const opening = `inset(${row.top(OPENS) * 100}% ${row.right * 100}% ${(1 - row.top(OPENS) - row.height) * 100}% ${row.left * 100}% round 12px)`;

/**
 * The film as one paused timeline: scan, projects, save. On a wide page the scrollbar moves its
 * playhead, on a phone it plays by itself. The markup is the end state, so the first block puts
 * everything to its beginning; the caller's GSAP context reverts it. `film`: the scene goes on into
 * the agent section, so the editor leaves at the end.
 */
export function buildFilm(root: HTMLElement, px: PixelState, at: Layout, film: boolean) {
  const q = (...names: string[]) => names.flatMap((m) => gsap.utils.toArray<HTMLElement>(`[data-m="${m}"]`, root));
  const cards = q("card");
  const rows = q("row");
  const [, open, save] = marks;

  gsap.set(q("reticle", "paired", "editor", "wire", "comet", "tap", "ripple", "glow", "saved", "list", "foot"), { autoAlpha: 0 });
  gsap.set(q("phone"), { autoAlpha: 0, scale: 0.92, x: 0 });
  gsap.set(rows, { autoAlpha: 0, scale: 0.86, y: 14, transformOrigin: (i: number) => `50% ${(row.top(i) + row.height / 2) * 100}%` });
  gsap.set(cards, { autoAlpha: 0, scale: 0.5, x: (i: number) => (at.flights[i].to.x - at.flights[i].from.x) * 0.5, y: (i: number) => (at.flights[i].to.y - at.flights[i].from.y) * 0.3 });
  gsap.set(q("app"), { clipPath: opening, autoAlpha: 0 });
  gsap.set(q("next"), { clipPath: spread(0) });
  gsap.set(q("digit"), { yPercent: 0 });
  gsap.set(q("swatch"), { backgroundColor: "#d9775a" });

  const tl = gsap.timeline({ paused: true, defaults: { duration: 0.4, ease: ease.enter } });

  // 1 scan: the viewfinder closes in, the line reads the code, the code becomes the logo
  tl.fromTo(q("reticle"), { autoAlpha: 0, scale: 1.35 }, { autoAlpha: 1, scale: 1, duration: 0.45 }, 0)
    .to(px, { scan: 1, duration: 1, ease: "power1.inOut" }, 0.4)
    .to(q("reticle"), { scale: 0.94, duration: 0.12, ease: "power2.in" }, 1.38)
    .to(q("reticle"), { scale: 1, duration: 0.3, ease: "back.out(3)" }, 1.5)
    .fromTo(q("paired"), { autoAlpha: 0, y: 16, scale: 0.8 }, { autoAlpha: 1, y: 0, scale: 1, ease: "back.out(2.2)" }, 1.45)
    .to(q("reticle"), { autoAlpha: 0, scale: 1.25, duration: 0.35, ease: "power2.in" }, 1.95)
    .to(px, { logo: 1, duration: 1, ease: "none" }, 1.95)
    .to(q("paired"), { autoAlpha: 0, y: -14, duration: 0.25 }, 2.35)
    .to(px, { phone: 1, duration: 0.9, ease: "none" }, 3.05)
    .to(q("phone"), { autoAlpha: 1, scale: 1, duration: 0.5, ease: "back.out(1.6)" }, 3.65)
    .to(px, { gone: 1, duration: 0.4, ease: "none" }, 3.8)
    .to(q("list"), { autoAlpha: 1 }, 3.8);

  // 2 projects: seven running apps gather around the phone and fly in, each becomes its row
  tl.to(cards, { autoAlpha: 1, scale: 1, x: 0, y: 0, duration: 0.55, ease: "back.out(1.7)", stagger: 0.06 }, open + 0.45);
  projects.forEach((_, i) => {
    const t = open + 1.45 + i * 0.24;
    const f = at.flights[i];
    const way = { t: 0 };
    const trail = { t: 0 };
    tl.to(way, {
      t: 1,
      duration: 0.62,
      ease: "power2.in",
      onUpdate: () => {
        const p = pointOn(f, way.t);
        gsap.set(cards[i], { x: p.x - f.from.x, y: p.y - f.from.y, scale: 1 - way.t * 0.78, rotation: (i % 2 ? 1 : -1) * way.t * 22, autoAlpha: way.t > 0.98 ? 0 : 1 });
      },
    }, t)
      .to(trail, { t: 1.5, duration: 0.93, ease: "power1.in", onUpdate: () => void (px.flights[i] = trail.t) }, t)
      .to(rows[i], { autoAlpha: 1, scale: 1, y: 0, duration: 0.45, ease: "back.out(2)" }, t + 0.56)
      .to(q("phone"), { keyframes: { x: [0, i % 2 ? -5 : 5, 0] }, duration: 0.24, ease: "none" }, t + 0.58);
  });
  tl.to(q("foot"), { autoAlpha: 1 }, open + 3.4);

  // a tap: the row grows into the running app
  const tap = open + 3.65;
  tl.fromTo(q("tap"), { autoAlpha: 0, scale: 2 }, { autoAlpha: 1, scale: 1, duration: 0.3 }, tap)
    .to(q("tap"), { scale: 0.7, duration: 0.1 }, tap + 0.32)
    .fromTo(q("ripple"), { autoAlpha: 0.8, scale: 0.3 }, { autoAlpha: 0, scale: 3.4, duration: 0.55, immediateRender: false }, tap + 0.4)
    .to(q("tap"), { autoAlpha: 0, scale: 1.3, duration: 0.2 }, tap + 0.45)
    .to(q("app"), { autoAlpha: 1, duration: 0.12 }, tap + 0.42)
    .to(q("app"), { clipPath: "inset(0% 0% 0% 0% round 0px)", duration: 0.5, ease: ease.change }, tap + 0.46);

  // 3 save: one digit rolls, the change runs to the phone, the new cloth spreads from the chair
  tl.to(q("phone"), { x: at.aside, duration: 0.7, ease: ease.change }, save)
    .fromTo(q("editor"), { autoAlpha: 0, x: -70, rotationY: 14 }, { autoAlpha: 1, x: 0, rotationY: 0, duration: 0.65 }, save + 0.15)
    .fromTo(q("line"), { clipPath: "inset(0 100% 0 0)" }, { clipPath: "inset(0 0% 0 0)", duration: 0.35, stagger: 0.07, ease: ease.change }, save + 0.3)
    .to(q("wire"), { autoAlpha: 1, duration: 0.3 }, save + 0.6)
    .to(q("digit"), { yPercent: -50, duration: 0.55, ease: "back.inOut(1.6)" }, save + 0.95)
    .to(q("swatch"), { backgroundColor: "#7d9365", duration: 0.3 }, save + 1.3)
    .to(q("press"), { y: 4, duration: 0.09, stagger: 0.06, ease: "power2.in" }, save + 1.6)
    .to(q("press"), { y: 0, duration: 0.25, stagger: 0.04, ease: "back.out(3)" }, save + 1.78)
    .set(q("comet"), { strokeDashoffset: 0, autoAlpha: 1 }, save + 1.75)
    .to(q("comet"), { strokeDashoffset: -1, duration: 0.5, ease: "power1.in" }, save + 1.75)
    .to(q("comet"), { autoAlpha: 0, duration: 0.1 }, save + 2.22)
    .fromTo(px, { burst: 0 }, { burst: 1, duration: 0.75, ease: "none", immediateRender: false }, save + 2.2)
    .to(q("phone"), { keyframes: { scale: [1, 1.035, 1] }, duration: 0.45, ease: "none" }, save + 2.2)
    .to(q("glow"), { autoAlpha: 1, duration: 0.3 }, save + 2.2)
    .to(q("next"), { clipPath: spread(105), duration: 0.85, ease: "power2.inOut" }, save + 2.2)
    .fromTo(q("saved"), { autoAlpha: 0, y: 10 }, { autoAlpha: 1, y: 0 }, save + 2.5);

  if (film) {
    tl.to(q("editor", "wire"), { autoAlpha: 0, x: -60, duration: 0.45, ease: "power2.in" }, filmEnd - 0.65).to(q("glow"), { autoAlpha: 0, duration: 0.3 }, filmEnd - 0.35);
  }
  tl.set({}, {}, filmEnd);
  return tl;
}
