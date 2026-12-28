// MATE-136: what the TUMR Mate tab of the Mobile Preview may start. The page only names one of
// these; the folder is the one open in VS Code, and TUMR asks its questions in the terminal.
export type MateAction = "open" | "install" | "pair";

export interface MateTask {
  title: string;
  /** Before the project's folder, when `folder` is set. */
  args: string[];
  folder: boolean;
}

/** The `tumr` command for a message of the page; `undefined` when it is none of the known ones. */
export function mateTask(m: { action?: unknown; device?: unknown }): MateTask | undefined {
  const phone = typeof m.device === "string" && /^d-[0-9a-f]{12}$/.test(m.device);
  // the page names a phone by TUMR's id, or no device for the emulator
  if (m.device !== undefined && !phone) return undefined;
  const on = phone ? ["--device", m.device as string] : [];
  switch (m.action) {
    case "open":
      return { title: "Open in TUMR Mate", args: ["mate", "start", ...on], folder: true };
    case "install":
      return { title: "Install TUMR Mate", args: ["mate", "install", ...on], folder: false };
    case "pair":
      return { title: "Connect a phone to TUMR", args: ["mate", "pair"], folder: false };
    default:
      return undefined;
  }
}
