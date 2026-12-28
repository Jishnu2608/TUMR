// What the status bar says: the project, and what happens with it. No `vscode` import, so it can be
// tested without VS Code. A phone is never named by its serial number.
import * as path from "node:path";

export interface RunStatus {
  run?: { project?: string; package?: string; adapter?: string; serial?: string; route?: string } | null;
  alive?: boolean | null;
  operation?: { state?: string } | null;
}

export interface StatusText {
  text: string;
  tooltip: string;
}

const NAME = "Toolchain Universal Mobile Runtime";

/** The words for the steps a person waits for. */
const DOING: Record<string, string> = {
  validating: "checking",
  waiting_for_device: "waiting for the device",
  building: "building",
  installing: "installing",
  launching: "starting",
  reloading: "applying your change",
};

export function deviceName(serial: string | undefined): string {
  if (!serial || /^emulator-\d+$/.test(serial)) return "the emulator";
  return /^d-[0-9a-f]{12}$/.test(serial) ? `your phone (${serial})` : "your phone";
}

export function statusText(s: RunStatus): StatusText {
  const run = s.run;
  const app = run?.project ? path.basename(run.project.replace(/[\\/]+$/, "")) : (run?.package ?? "");
  const doing = DOING[(s.operation?.state ?? "").toLowerCase()];
  if (doing) {
    const what = app ? `${app}: ${doing}` : `Mobile: ${doing}`;
    return { text: `$(loading~spin) ${what}`, tooltip: `${NAME}: ${what}. Click for actions.` };
  }
  if (!run) return { text: "$(device-mobile) Mobile: not running", tooltip: `${NAME}: nothing runs. Click for actions.` };
  const where = `${run.route === "preview" ? "in TUMR Mate " : ""}on ${deviceName(run.serial)}`;
  const stopped = s.alive === false ? " (stopped)" : "";
  return { text: `$(device-mobile) ${app}${stopped}`, tooltip: `${NAME}: ${app} ${where}${stopped}. Click for actions.` };
}
