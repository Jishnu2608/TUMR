"use client";

import { useRef, useState, type CSSProperties } from "react";
import Link from "next/link";
import { Check, RotateCcw } from "lucide-react";
import { gsap, refreshPriority, registerGsap, useGSAP } from "@/design-system/motion";
import { MateWordmark } from "@/components/site/Wordmark";
import { chair, filmEnd, marks, OPENS, projects, row, steps } from "./mate-data";
import { createPixels, type Flight } from "./pixels";
import { buildFilm } from "./scene";

/**
 * TUMR Mate as one film in three steps: scan, open, save. From 1024 px the scene stays in place and
 * the scrollbar moves it; its phone then flies to the exact place of the phone in the agent section
 * below, so both read as one story. On smaller screens it plays by itself when it comes into view.
 * The markup is the end state: that is what reduced motion and a page without script show.
 */
export function MateFilm() {
  const root = useRef<HTMLDivElement>(null);
  const film = useRef<gsap.core.Timeline | null>(null);
  const [plays, setPlays] = useState(false);

  useGSAP(
    () => {
      const { ScrollTrigger } = registerGsap();
      const el = root.current!;
      const one = <T extends Element = HTMLElement>(s: string) => el.querySelector<T>(s)!;
      const [track, pin, stage, fly, tilt, canvas] = ["track", "pin", "stage", "fly", "tilt", "canvas"].map((n) => one(`[data-part="mate-${n}"]`));
      const caption = one("[data-part='mate-caption']");
      const items = gsap.utils.toArray<HTMLElement>("[data-step]", el);
      const mm = gsap.matchMedia();

      mm.add(
        {
          wide: "(min-width: 1024px) and (min-height: 620px) and (prefers-reduced-motion: no-preference)",
          small: "(max-width: 1023.98px) and (prefers-reduced-motion: no-preference), (max-height: 619.98px) and (prefers-reduced-motion: no-preference)",
        },
        (ctx) => {
          const wide = Boolean(ctx.conditions?.wide);
          el.dataset.film = wide ? "scroll" : "play";
          const px = createPixels(canvas as unknown as HTMLCanvasElement);
          const local = (node: HTMLElement, to: HTMLElement) => {
            let [x, y] = [0, 0];
            for (let n: HTMLElement | null = node; n && n !== to; n = n.offsetParent as HTMLElement | null) {
              x += n.offsetLeft;
              y += n.offsetTop;
            }
            // on small screens CSS centres the phone by `translate`, which the offsets leave out
            if (!wide && node === fly) y -= node.offsetHeight / 2;
            return { x, y, w: node.offsetWidth, h: node.offsetHeight };
          };

          let aside = 0;
          let tl: gsap.core.Timeline | null = null;
          const flights = (): Flight[] => {
            const p = local(fly, stage);
            return gsap.utils.toArray<HTMLElement>('[data-m="card"]', el).map((c, i) => {
              const b = local(c, stage);
              const from = { x: b.x + b.w / 2, y: b.y + b.h / 2 };
              const to = { x: p.x + p.w / 2, y: p.y + p.h * (row.top(i) + row.height / 2) };
              return { from, to, bend: { x: (from.x + to.x) / 2, y: Math.min(from.y, to.y) - 70 - i * 8 } };
            });
          };
          const wire = () => {
            const [e, p] = [local(one('[data-m="editor"]'), stage), local(fly, stage)];
            const d = wide
              ? (() => {
                  const [x1, y1, x2, y2] = [e.x + e.w + 6, e.y + e.h * 0.5, p.x + aside - 6, p.y + p.h * 0.62];
                  return `M${x1} ${y1}C${(x1 + x2) / 2} ${y1} ${(x1 + x2) / 2} ${y2} ${x2} ${y2}`;
                })()
              : `M${e.x + e.w * 0.78} ${e.y + e.h + 4}L${e.x + e.w * 0.78} ${p.y + p.h * 0.3}`;
            el.querySelectorAll(".mate-wires path").forEach((n) => n.setAttribute("d", d));
          };
          const make = () => {
            const at = tl?.time() ?? 0;
            tl?.revert();
            tl?.kill();
            const [s, p] = [local(stage, stage.parentElement!), local(fly, stage)];
            aside = wide ? Math.min(s.w - p.w / 2 - 8 - s.w / 2, s.w * 0.27) : 0;
            const ways = flights();
            // the canvas is larger than the stage, so that squares may come from outside it
            const c = local(canvas, stage);
            const shift = (f: Flight): Flight => {
              const m = (q: { x: number; y: number }) => ({ x: q.x - c.x, y: q.y - c.y });
              return { from: m(f.from), to: m(f.to), bend: m(f.bend) };
            };
            px.measure(c, { x: p.x - c.x, y: p.y - c.y, w: p.w, h: p.h, r: p.w * 0.13 }, ways.map(shift), {
              x: p.x + aside + p.w * (0.04 + chair.x * 0.92) - c.x,
              y: p.y + p.h * chair.y - c.y,
            });
            Object.assign(px.state, { scan: 0, logo: 0, phone: 0, gone: 0, burst: 0 });
            px.state.flights.fill(0);
            tl = buildFilm(el, px.state, { flights: ways, aside }, wide);
            tl.eventCallback("onUpdate", progress);
            film.current = tl;
            wire();
            tl.time(at);
            progress();
          };
          const progress = () => {
            const t = tl?.time() ?? 0;
            items.forEach((n, i) => {
              const p = gsap.utils.clamp(0, 1, (t - marks[i]) / (marks[i + 1] - marks[i]));
              n.style.setProperty("--p", String(p));
              const on = t >= marks[i] && (i === 2 || t < marks[i + 1]);
              n.toggleAttribute("data-on", on);
              if (on && caption.textContent !== steps[i].title) {
                caption.textContent = steps[i].title;
                gsap.fromTo(caption, { opacity: 0, y: 10 }, { opacity: 1, y: 0, duration: 0.4, ease: "power3.out" });
              }
            });
          };
          make();

          // the clock of the small movements: only while the scene is on screen and the tab is open
          let seen = false;
          const tick = (time: number) => {
            if (seen && !document.hidden) px.draw(time);
          };
          gsap.ticker.add(tick);
          const io = new IntersectionObserver(
            ([e]) => {
              seen = e.isIntersecting;
              el.toggleAttribute("data-live", seen);
            },
            { rootMargin: "120px 0px" },
          );
          io.observe(pin);

          const order = refreshPriority("mate");
          // the squares gather while the section comes up
          gsap.fromTo(px.state, { gather: 0 }, { gather: 1, ease: "none", scrollTrigger: { trigger: wide ? track : stage, start: "top 92%", end: wide ? "top 8%" : "top 35%", scrub: 0.5, refreshPriority: order } });

          const offs: (() => void)[] = [];
          if (wide) {
            const head = { t: 0 };
            gsap.to(head, {
              t: filmEnd,
              ease: "none",
              onUpdate: () => void tl?.time(head.t),
              scrollTrigger: { trigger: track, start: "top 6%", end: "bottom bottom", scrub: 0.7, refreshPriority: order },
            });

            // the phone goes over into the agent section
            const goal = document.querySelector<HTMLElement>('#fix-loop [data-part="phone"]');
            // the text on the phone's way comes up when the phone has passed
            const text = document.querySelector<HTMLElement>("#fix-loop .t-lead");
            if (goal) {
              const way = { x: 0, y: 0, s: 1 };
              const measure = () => {
                const f = local(fly, pin);
                const p = pin.getBoundingClientRect();
                const g = goal.getBoundingClientRect();
                const end = track.getBoundingClientRect().bottom - pin.offsetHeight;
                way.s = goal.offsetWidth / f.w;
                way.x = g.left + g.width / 2 - (p.left + f.x + f.w / 2) - aside * way.s;
                way.y = g.top + g.height / 2 - (end + f.y + f.h / 2);
              };
              const go = (p: number) => {
                const e = gsap.parseEase("power1.inOut")(p);
                gsap.set(fly, { x: way.x * e, y: way.y * p, scale: 1 + (way.s - 1) * e, rotation: Math.sin(p * Math.PI) * 5, visibility: p >= 1 ? "hidden" : "visible" });
                goal.style.visibility = p >= 1 ? "" : "hidden";
                if (text) text.style.opacity = p >= 1 ? "" : String(gsap.utils.clamp(0, 1, (p - 0.82) / 0.18));
              };
              ScrollTrigger.create({
                trigger: track,
                start: "bottom bottom",
                endTrigger: goal,
                end: "center 70%",
                refreshPriority: order,
                onRefresh: (self) => {
                  gsap.set(fly, { x: 0, y: 0, scale: 1, rotation: 0 });
                  measure();
                  go(self.progress);
                },
                onUpdate: (self) => go(self.progress),
              });
              offs.push(() => {
                goal.style.visibility = "";
                if (text) text.style.opacity = "";
              });
            }

            // the phone turns a little towards the pointer
            const rx = gsap.quickTo(tilt, "rotationX", { duration: 0.6, ease: "power3.out" });
            const ry = gsap.quickTo(tilt, "rotationY", { duration: 0.6, ease: "power3.out" });
            const move = (e: PointerEvent) => {
              if (e.pointerType !== "mouse") return;
              const r = stage.getBoundingClientRect();
              rx(-((e.clientY - r.top) / r.height - 0.5) * 11);
              ry(((e.clientX - r.left) / r.width - 0.5) * 15);
            };
            const rest = () => {
              rx(0);
              ry(0);
            };
            stage.addEventListener("pointermove", move);
            stage.addEventListener("pointerleave", rest);
            offs.push(() => {
              stage.removeEventListener("pointermove", move);
              stage.removeEventListener("pointerleave", rest);
            });
          } else {
            setPlays(true);
            ScrollTrigger.create({
              trigger: stage,
              start: "top 45%",
              end: "bottom 10%",
              refreshPriority: order,
              onToggle: (self) => (self.isActive ? tl?.play() : tl?.pause()),
            });
          }

          let last = window.innerWidth;
          let wait = 0;
          const resize = () => {
            // a phone's address bar changes only the height
            if (!wide && window.innerWidth === last) return;
            last = window.innerWidth;
            clearTimeout(wait);
            wait = window.setTimeout(make, 120);
          };
          window.addEventListener("resize", resize);

          return () => {
            window.removeEventListener("resize", resize);
            clearTimeout(wait);
            io.disconnect();
            gsap.ticker.remove(tick);
            offs.forEach((f) => f());
            tl?.revert();
            film.current = null;
            setPlays(false);
            delete el.dataset.film;
            el.removeAttribute("data-live");
            items.forEach((n) => n.removeAttribute("data-on"));
          };
        },
      );
      return () => mm.revert();
    },
    { scope: root },
  );

  return (
    <div ref={root} className="mate">
      <div className="mate-track" data-part="mate-track">
        <div className="mate-pin" data-part="mate-pin">
          <div className="wrap mate-grid">
            <div className="mate-words">
              <MateWordmark className="mate-logo" />
              <h2 id="mate-title" className="t-section">
                Every project on your phone, in one app
              </h2>
              <ol className="mate-steps">
                {steps.map((s, i) => (
                  <li key={s.title} data-step={i}>
                    <span className="mate-step-track" aria-hidden />
                    <h3>{s.title}</h3>
                    <p>{s.body}</p>
                  </li>
                ))}
              </ol>
              <div className="mate-actions">
                <Link href="/docs/guides/tumr-mate/" className="btn btn-primary btn-lg">
                  Get TUMR Mate
                </Link>
                {plays && (
                  <button type="button" className="btn btn-lg" onClick={() => film.current?.play(0)}>
                    <RotateCcw aria-hidden className="size-4" />
                    Replay
                  </button>
                )}
              </div>
            </div>
            <Stage />
          </div>
        </div>
      </div>
    </div>
  );
}

