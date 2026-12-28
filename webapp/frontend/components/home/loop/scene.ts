import { ease, gsap } from "@/design-system/motion";
import type { Lane } from "./LoopStage";
import { sceneEnd, starts, type Tone } from "./loop-data";

const colour: Record<Tone, string> = { signal: "var(--signal-light)", coral: "var(--coral)", sage: "var(--sage)" };
/** The same tones for small text on the dark ground (WCAG AA). */
const textColour: Record<Tone, string> = { signal: "var(--band-accent)", coral: "var(--band-coral)", sage: "var(--band-sage)" };

/** Once, when the section comes up: the lines draw themselves, the ring turns in, the logo builds up. */
export function playIntro(root: HTMLElement) {
  const q = (n: string) => gsap.utils.toArray<HTMLElement>(`[data-l="${n}"]`, root);
  const wires = gsap.utils.toArray<SVGPathElement>(".loop-wire", root);
  return gsap
    .timeline({ defaults: { ease: ease.enter } })
    .fromTo(wires, { strokeDasharray: "1 1", strokeDashoffset: 1 }, { strokeDashoffset: 0, duration: 0.9, ease: ease.change, stagger: 0.14, clearProps: "strokeDasharray,strokeDashoffset" }, 0)
    .fromTo(q("ring-base"), { rotation: -150, scale: 0.55, opacity: 0, transformOrigin: "50% 50%" }, { rotation: 0, scale: 1, opacity: 1, duration: 1.1 }, 0)
    .fromTo(gsap.utils.toArray(".loop-logo > path, .loop-logo rect", root), { scale: 0, transformOrigin: "50% 50%" }, { scale: 1, duration: 0.5, ease: "back.out(2.2)", stagger: 0.06 }, 0.25)
    .fromTo(q("logo-letter"), { yPercent: 60, opacity: 0 }, { yPercent: 0, opacity: 1, duration: 0.5, stagger: 0.07 }, 0.45);
}

/**
 * The run as one paused timeline. The page arrives in the end state, so the first block puts the
 * scene to its beginning; after that only `to` tweens, which makes every moment reachable by
 * moving the playhead in either direction. The caller's GSAP context reverts all of it.
 */
