// The three games of the Break panel, as plain rules on a grid: no drawing, no clock, no DOM.
// A cell holds a colour number; the panel draws it (0: empty).

export const EMPTY = 0;
export const BLUE = 1;
export const CORAL = 2;
export const SAGE = 3;
export const BONE = 4;

export interface Input {
  /** arrow keys or WASD held or pressed since the last step */
  dir: [number, number] | null;
  held: [number, number];
  /** the pointer in cells of this game, `null` outside */
  at: { x: number; y: number } | null;
  down: boolean;
}

export interface Game {
  readonly w: number;
  readonly h: number;
  readonly cells: Uint8Array;
  score: number;
  over: boolean;
  /** what is left of tries; `null` where nothing can be lost */
  lives: number | null;
  /** `ms` since the last step */
  step(ms: number, input: Input): void;
}

const random = (n: number) => Math.floor(Math.random() * n);

export class Snake implements Game {
  readonly w = 19;
  readonly h = 33;
  readonly cells = new Uint8Array(this.w * this.h);
  score = 0;
  over = false;
  lives = null;
  private body = [3, 2, 1].map((x) => ({ x: x + 6, y: 24 }));
  private dir: [number, number] = [1, 0];
  private turns: [number, number][] = [];
  private wait = 0;
  private food = { x: 9, y: 8 };

  constructor() {
    this.draw();
  }

  step(ms: number, input: Input) {
    if (this.over) return;
    // two quick turns are both kept, a turn back into itself is not
    if (input.dir && this.turns.length < 2) {
      const last = this.turns[this.turns.length - 1] ?? this.dir;
      if (input.dir[0] !== -last[0] && input.dir[0] !== last[0]) this.turns.push(input.dir);
    }
    this.wait += ms;
    const pace = Math.max(70, 150 - this.score * 2.5);
    if (this.wait < pace) return;
    this.wait = Math.min(this.wait - pace, pace);
    this.dir = this.turns.shift() ?? this.dir;
    const head = { x: (this.body[0].x + this.dir[0] + this.w) % this.w, y: (this.body[0].y + this.dir[1] + this.h) % this.h };
    const eats = head.x === this.food.x && head.y === this.food.y;
    if (!eats) this.body.pop();
    if (this.body.some((b) => b.x === head.x && b.y === head.y)) {
      this.over = true;
      return;
    }
    this.body.unshift(head);
    if (eats) {
      this.score++;
      this.place();
    }
    this.draw();
  }

  /** A click left or right, above or below the head turns it there. */
  toward(x: number, y: number): [number, number] | null {
    const dx = x - this.body[0].x;
    const dy = y - this.body[0].y;
    return this.dir[0] !== 0 ? (dy === 0 ? null : [0, Math.sign(dy)]) : dx === 0 ? null : [Math.sign(dx), 0];
  }

  private place() {
    const free: number[] = [];
    const taken = new Set(this.body.map((b) => b.y * this.w + b.x));
    for (let i = 0; i < this.w * this.h; i++) if (!taken.has(i)) free.push(i);
    if (!free.length) {
      this.over = true;
      return;
    }
    const i = free[random(free.length)];
    this.food = { x: i % this.w, y: Math.floor(i / this.w) };
  }

  private draw() {
    this.cells.fill(EMPTY);
    this.cells[this.food.y * this.w + this.food.x] = CORAL;
    this.body.forEach((b, i) => (this.cells[b.y * this.w + b.x] = i === 0 ? BONE : BLUE));
  }
}

export class Bricks implements Game {
  readonly w = 19;
  readonly h = 33;
  readonly cells = new Uint8Array(this.w * this.h);
  score = 0;
  over = false;
  lives = 3;
  private bricks: number[][] = [];
  private paddle = 7;
  private ball = { x: 9.5, y: 28.5, vx: 0.45, vy: -1 };
  private ready = 900;
  private level = 0;

  constructor() {
    this.wall();
    this.draw();
  }

  step(ms: number, input: Input) {
    if (this.over) return;
    const max = this.w - 5;
    if (input.held[0]) this.paddle += input.held[0] * ms * 0.026;
    else if (input.at) this.paddle = input.at.x - 2.5;
    this.paddle = Math.min(max, Math.max(0, this.paddle));
    if (this.ready > 0) {
      this.ready -= ms;
      this.ball.x = this.paddle + 2.5;
      this.draw();
      return;
    }
    // short moves, so a fast ball never jumps over a brick
    let left = ms * (0.0145 + this.level * 0.0022);
    while (left > 0 && this.ready <= 0 && !this.over) {
      this.move(Math.min(0.4, left));
      left -= 0.4;
    }
    this.draw();
  }