function Stage() {
  return (
    <div
      className="mate-stage"
      data-part="mate-stage"
      role="img"
      aria-label="A phone scans a code. Seven running apps, among them a furniture shop, a music player, a weather station and a watch, fly into TUMR Mate's list. The furniture shop opens with a terracotta chair. In the editor one digit changes, and the chair, the room and the price change to moss velvet."
    >
      <canvas className="mate-canvas" data-part="mate-canvas" aria-hidden />
      <div className="mate-reticle mate-gone" data-m="reticle">
        <i />
        <i />
        <i />
        <i />
      </div>
      <p className="mate-chip mate-paired mate-gone" data-m="paired">
        <Check aria-hidden className="size-4" />
        Connected
      </p>

      <svg className="mate-wires" aria-hidden>
        <path className="mate-wire" data-m="wire" />
        <path className="mate-comet mate-gone" data-m="comet" pathLength={1} />
      </svg>

      <div className="mate-fly" data-part="mate-fly">
        <div className="mate-tilt" data-part="mate-tilt">
          <div className="mate-phone" data-m="phone">
            <div className="mate-screen">
              <Shot file="list" name="list" clip={`inset(0 0 ${(1 - row.top(0) + 0.005) * 100}% 0)`} />
              {projects.map((p, i) => (
                <Shot key={p.name} file="list" name="row" clip={`inset(${row.top(i) * 100}% ${row.right * 100}% ${(1 - row.top(i) - row.height) * 100}% ${row.left * 100}% round 4%)`} />
              ))}
              <Shot file="list" name="foot" clip={`inset(${(row.top(projects.length - 1) + row.height + 0.006) * 100}% 0 0 0)`} />
              <div className="mate-app" data-m="app">
                <Shot file="clay" />
                <Shot file="moss" name="next" />
              </div>
              <span className="mate-ripple mate-gone" data-m="ripple" style={{ top: `${(row.top(OPENS) + row.height / 2) * 100}%` }} />
              <span className="mate-tap mate-gone" data-m="tap" style={{ top: `${(row.top(OPENS) + row.height / 2) * 100}%` }} />
            </div>
            <span className="mate-glow" data-m="glow" />
          </div>
        </div>
      </div>

      {projects.map((p) => (
        <div
          key={p.name}
          className="mate-card mate-gone"
          data-m="card"
          data-side={p.side}
          style={{ "--x": `${p.at[0]}%`, "--y": `${p.at[1]}%`, "--sx": `${p.small[0]}%`, "--sy": `${p.small[1]}%` } as CSSProperties}
        >
          <div>
            {/* eslint-disable-next-line @next/next/no-img-element -- static export, pre-sized WebP */}
            <img src={`/images/apps/${p.shot}.webp`} alt="" width={270} height={600} loading="lazy" decoding="async" />
            <strong>{p.name}</strong>
            <span>{p.kind}</span>
          </div>
        </div>
      ))}

      <Editor />
      <p className="mate-caption" data-part="mate-caption" aria-hidden />
    </div>
  );
}

