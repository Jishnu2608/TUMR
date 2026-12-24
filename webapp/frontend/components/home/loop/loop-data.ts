/**
 * One recorded run (2026-12-23, `docs/usb/evidence/web-015b`): Claude Code (Haiku 5.5) on a copy of
 * the Kotlin sample, on the emulator, with TUMR's stop hook. The crash was planted: a key without a
 * name for screen readers. `at` is the real second of the run; quoted words are from its record,
 * "…" marks what was left out. The scene plays it faster, it adds nothing.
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

export const runSeconds = 60;

export const steps: LoopStep[] = [
  {
    id: "change",
    label: "Change",
    title: "Claude Code makes the change",
    why: "You asked for a blue = key. It is done with the code, but nobody has run the app yet.",
    tone: "signal",
    at: 7,
    who: "agent",
    record: { from: "Claude Code", text: "The = key is now blue (#0A84FF) instead of green. … I haven't built or run the app, so I haven't seen it on a device." },
  },
  {
    id: "build",
    label: "Build",
    title: "TUMR builds and installs it",
    why: "The saved file starts the build by itself. The code compiles, so a build alone would say that all is well.",
    tone: "signal",
    at: 8,
    who: "tumr",
  },
  {
    id: "crash",
    label: "Crash",
    title: "The app closes as soon as it starts",
    why: "The new x² key has no name in the map for screen readers. Claude Code had not opened this file.",
    tone: "coral",
    at: 31,
    who: "device",
    record: { from: "Runtime", text: "crash at app/src/main/kotlin/…/SpokenNames.kt:17: java.util.NoSuchElementException: Key x² is missing in the map.", mono: true },
  },
  {
    id: "report",
    label: "Report",
    title: "TUMR sends the crash back",
    why: "This is why the loop goes round again: Claude Code wanted to stop, but the app did not run.",
    tone: "coral",
    at: 32,
    who: "tumr",
    record: { from: "Runtime", text: "the app on the emulator does not work yet. … fix these problems now, also when they are in files you did not change" },
  },
  {
    id: "fix",
    label: "Fix",
    title: "Claude Code fixes the source",
    why: "The report names the file and the line, so the fix is one entry in one file.",
    tone: "signal",
    at: 35,
    who: "agent",
    record: { from: "Claude Code", text: "The map has no entry for x², which is a key on the keypad, so getValue throws. I'll add the missing entry." },
    diff: { file: "SpokenNames.kt", lines: ['- "%" to "percent",', '+ "x²" to "square",'] },
  },
  {
    id: "rebuild",
    label: "Rebuild",
    title: "TUMR builds it again",
    why: "Same path, second time round. The agent waits for the result instead of guessing.",
    tone: "signal",
    at: 36,
    who: "tumr",
    record: { from: "Runtime", text: "building: :app:processDebugResources", mono: true },
  },
  {
    id: "ready",
    label: "Ready",
    title: "The app runs",
    why: "The calculator is on the screen, with the x² key and the blue = key.",
    tone: "sage",
    at: 46,
    who: "device",
    record: { from: "Runtime", text: '{ "status": "ready", "app_alive": true, "problems": [] }', mono: true },
  },
  {
    id: "stop",
    label: "Stop",
    title: "Only now Claude Code stops",
    why: "No problem is open, so TUMR lets it finish: 28 seconds after the report, with the build and a look at the phone's screen.",
    tone: "sage",
    at: 60,
    who: "agent",
    record: { from: "Claude Code", text: "The crash is fixed and the app is running cleanly on the emulator" },
  },
];

/** Start of each step in the scene, in seconds, and the end of the scene. */
export const starts = [0, 3.6, 7, 9.8, 12.8, 16.2, 19.2, 22] as const;
export const sceneEnd = 24.6;
