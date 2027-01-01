// Bridge to the Runtime Core. Inside the desktop app calls go through Tauri commands; in a plain
// browser (UI development, screenshots) a mock with sample data answers instead.
import { invoke } from "@tauri-apps/api/core";
import { mockCall } from "./mock";
import { mockAgent } from "./mockAgents";
import { learn } from "./names";

// VSC-001: inside the VS Code extension's Mobile Preview panel the page talks to the extension,
// which forwards to the Runtime Core (`tumr rpc --stdio`).
interface VsCodeApi {
  postMessage(m: unknown): void;
}
declare const acquireVsCodeApi: undefined | (() => VsCodeApi);
const vscode: VsCodeApi | null = typeof acquireVsCodeApi === "function" ? acquireVsCodeApi() : null;
const pending = new Map<number, { resolve: (v: any) => void; reject: (e: unknown) => void }>();
let nextId = 1;
if (vscode) {
  window.addEventListener("message", (ev: MessageEvent) => {
    const m = ev.data as { type?: string; id?: number; result?: unknown; error?: string };
    if (m?.type !== "rpc" || m.id === undefined) return;
    const p = pending.get(m.id);
    if (!p) return;
    pending.delete(m.id);
    if (m.error !== undefined) p.reject(m.error);
    else p.resolve(m.result);
  });
}

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
/** Inside a real app (desktop window or VS Code panel), not the browser mock. */
export const inApp = inTauri || vscode !== null;
/** Inside VS Code's Mobile Preview panel. */
export const inEditor = vscode !== null;

/** MATE-136: asks the extension to run one of three `tumr mate` commands in VS Code's terminal. */
export function editorMate(action: "open" | "install" | "pair", device?: string): void {
  vscode?.postMessage({ type: "mate", action, ...(device ? { device } : {}) });
}

export async function call<T = any>(method: string, params: unknown = null): Promise<T> {
  const v = await ask<T>(method, params);
  if (method === "home.summary") learn((v as { recent?: Parameters<typeof learn>[0] }).recent ?? []);
  return v;
}

async function ask<T>(method: string, params: unknown): Promise<T> {
  if (vscode) {
    const id = nextId++;
    return new Promise<T>((resolve, reject) => {
      pending.set(id, { resolve, reject });
      vscode.postMessage({ type: "rpc", id, method, params });
    });
  }
  if (!inTauri) return mockCall(method, params) as Promise<T>;
  return invoke<T>("core_call", { method, params });
}

/** `tumr agent … --json` run by the desktop app (CON-005); a sample answer in a plain browser. */
export async function agentCli<T = any>(request: { action: string; client?: string; project?: string; scope?: string; remove?: boolean }): Promise<T> {
  const req = { ...request, project: request.project || undefined };
  if (!inTauri) return mockAgent(req) as Promise<T>;
  return invoke<T>("agent_cli", { request: req });
}

export type Step = "scan" | "project" | "target" | "plan" | "licences" | "install" | "ready" | "run" | "agents";

export type DocsPage = "getting-started" | "create-project" | "agents" | "troubleshooting" | "uninstall-and-data" | "privacy-and-security" | "cli-reference" | "tumr-mate" | "phones" | "web-apps" | "vscode" | "requirements" | "versions" | "README" | "report";

/** The user guides (GitHub until the website has a domain, W2); the app opens fixed pages only. */
const DOCS_BASE = "https://github.com/Jishnu2608/TUMR/blob/main/docs/user/";

/** The user's PowerShell in a project folder; `tumr` works there also without the PATH setting. */
export async function openTerminal(folder?: string): Promise<void> {
  if (inTauri) await invoke("open_terminal", { folder: folder || null });
}

/** Shows a project folder in Explorer. */
export async function openFolder(folder: string): Promise<void> {
  if (inTauri) await invoke("open_folder", { folder });
}

