/**
 * One recorded run (2026-12-29, `docs/usb/evidence/web-023`): Claude Code (Haiku 5.5) on the sample
 * Maison Vale (React Native), on the emulator, with TUMR's stop hook. The error was planted: a table
 * of colour names for screen readers without yellow. `at` is the real second of the run; quoted
 * words are from its record, "…" marks what was left out. The scene plays it faster, it adds nothing.
 */
export type Tone = "signal" | "coral" | "sage";

export type LoopStep = {
  id: string;
  /** Short name on the timeline. */
  label: string;
  title: string;
  /** Why this happens; the reader's question at this point. */
  why: string;
  tone: Tone;
  /** Real second of the run. */
  at: number;
  who: "agent" | "tumr" | "device";
  record?: { from: string; text: string; mono?: boolean };
  diff?: { file: string; lines: string[] };
};

export const runSeconds = 41;

export const steps: LoopStep[] = [
  {
    id: "change",
    label: "Change",
    title: "Claude Code makes the change",
    why: "You asked for a saffron velvet. The new cloth is in the list and the shop starts with it, but nobody has looked at the app yet.",
    tone: "signal",
    at: 18,
    who: "agent",
    record: { from: "Claude Code", text: "I added Saffron velvet to `src/shop.ts`, and `App.tsx` now opens with it selected. … the changes are checked by reading only." },
  },
  {
    id: "run",
    label: "Run",
    title: "TUMR brings it into the app",
    why: "The saved files reach the running app by themselves. Reading the code would say that all is well.",
    tone: "signal",
    at: 19,
    who: "tumr",
  },
  {
    id: "error",
    label: "Error",
    title: "The shop does not open",
    why: "Screen readers hear the colour of each cloth, and the table behind it has no yellow. Claude Code had not opened this file.",
    tone: "coral",
    at: 26,
    who: "device",
    record: { from: "Runtime", text: "runtime error at src/tone.ts:10: TypeError: Cannot read property 'name' of undefined (in component <App>)", mono: true },
  },
  {
    id: "report",
    label: "Report",
    title: "TUMR sends the error back",
    why: "This is why the loop goes round again: Claude Code wanted to stop, but the app did not run.",
    tone: "coral",
    at: 27,
    who: "tumr",
    record: { from: "Runtime", text: "the app on the emulator does not work yet. … fix these problems now, also when they are in files you did not change" },
  },
  {
    id: "fix",
    label: "Fix",
    title: "Claude Code fixes the source",
    why: "The report names the file, so the fix goes to the right place: the missing colours.",
    tone: "signal",
    at: 34,
    who: "agent",
    record: { from: "Claude Code", text: "The colour-name table had gaps in the hue circle … I added `yellow`, `teal` and `purple` entries so the table covers the full 0–360° range." },
    diff: { file: "tone.ts", lines: ["+ { name: 'yellow', from: 25, to: 70 },", "+ { name: 'teal', from: 170, to: 190 },", "+ { name: 'purple', from: 260, to: 330 },"] },
  },
  {
    id: "rerun",
    label: "Run again",
    title: "TUMR brings in the fix",
    why: "Same path, second time round. The agent asks for the result instead of guessing.",
    tone: "signal",
    at: 35,
    who: "tumr",
    record: { from: "Claude Code calls", text: "mcp__tumr__runtime_status", mono: true },
  },
  {
    id: "ready",
    label: "Ready",
    title: "The shop opens in saffron",
    why: "The new chair is on the screen, with its own name and price.",
    tone: "sage",
    at: 37,
    who: "device",
    record: { from: "Runtime", text: '{ "state": "running", "alive": true, "problems": { "total": 0 } }', mono: true },
  },
  {
    id: "stop",
    label: "Stop",
    title: "Only now Claude Code stops",
    why: "No problem is open, so TUMR lets it finish: 13 seconds after the report.",
    tone: "sage",
    at: 40,
    who: "agent",
    record: { from: "Claude Code", text: "The crash is fixed and the runtime now reports no problems." },
  },
];

/** Start of each step in the scene, in seconds, and the end of the scene. */
export const starts = [0, 3.6, 7, 9.8, 12.8, 16.2, 19.2, 22] as const;
export const sceneEnd = 24.6;
