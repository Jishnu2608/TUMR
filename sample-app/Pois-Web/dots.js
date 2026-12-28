/** A field of dots that grow under the finger and slowly forget it. */
export function dots(canvas) {
  const paint = canvas.getContext("2d");
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let field = [];
  let finger = null;
  let frame = 0;
  let size = { w: 0, h: 0 };

  function measure() {
    const box = canvas.getBoundingClientRect();
    const dense = Math.min(3, devicePixelRatio || 1);
    size = { w: box.width, h: box.height };
    canvas.width = box.width * dense;
    canvas.height = box.height * dense;
    paint.setTransform(dense, 0, 0, dense, 0, 0);
    const across = Math.max(6, Math.round(box.width / 21));
    const step = box.width / across;
    field = [];
    for (let y = step / 2; y < box.height + step / 2; y += step) {
      for (let x = step / 2; x < box.width; x += step) field.push({ x, y, r: 0.16, step });
    }
    draw();
  }

  function draw() {
    paint.clearRect(0, 0, size.w, size.h);
    paint.fillStyle = getComputedStyle(canvas).color;
    let moving = false;
    for (const d of field) {
      const far = finger ? Math.hypot(d.x - finger.x, d.y - finger.y) / (d.step * 3.4) : 9;
      const want = far < 1 ? 0.16 + 0.36 * (1 - far) ** 0.8 : 0.16;
      const next = d.r + (want - d.r) * (want > d.r ? 0.35 : 0.045);
      if (Math.abs(next - want) > 0.003) moving = true;
      d.r = still ? want : next;
      paint.beginPath();
      paint.arc(d.x, d.y, d.r * d.step, 0, Math.PI * 2);
      paint.fill();
    }
    // nothing moves, nothing is drawn
    frame = moving && !still ? requestAnimationFrame(draw) : 0;
  }

  const wake = () => {
    if (!frame) frame = requestAnimationFrame(draw);
  };
  const follow = (e) => {
    const box = canvas.getBoundingClientRect();
    finger = { x: e.clientX - box.left, y: e.clientY - box.top };
    wake();
  };
  const leave = () => {
    finger = null;
    wake();
  };
  canvas.addEventListener("pointerdown", follow);
  canvas.addEventListener("pointermove", follow);
  canvas.addEventListener("pointerup", leave);
  canvas.addEventListener("pointercancel", leave);
  canvas.addEventListener("pointerleave", leave);
  new ResizeObserver(measure).observe(canvas);
}

/** A summer field: poppies as dots, small at the horizon and large at the feet. */
export function field(alt) {
  let n = 11;
  const next = () => (n = (n * 16807) % 2147483647) / 2147483647;
  for (let i = 0; i < 9; i++) next();
  const flowers = Array.from({ length: 230 }, () => ({ x: next() * 420 - 10, near: next() ** 1.7, tint: next() }))
    .sort((a, b) => a.near - b.near)
    .map(({ x, near, tint }) => {
      const r = 1.4 + near * 15;
      const y = 118 + near * 330;
      const red = tint > 0.72 ? "#ff6a4d" : tint > 0.25 ? "#e5352c" : "#b81f22";
      return `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}" fill="${red}"/>${r > 5 ? `<circle cx="${(x + r * 0.1).toFixed(1)}" cy="${(y - r * 0.1).toFixed(1)}" r="${(r * 0.3).toFixed(1)}" fill="#2a1518"/>` : ""}`;
    });
  return `<svg class="field" viewBox="0 0 400 440" preserveAspectRatio="xMidYMid slice" role="img" aria-label="${alt}">
    <rect width="400" height="440" fill="#bcd9ea"/><circle cx="306" cy="62" r="26" fill="#fff4c9"/>
    <rect y="112" width="400" height="328" fill="#5f8f4e"/><rect y="112" width="400" height="26" fill="#86ab66"/><rect y="138" width="400" height="48" fill="#739e59"/>${flowers.join("")}</svg>`;
}