/** Opens a guide page in the browser. */
export async function openDocs(page: DocsPage, anchor?: string): Promise<void> {
  if (vscode) {
    // the extension opens it in the browser (web views cannot open windows)
    vscode.postMessage({ type: "openDocs", url: `${DOCS_BASE}${page}.md${anchor ? `#${anchor}` : ""}` });
    return;
  }
  if (!inTauri) {
    window.open(page === "report" ? "https://github.com/Jishnu2608/TUMR/issues/new/choose" : `${DOCS_BASE}${page}.md${anchor ? `#${anchor}` : ""}`, "_blank", "noopener");
    return;
  }
  await invoke("open_docs", { page, anchor: anchor ?? null });
}

/**
 * Windows' own folder picker (the app's `pick_folder` command); `null` when cancelled. The page gets
 * the chosen path only, no file system access. In a plain browser: a sample path (UI development).
 */
export async function pickFolder(start?: string, purpose?: "parent" | "empty"): Promise<string | null> {
  if (!inTauri) return purpose === "empty" ? "D:\\Work\\Empty App" : purpose === "parent" ? "D:\\Work\\My Apps" : "D:\\Work\\my-app";
  return invoke<string | null>("pick_folder", { start: start ?? null, purpose: purpose ?? null });
}

/** UPD-001: a newer version on the configured update channel (`available` null: up to date). */
export interface UpdateInfo {
  current: string;
  configured?: boolean;
  /** UPD-005: the last update attempt, when it has not (yet) reached its version. */
  last_attempt?: { version: string; state: "installing" | "failed"; message: string; exit_code?: number | null } | null;
  available?: {
    version: string;
    date?: string;
    notes_url?: string;
    signed?: boolean;
    files?: { kind: string; name: string; url: string; size: number }[];
  } | null;
}

export async function checkUpdate(): Promise<UpdateInfo> {
  if (!inTauri) {
    // `?update=1` shows the banner in a plain browser; `?updatefailed=1` adds a failed attempt
    const q = new URLSearchParams(window.location.search);
    const demo = q.get("update") === "1" || q.get("updatefailed") === "1";
    const failed = q.get("updatefailed") === "1";
    return {
      current: "0.1.0",
      available: demo ? { version: "0.1.1", notes_url: "https://github.com/Jishnu2608/TUMR/releases" } : null,
      last_attempt: failed
        ? { version: "0.1.1", state: "failed", message: "The update to 0.1.1 did not install: the installer did not run or did not finish.", exit_code: null }
        : null,
    };
  }
  return invoke<UpdateInfo>("update_check");
}

/**
 * UPD-004: opens the last check's release notes or installer download in the browser. The app
 * takes the address from the update manifest it fetched, never from this page.
 */
export async function openUpdateLink(what: "notes" | "installer"): Promise<void> {
  if (!inTauri) {
    window.open("https://github.com/Jishnu2608/TUMR/releases/latest", "_blank", "noopener");
    return;
  }
  await invoke("update_open", { what });
}

/** UPD-004: a Windows notification about the newer version (the app writes the text). */
export async function notifyUpdate(mate: string | null): Promise<void> {
  if (!inTauri) return;
  await invoke("update_notify", { mate });
}

/** Downloads, verifies and installs the update; the app closes and opens again by itself. */
export async function applyUpdate(): Promise<void> {
  if (!inTauri) return;
  await invoke("update_apply");
}

/** Opens the docked live preview window. */
/** AUD-P1-5: the window's own title (taskbar, Alt+Tab); the page title too. */
/** AUD-P2-20 / AUD-P3-23: open a file (at a line) in VS Code, else Notepad. Returns the program used. */
export async function openInEditor(path: string, line?: number | null, root?: string): Promise<string> {
  if (!inTauri) throw new Error("opening files works in the desktop app");
  return invoke<string>("open_in_editor", { path, line: line ?? null, root: root ?? null });
}

/** AUD-P2-21: grow (or shrink) this window sideways; returns the logical pixels actually added. */
export async function widenWindow(extra: number): Promise<number> {
  if (!inTauri) return 0;
  return invoke<number>("widen_window", { extra });
}

export async function setWindowTitle(title: string): Promise<void> {
  document.title = title;
  if (inTauri) await invoke("set_window_title", { title }).catch(() => undefined);
}

/** AUD-P2-26: open (or bring up) the preview with its Problems panel open. Both windows share
 * the web view's storage, so the preview also hears this when it is already open. */
export async function openProblems(): Promise<void> {
  try {
    localStorage.setItem("tumr.openProblems", String(Date.now()));
  } catch {
    /* the preview opens without its panel */
  }
  await openPreview();
}

export async function openPreview(): Promise<void> {
  if (!inTauri) return;
  await invoke("open_preview_window");
}

/** Troubleshooting section for a problem category (docs/user/troubleshooting.md headings). */
export function troubleshootingAnchor(category: string): string {
  return (
    { build: "build", runtime: "runtime-and-crash", crash: "runtime-and-crash", environment: "environment", network: "network", device: "device" } as Record<string, string>
  )[category] ?? "";
}

export interface WizardState {
  step: Step;
  projectPath: string;
  jobId?: string;
}

const KEY = "tumr-wizard";

export async function loadWizard(): Promise<WizardState | null> {
  if (!inTauri) {
    try {
      const t = localStorage.getItem(KEY);
      return t ? (JSON.parse(t) as WizardState) : null;
    } catch {
      return null;
    }
  }
  return invoke<WizardState | null>("wizard_load");
}

export async function saveWizard(state: WizardState): Promise<void> {
  if (!inTauri) {
    try {
      localStorage.setItem(KEY, JSON.stringify(state));
    } catch {
      /* private mode: not saved */
    }
    return;
  }
  await invoke("wizard_save", { state });
}

export function size(bytes: number): string {
  if (bytes >= 1073741824) return `${(bytes / 1073741824).toFixed(1)} GB`;
  return `${Math.round(bytes / 1048576)} MB`;
}
