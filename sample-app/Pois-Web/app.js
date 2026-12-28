import { dots, field } from "./dots.js";
import { after, minutes, quote, stories } from "./stories.js";

const $ = (id) => document.getElementById(id);
const grid = $("grid");
const reader = $("reader");

/** What the reader chose stays on this phone. */
const kept = {
  get: (key, other) => {
    try {
      return JSON.parse(localStorage.getItem(`pois.${key}`)) ?? other;
    } catch {
      return other;
    }
  },
  set: (key, value) => localStorage.setItem(`pois.${key}`, JSON.stringify(value)),
};
let saved = kept.get("saved", []);
let size = kept.get("size", 1);
/** What was thought of a story: "like" or "dislike". */
let said = kept.get("said", {});
let only = false;

const make = (html) => {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
};

const picture = (s, alt = s.alt) => (s.img ? `<img alt="${alt}" src="${s.img}" decoding="async">` : field(alt));

function tile(s) {
  const a = make(`<a class="tile story ${s.id}" href="#${s.id}">
    ${picture(s)}
    <span class="words"><strong>${s.title}</strong><small>${minutes(s)} min read${said[s.id] === "like" ? ", liked" : ""}</small></span>
  </a>`);
  a.style.setProperty("--name", `photo-${s.id}`);
  return a;
}

function home() {
  const shown = only ? stories.filter((s) => saved.includes(s.id)) : stories;
  const [first, ...others] = shown.map(tile);
  const parts = [make(`<header class="tile mast"><h1>Pois</h1><p>A magazine about dots</p></header>`)];
  if (first) parts.push(first);
  if (only && !first) parts.push(make(`<p class="tile none">Nothing saved yet. Open a story and tap Save.</p>`));
  if (!only) {
    const play = make(`<div class="tile play"><canvas aria-hidden="true"></canvas><p>Touch the dots</p></div>`);
    parts.push(others[0], play, others[1], make(`<blockquote class="tile quote">${quote}</blockquote>`), others[2], others[3]);
    dots(play.querySelector("canvas"));
  } else parts.push(...others.splice(0));
  const list = make(`<button class="tile list" type="button" aria-pressed="${only}">
    <strong>${only ? "All" : saved.length}</strong><small>${only ? "Back to the issue" : saved.length === 1 ? "story saved" : "stories saved"}</small></button>`);
  list.addEventListener("click", () => change(() => ((only = !only), home())));
  const paper = make(`<button class="tile paper" type="button"><i></i><small>${night() ? "Day" : "Night"} paper</small></button>`);
  paper.addEventListener("click", () => {
    kept.set("night", !night());
    change(() => (dress(), home()));
  });
  parts.push(list, paper, ...others.slice(4));
  grid.replaceChildren(...parts);
}

const night = () => kept.get("night", false);
function dress() {
  document.documentElement.classList.toggle("night", night());
  document.querySelector("meta[name=theme-color]").content = getComputedStyle(document.body).backgroundColor;
}

/** The page lies below the camera and the clock of the phone, also where the browser does not say how high they are. */
function clear() {
  const whole = innerHeight >= screen.height - 2 && innerWidth <= innerHeight && matchMedia("(pointer: coarse)").matches;
  document.documentElement.style.setProperty("--top", whole ? "44px" : "0px");
}

/** Chrome lets the old picture flow into the new one; elsewhere it simply changes. */
function change(how) {
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return how();
  const t = document.startViewTransition(how);
  // the picture may be cut short, for example in the background; the page is right all the same
  for (const p of [t.ready, t.finished]) p.catch(() => {});
}

const thumb = (what, name, id) => `<button type="button" data-do="${what}" aria-pressed="${said[id] === what}">
  <svg viewBox="0 0 24 24" aria-hidden="true"${what === "dislike" ? ' class="down"' : ""}><path d="M2 10h4v11H2zM8 21V10l4.6-8c1.7.1 2.8 1.4 2.5 3.1L14.3 9H20a2 2 0 0 1 2 2.4l-1.5 7.9A2.1 2.1 0 0 1 18.4 21z"/></svg>${name}</button>`;

function read(s) {
  const next = after(s.id);
  const on = saved.includes(s.id);
  reader.innerHTML = `
    <div class="bar">
      <button type="button" data-do="close">Back</button>
      <span></span>
      <button type="button" data-do="smaller" aria-label="Smaller text">A−</button>
      <button type="button" data-do="larger" aria-label="Larger text">A+</button>
      <button type="button" data-do="save" aria-pressed="${on}">${on ? "Saved" : "Save"}</button>
      <i id="far"></i>
    </div>
    <figure style="--name: photo-${s.id}">${picture(s)}</figure>
    <article>
      <h2 tabindex="-1">${s.title}</h2>
      <p class="lead">${s.lead}</p>
      <p class="by">${s.by}, ${minutes(s)} min</p>
      ${s.text.map((t) => `<p>${t}</p>`).join("")}
      <div class="said" role="group" aria-label="Did you like it?">
        <span>Did you like it?</span>
        ${thumb("like", "Like", s.id)}${thumb("dislike", "Dislike", s.id)}
      </div>
    </article>
    <a class="next" href="#${next.id}">${picture(next, "")}<span><small>Next</small><strong>${next.title}</strong></span></a>`;
  reader.style.setProperty("--size", size);
}

let place = 0;
function show() {
  const s = stories.find((x) => `#${x.id}` === location.hash);
  const was = !reader.hidden;
  if (s && !was) place = scrollY;
  change(() => {
    if (s) read(s);
    else home();
    grid.hidden = !!s;
    reader.hidden = !s;
    scrollTo(0, s ? 0 : place);
    document.title = s ? `${s.title}, Pois` : "Pois, a magazine about dots";
    if (s) reader.querySelector("h2").focus({ preventScroll: true });
  });
}

reader.addEventListener("click", (e) => {
  const what = e.target.closest("button")?.dataset.do;
  const id = location.hash.slice(1);
  if (what === "close") {
    if (history.state?.inside) history.back();
    else location.hash = "";
  }
  if (what === "smaller" || what === "larger") {
    size = Math.round(Math.max(0.85, Math.min(1.5, size + (what === "larger" ? 0.1 : -0.1))) * 100) / 100;
    kept.set("size", size);
    reader.style.setProperty("--size", size);
  }
  if (what === "like" || what === "dislike") {
    // a second tap takes it back
    said = { ...said, [id]: said[id] === what ? undefined : what };
    kept.set("said", said);
    for (const b of reader.querySelectorAll(".said button")) b.setAttribute("aria-pressed", said[id] === b.dataset.do);
  }
  if (what === "save") {
    saved = saved.includes(id) ? saved.filter((x) => x !== id) : [...saved, id];
    kept.set("saved", saved);
    const on = saved.includes(id);
    e.target.closest("button").textContent = on ? "Saved" : "Save";
    e.target.closest("button").setAttribute("aria-pressed", on);
  }
});

addEventListener("scroll", () => {
  const far = $("far");
  if (far) far.style.transform = `scaleX(${Math.min(1, scrollY / Math.max(1, document.documentElement.scrollHeight - innerHeight))})`;
}, { passive: true });

addEventListener("hashchange", () => {
  // the phone's Back leads through the stories and then home
  if (location.hash) history.replaceState({ inside: true }, "");
  show();
});

addEventListener("resize", clear);
clear();
dress();
show();