  private move(d: number) {
    const b = this.ball;
    b.x += b.vx * d;
    if (b.x < 0.5 || b.x > this.w - 0.5) {
      b.vx = b.x < 0.5 ? Math.abs(b.vx) : -Math.abs(b.vx);
      b.x = Math.min(this.w - 0.5, Math.max(0.5, b.x));
    }
    if (this.hit(b.x, b.y)) {
      b.vx = -b.vx;
      b.x += b.vx * d * 2;
    }
    b.y += b.vy * d;
    if (b.y < 0.5) {
      b.y = 0.5;
      b.vy = Math.abs(b.vy);
    }
    if (this.hit(b.x, b.y)) {
      b.vy = -b.vy;
      b.y += b.vy * d * 2;
    }
    const row = this.h - 3;
    if (b.vy > 0 && b.y >= row && b.y < row + 1.2 && b.x >= this.paddle - 0.5 && b.x <= this.paddle + 5.5) {
      // where it lands on the paddle decides where it goes
      b.vx = ((b.x - this.paddle - 2.5) / 2.5) * 0.95;
      b.vy = -1;
      b.y = row - 0.05;
    }
    if (b.y > this.h) {
      this.lives--;
      if (this.lives <= 0) this.over = true;
      this.serve();
    }
    if (this.bricks.every((r) => r.every((c) => !c))) {
      this.level++;
      this.wall();
      this.serve();
    }
  }

  private serve() {
    this.ready = 900;
    this.ball = { x: this.paddle + 2.5, y: this.h - 3.5, vx: Math.random() < 0.5 ? -0.45 : 0.45, vy: -1 };
  }

  /** Five rows of five bricks, each three cells wide with a gap. */
  private wall() {
    this.bricks = [CORAL, CORAL, BONE, SAGE, BLUE].map((c) => Array(5).fill(c));
  }

  private hit(x: number, y: number): boolean {
    const cx = Math.floor(x);
    const cy = Math.floor(y) - 3;
    if (cy < 0 || cy % 2 || cy / 2 >= this.bricks.length || cx % 4 === 3) return false;
    const row = this.bricks[cy / 2];
    const i = Math.floor(cx / 4);
    if (!row[i]) return false;
    row[i] = EMPTY;
    this.score++;
    return true;
  }

  private draw() {
    this.cells.fill(EMPTY);
    this.bricks.forEach((r, y) => r.forEach((c, i) => { for (let k = 0; k < 3; k++) this.cells[(3 + y * 2) * this.w + i * 4 + k] = c; }));
    const p = Math.round(this.paddle);
    for (let k = 0; k < 5; k++) this.cells[(this.h - 3) * this.w + p + k] = BONE;
    if (this.over) return;
    const x = Math.min(this.w - 1, Math.floor(this.ball.x));
    const y = Math.floor(this.ball.y);
    if (y >= 0 && y < this.h) this.cells[y * this.w + x] = CORAL;
  }
}

export class Sand implements Game {
  readonly w = 57;
  readonly h = 99;
  readonly cells = new Uint8Array(this.w * this.h);
  score = 0;
  over = false;
  lives = null;
  colour = CORAL;
  private wait = 0;
  private emptying = false;

  constructor() {
    // a first small dune, so it is clear what this is
    for (let x = 0; x < this.w; x++) {
      const top = Math.round(5 + 4 * Math.sin(x / 9) + 2 * Math.sin(x / 4));
      for (let y = 0; y < top; y++) this.cells[(this.h - 1 - y) * this.w + x] = y < top / 2 ? BLUE : y < top - 2 ? SAGE : BONE;
    }
    this.count();
  }

  step(ms: number, input: Input) {
    if (input.down && input.at && !this.emptying) {
      for (let n = 0; n < 7; n++) {
        const x = Math.floor(input.at.x + (Math.random() - 0.5) * 7);
        const y = Math.floor(input.at.y + (Math.random() - 0.5) * 7);
        if (x >= 0 && y >= 0 && x < this.w && y < this.h && !this.cells[y * this.w + x]) this.cells[y * this.w + x] = this.colour;
      }
    }
    this.wait = Math.min(64, this.wait + ms);
    while (this.wait >= 16) {
      this.wait -= 16;
      this.fall();
    }
    this.count();
    if (this.emptying && this.score === 0) this.emptying = false;
  }

  /** Opens the floor until all of it has run out. */
  empty() {
    this.emptying = this.score > 0;
  }

  private fall() {
    const { w, h, cells } = this;
    if (this.emptying) cells.fill(EMPTY, (h - 1) * w);
    const flip = Math.random() < 0.5;
    for (let y = h - 2; y >= 0; y--) {
      for (let k = 0; k < w; k++) {
        const x = flip ? k : w - 1 - k;
        const i = y * w + x;
        if (!cells[i]) continue;
        const below = i + w;
        const side = Math.random() < 0.5 ? 1 : -1;
        const to = !cells[below] ? below : x + side >= 0 && x + side < w && !cells[below + side] ? below + side : x - side >= 0 && x - side < w && !cells[below - side] ? below - side : -1;
        if (to < 0) continue;
        cells[to] = cells[i];
        cells[i] = EMPTY;
      }
    }
  }

  private count() {
    let n = 0;
    for (const c of this.cells) if (c) n++;
    this.score = n;
  }
}