/** The sample's own line; the digit chooses the cloth the shop opens with. */
function Editor() {
  return (
    <div className="mate-editor" data-m="editor">
      <p className="mate-file">
        App.tsx
        <span className="mate-swatch" data-m="swatch" />
      </p>
      <pre>
        <span data-m="line" className="mate-line-on">
          <b>const</b> [fabric, setFabric] ={" "}
          <span className="mate-together">
            useState(fabrics[
            <span className="mate-digits">
              <span>
                <span data-m="digit">
                  <i>0</i>
                  <i>2</i>
                </span>
              </span>
            </span>
            ]);
          </span>
        </span>
        <span data-m="line">
          <b>const</b> [leg, setLeg] = useState(legs[0]);
        </span>
        <span data-m="line">
          <b>const</b> [count, setCount] = useState(1);
        </span>
      </pre>
      <p className="mate-keys">
        <kbd data-m="press">Ctrl</kbd>
        <kbd data-m="press">S</kbd>
        <span className="mate-saved" data-m="saved">
          <Check aria-hidden className="size-4" />
          On your phone
        </span>
      </p>
    </div>
  );
}

function Shot({ file, name, clip }: { file: string; name?: string; clip?: string }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element -- static export, pre-sized WebP
    <img src={`/images/mate/${file}.webp`} alt="" width={540} height={1200} loading="lazy" decoding="async" data-m={name} style={clip ? { clipPath: clip } : undefined} />
  );
}