export function buildScene(root: HTMLElement): gsap.core.Timeline {
  const q = (...names: string[]) => names.flatMap((n) => gsap.utils.toArray<HTMLElement>(`[data-l="${n}"]`, root));
  const [change, build, crash, report, fix, rebuild, ready, stop] = starts;
  const words = (["save", "install", "observe", "report"] as Lane[]).flatMap((l) => [`word1-${l}`, `word2-${l}`]);

  gsap.set(q("work2", "report", "diff2", "say-done", "say-back", "say-wait", "say-stop", "st-build", "st-crash", "st-ready", "round2", "ring-coral", "shot-error", "shot-fixed", "glow-coral", "glow-sage", "dev-install", "dev-crash", "dev-ready", ...words), { autoAlpha: 0 });
  gsap.set(q("work1", "say-write", "st-watch", "round1", "ring-signal", "ring-sage", "shot-before", "dev-before"), { autoAlpha: 1 });
  gsap.set(q("mask-signal", "mask-sage"), { strokeDashoffset: 1 });
  const diff1 = root.querySelectorAll('[data-l="work1"] [data-diff]');
  const diff2 = root.querySelectorAll('[data-l="diff2"] [data-diff]');
  gsap.set([diff1, diff2], { clipPath: "inset(0 100% 0 0)" });
  for (const l of ["save", "install", "observe", "report"]) gsap.set(q(`lit-${l}`, `comet-${l}`), { autoAlpha: 0 });

  gsap.set(q("shot-error"), { clipPath: "inset(0 0 100% 0)" });
  gsap.set(q("shot-fixed"), { clipPath: "circle(0% at 50% 27%)" });

  const pixels = q("logo-px");
  gsap.set(pixels, { x: 0, y: 0, rotation: 0, opacity: 1, fill: "var(--band-ink)", transformOrigin: "50% 50%" });

  const tl = gsap.timeline({ paused: true, defaults: { duration: 0.3, ease: ease.enter } });

  /** The logo's pixels run while TUMR works. */
  const shimmer = (at: number, times: number) =>
    tl.to(pixels, { keyframes: { opacity: [1, 0.15, 1], fill: ["var(--band-ink)", "var(--signal-light)", "var(--band-ink)"] }, duration: 0.55, ease: "none", stagger: { each: 0.09, repeat: times } }, at);

  /** One text or picture takes the place of another. */
  const swap = (from: string, to: string, at: number) => tl.to(q(from), { autoAlpha: 0, duration: 0.2 }, at).to(q(to), { autoAlpha: 1 }, at + 0.12);

  /** Something travels along a stretch: the path lights behind it, its name shows, then it rests. */
  const send = (lane: Lane, round: 1 | 2, tone: Tone, at: number, time = 0.9) => {
    const [lit, comet, word] = [q(`lit-${lane}`), q(`comet-${lane}`), q(`word${round}-${lane}`)];
    tl.set([lit, comet], { stroke: colour[tone], autoAlpha: 1, strokeDashoffset: 1 }, at)
      .set(lit, { strokeDasharray: "1 1" }, at)
      .set(comet, { strokeDasharray: "0.001 2", strokeDashoffset: 0 }, at)
      .set(word, { fill: textColour[tone] }, at)
      .to(lit, { strokeDashoffset: 0, duration: time, ease: ease.change }, at)
      .to(comet, { strokeDashoffset: -1, duration: time, ease: ease.change }, at)
      .to(word, { autoAlpha: 1, duration: 0.25 }, at + time * 0.2)
      .to(comet, { autoAlpha: 0, duration: 0.2 }, at + time);
  };
  const dim = (lane: Lane, round: 1 | 2, at: number) => tl.to(q(`lit-${lane}`, `word${round}-${lane}`), { autoAlpha: 0, duration: 0.35 }, at);

  // 1 change: the edit writes itself, line by line
  tl.to(diff1, { clipPath: "inset(0 0% 0 0)", duration: 0.5, stagger: 0.38, ease: ease.change }, change + 0.5);
  swap("say-write", "say-done", change + 2.6);

  // 2 build: the file travels to TUMR, the ring fills, the app travels on
  send("save", 1, "signal", build);
  swap("st-watch", "st-build", build + 0.8);
  tl.to(q("mask-signal"), { strokeDashoffset: 0, duration: 1.4, ease: "none" }, build + 0.9);
  send("install", 1, "signal", build + 2.2);
  swap("dev-before", "dev-install", build + 2.9);
  tl.to(q("shot-before"), { autoAlpha: 0.3 }, build + 2.9); // the new version takes its place

  shimmer(build + 0.9, 3);

  // 3 error: the app tears, the error screen is what remains
  tl.set(q("shot-error"), { autoAlpha: 1 }, crash + 0.15)
    .to(q("shot-error"), { clipPath: "inset(0 0 0% 0)", duration: 0.32, ease: "steps(6)" }, crash + 0.15)
    .to(q("shot-before"), { autoAlpha: 0, duration: 0.05 }, crash + 0.5)
    .to(q("glow-coral"), { autoAlpha: 1, duration: 0.18 }, crash + 0.3)
    .to(q("phone"), { keyframes: { x: [0, -5, 4, -2, 0] }, duration: 0.4, ease: "none" }, crash + 0.3);
  swap("dev-install", "dev-crash", crash + 0.35);
  dim("save", 1, crash);
  dim("install", 1, crash);
  send("observe", 1, "coral", crash + 1.1);
  tl.to(q("ring-signal"), { autoAlpha: 0 }, crash + 1.95).to(q("ring-coral"), { autoAlpha: 1 }, crash + 1.95);
  swap("st-build", "st-crash", crash + 1.95);
  // the logo loses its pixels
  tl.set(pixels, { fill: "var(--coral)" }, crash + 1.95)
    .to(pixels, { y: (i: number) => 70 + i * 9, x: (i: number) => 14 + i * 7, rotation: (i: number) => 90 + i * 55, duration: 0.6, ease: "power2.in", stagger: 0.05 }, crash + 1.97)
    .to(pixels, { opacity: 0.55, duration: 0.3 }, crash + 2.5);

  // 4 report: the crash goes back to the agent, which wanted to stop
  send("report", 1, "coral", report + 0.1);
  tl.to(q("work1"), { autoAlpha: 0, duration: 0.25 }, report + 0.95)
    .set(q("work2"), { autoAlpha: 1 }, report + 1.15)
    .fromTo(q("report"), { x: 28, autoAlpha: 0 }, { x: 0, autoAlpha: 1, duration: 0.45, immediateRender: false }, report + 1.15);
  swap("say-done", "say-back", report + 1.1);

  // 5 fix: one line out, one line in
  dim("observe", 1, fix);
  dim("report", 1, fix);
  tl.to(q("diff2"), { autoAlpha: 1 }, fix + 0.3).to(diff2, { clipPath: "inset(0 0% 0 0)", duration: 0.5, stagger: 0.45, ease: ease.change }, fix + 0.5);
  swap("say-back", "say-write", fix + 0.3);

  // 6 rebuild: the same path, second round
  swap("round1", "round2", rebuild);
  swap("say-write", "say-wait", rebuild + 0.2);
  send("save", 2, "signal", rebuild, 0.7);
  tl.to(q("ring-coral"), { autoAlpha: 0 }, rebuild + 0.55)
    .set(q("mask-signal"), { strokeDashoffset: 1 }, rebuild + 0.6)
    .set(q("ring-signal"), { autoAlpha: 1 }, rebuild + 0.62);
  swap("st-crash", "st-build", rebuild + 0.6);
  tl.to(q("mask-signal"), { strokeDashoffset: 0, duration: 1.2, ease: "none" }, rebuild + 0.65)
    .to(q("glow-coral"), { autoAlpha: 0 }, rebuild + 1.9);
  send("install", 2, "signal", rebuild + 1.9, 0.8);
  // they find their places again, one after the other
  tl.to(pixels, { x: 0, y: 0, rotation: 0, opacity: 1, duration: 0.5, ease: "back.out(1.8)", stagger: 0.09 }, rebuild + 0.7).to(pixels, { fill: "var(--band-ink)", duration: 0.2, stagger: 0.09 }, rebuild + 1);
  shimmer(rebuild + 1.75, 1);
  swap("dev-crash", "dev-install", rebuild + 2.3);
  tl.to(q("shot-error"), { autoAlpha: 0.3 }, rebuild + 2.3);

  // 7 ready: the new cloth spreads from the chair, as in the scene above
  tl.set(q("shot-fixed"), { autoAlpha: 1 }, ready + 0.1)
    .to(q("shot-fixed"), { clipPath: "circle(105% at 50% 27%)", duration: 0.85, ease: "power2.inOut" }, ready + 0.1)
    .to(q("shot-error"), { autoAlpha: 0, duration: 0.1 }, ready + 0.95)
    .to(q("glow-sage"), { autoAlpha: 1 }, ready + 0.4);
  swap("dev-install", "dev-ready", ready + 0.4);
  dim("save", 2, ready);
  dim("install", 2, ready);
  send("observe", 2, "sage", ready + 0.8, 0.8);
  tl.to(q("mask-sage"), { strokeDashoffset: 0, duration: 0.7, ease: ease.change }, ready + 1.5).to(q("ring-signal"), { autoAlpha: 0, duration: 0.5 }, ready + 1.7);
  swap("st-build", "st-ready", ready + 1.6);
  tl.to(pixels, { keyframes: { y: [0, -9, 0], fill: ["var(--band-ink)", "var(--sage)", "var(--band-ink)"] }, duration: 0.5, ease: "none", stagger: 0.07 }, ready + 1.6);

  // 8 stop: nothing is open, the agent may finish; the whole path rests in sage
  send("report", 2, "sage", stop + 0.1, 0.8);
  tl.to(q("report"), { opacity: 0.7 }, stop + 0.8);
  swap("say-wait", "say-stop", stop + 0.8);
  for (const lane of ["save", "install"] as Lane[]) {
    tl.set(q(`lit-${lane}`), { stroke: colour.sage }, stop + 1).to(q(`lit-${lane}`), { autoAlpha: 1, duration: 0.5 }, stop + 1.05);
  }
  tl.set({}, {}, sceneEnd);
  return tl;
}
