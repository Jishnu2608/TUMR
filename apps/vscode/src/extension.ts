// VSC-001: Toolchain Universal Mobile Runtime for VS Code.
//
// * Run on Emulator: `tumr run --no-preview <folder>` as a task (its output and the trust question
//   in VS Code's terminal), then the Mobile Preview panel beside the editor.
// * Reload / Restart / Rebuild / Stop and the status bar: Core API calls through the bridge.
// * Problems: the run's build errors, runtime errors and crashes in the Problems panel.
// * Open in TUMR Mate, tests and release files: the same `tumr` commands, in the terminal.
// * Connect Copilot: `tumr agent setup vscode` (MCP tools + instructions for agent mode).
// Saved files reload by themselves: the Runtime Core watches the project.
import * as path from "node:path";
import * as vscode from "vscode";
import { CoreClient } from "./core";
import { findTumr } from "./locate";
import { mateDevices, mateTask } from "./mate";
import { PreviewPanel } from "./preview";
import { place, RuntimeProblem } from "./problems";
import { NO_PHONE, phoneItems } from "./phones";
import { isAppFolder, refusalText } from "./apps";
import { statusText } from "./status";

let core: CoreClient | undefined;
let coreExe = "";

function tumrExe(): string | undefined {
  const setting = vscode.workspace.getConfiguration("tumr").get<string>("path") ?? "";
  const folders = (vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath);
  return findTumr(setting, process.env, folders);
}

function getCore(): CoreClient | undefined {
  const exe = tumrExe();
  if (!exe) return undefined;
  if (!core || exe !== coreExe) {
    core?.dispose();
    core = new CoreClient(exe);
    coreExe = exe;
  }
  return core;
}

/** Where people get the runtime the extension drives (installer, ZIPs). */
export const RUNTIME_DOWNLOAD = "https://github.com/Jishnu2608/TUMR/releases/latest";

async function requireTumr(): Promise<string | undefined> {
  const exe = tumrExe();
  if (exe) return exe;
  const download = "Download the runtime";
  const pick = await vscode.window.showErrorMessage(
    "This extension needs Toolchain Universal Mobile Runtime on this PC (Windows x64). Install it, open it once to set up the Android tools, then run this again. Installed somewhere else? Locate tumr.exe.",
    download,
    "Locate tumr.exe",
  );
  if (pick === download) {
    vscode.env.openExternal(vscode.Uri.parse(RUNTIME_DOWNLOAD));
    return undefined;
  }
  if (pick) return locate();
  return undefined;
}

async function locate(): Promise<string | undefined> {
  const r = await vscode.window.showOpenDialog({
    canSelectMany: false,
    openLabel: "Use this tumr.exe",
    filters: { Programs: ["exe"] },
  });
  if (!r?.length) return undefined;
  await vscode.workspace.getConfiguration("tumr").update("path", r[0].fsPath, vscode.ConfigurationTarget.Global);
  return r[0].fsPath;
}

async function pickFolder(): Promise<string | undefined> {
  const folders = vscode.workspace.workspaceFolders ?? [];
  if (folders.length === 1) return folders[0].uri.fsPath;
  if (folders.length === 0) {
    vscode.window.showErrorMessage("Open your app's folder first (File › Open Folder).");
    return undefined;
  }
  const f = await vscode.window.showWorkspaceFolderPick({ placeHolder: "Which app should run?" });
  return f?.uri.fsPath;
}

/** Runs `tumr <args>` as a task in VS Code's terminal (interactive: trust and agent questions). */
async function tumrTask(name: string, args: string[], folder: string): Promise<void> {
  const exe = await requireTumr();
  if (!exe) return;
  const task = new vscode.Task(
    { type: "tumr", task: name },
    vscode.TaskScope.Workspace,
    name,
    "Toolchain Universal Mobile Runtime",
    new vscode.ProcessExecution(exe, args, { cwd: folder }),
  );
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, panel: vscode.TaskPanelKind.Dedicated, clear: true };
  await vscode.tasks.executeTask(task);
}

async function coreCall(label: string, method: string, params: unknown): Promise<any> {
  const c = getCore();
  if (!c) {
    await requireTumr();
    return undefined;
  }
  try {
    return await vscode.window.withProgress(
      { location: vscode.ProgressLocation.Window, title: `Toolchain Universal Mobile Runtime: ${label}…` },
      () => c.call(method, params),
    );
  } catch (e) {
    vscode.window.showErrorMessage(`Toolchain Universal Mobile Runtime: ${label} failed: ${refusalText((e as Error).message)}`);
    return undefined;
  }
}

/** V-03: what the project still needs before it can run (empty when nothing, or when this TUMR
 * cannot say: an older one refuses project.plan, and the run then explains in the terminal). */
async function stillMissing(folder: string): Promise<{ titles: string[]; bytes: number }> {
  const c = getCore();
  if (!c) return { titles: [], bytes: 0 };
  try {
    const r: any = await c.call("project.plan", { path: folder }, 120_000);
    const items = (r?.plan?.items ?? []).filter((i: any) => i?.action?.kind === "install");
    return {
      titles: items.map((i: any) => String(i.title ?? i.component)),
      bytes: Number(r?.plan?.total_download_bytes ?? 0),
    };
  } catch {
    return { titles: [], bytes: 0 };
  }
}

async function reload(kind: "hot" | "restart" | "full", label: string): Promise<void> {
  const r = await coreCall(label, "project.reload", { kind });
  if (!r) return;
  if (r.status === "unsupported") {
    vscode.window.showInformationMessage(`Toolchain Universal Mobile Runtime: ${r.message ?? "this app does not support that reload"}`);
  } else if (r.status !== "reloaded") {
    vscode.window.showWarningMessage(`Toolchain Universal Mobile Runtime: ${label}: ${r.error ?? r.status} — see the Problems panel.`);
  } else {
    vscode.window.setStatusBarMessage(`$(check) ${label} in ${r.ms} ms`, 4000);
  }
}

export function activate(context: vscode.ExtensionContext): void {
  vscode.commands.executeCommand("setContext", "tumr.active", true);
  const diagnostics = vscode.languages.createDiagnosticCollection("tumr");
  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  status.command = "tumr.menu";
  status.text = "$(device-mobile) Mobile";
  context.subscriptions.push(
    vscode.commands.registerCommand("tumr.downloadRuntime", () =>
      vscode.env.openExternal(vscode.Uri.parse(RUNTIME_DOWNLOAD)),
    ),
  );
  status.tooltip = "Toolchain Universal Mobile Runtime";
  // V-04: a package.json alone may be any JavaScript project: the status-bar item shows only for
  // an app this runtime runs (the commands stay in the Command Palette either way)
  if (vscode.workspace.workspaceFolders?.some((f) => isAppFolder(f.uri.fsPath))) status.show();
  context.subscriptions.push(diagnostics, status, { dispose: () => core?.dispose() });

  const cmd = (id: string, f: (...args: any[]) => unknown) => context.subscriptions.push(vscode.commands.registerCommand(id, f));

  cmd("tumr.run", async () => {
    const folder = await pickFolder();
    if (!folder) return;
    // V-03: missing Android tools get a button here, not an error at the end of the terminal
    const missing = await stillMissing(folder);
    if (missing.titles.length) {
      const setUp = "Set up the Android tools";
      const gb = missing.bytes > 0 ? ` (about ${(missing.bytes / 1e9).toFixed(1)} GB to download)` : "";
      const pick = await vscode.window.showWarningMessage(
        `This project still needs: ${missing.titles.join(", ")}${gb}. Install them first? You read and accept each licence in the terminal.`,
        setUp,
        "Cancel",
      );
      if (pick !== setUp) return;
      await tumrTask("Set up the Android tools", ["install", folder], folder);
      return;
    }
    await tumrTask("Run on Emulator", ["run", "--no-preview", folder], folder);
    if (vscode.workspace.getConfiguration("tumr").get<boolean>("openPreviewOnRun", true)) {
      PreviewPanel.show(context, getCore);
    }
  });
  // VSC-PHONE-01: pick a connected phone and run the app on it
  cmd("tumr.runOnPhone", async () => {
    const folder = await pickFolder();
    if (!folder) return;
    const c = getCore();
    if (!c) {
      await requireTumr();
      return;
    }
    let list: any;
    try {
      list = await c.call("device.list", {}, 60_000);
    } catch (e) {
      const m = (e as Error).message;
      vscode.window.showErrorMessage(
        m.includes("not available")
          ? "Running on a phone needs Toolchain Universal Mobile Runtime 0.1.39 or newer. Update it (tumr update) and try again."
          : `Toolchain Universal Mobile Runtime: cannot list phones: ${m}`,
      );
      return;
    }
    const phones = phoneItems(list);
    if (!phones.length) {
      const check = "Check the connection";
      if ((await vscode.window.showWarningMessage(NO_PHONE, check)) === check) {
        await tumrTask("Check phone connection", ["device", "doctor"], folder);
      }
      return;
    }
    const pick = await vscode.window.showQuickPick(phones, { placeHolder: "Run on which phone?" });
    if (!pick) return;
    if (pick.status === "unauthorized") {
      await tumrTask("Allow USB debugging", ["device", "authorize", pick.id], folder);
      return;
    }
    if (pick.status !== "authorised") {
      vscode.window.showWarningMessage(`The phone is ${pick.status}. Unplug and replug it, then try again.`);
      await tumrTask("Check phone connection", ["device", "doctor"], folder);
      return;
    }
    await tumrTask("Run on Phone", ["run", "--no-preview", "--device", pick.id, folder], folder);
    if (vscode.workspace.getConfiguration("tumr").get<boolean>("openPreviewOnRun", true)) {
      PreviewPanel.show(context, getCore);
    }
  });
  // MATE-136: the TUMR Mate tab. Not in the Command Palette: only the tab's three buttons use it
  cmd("tumr.mateTask", async (m: { action?: unknown; device?: unknown }) => {
    const task = mateTask(m ?? {});
    if (!task || !(await requireTumr())) return;
    const folder = await pickFolder();
    if (folder) await tumrTask(task.title, task.folder ? [...task.args, folder] : task.args, folder);
  });
  // the same from the menu and the Command Palette, with a choice of the device
  cmd("tumr.mate", async () => {
    if (!(await requireTumr())) return;
    let list: unknown;
    try {
      list = await getCore()?.call("device.list", {}, 60_000);
    } catch {
      // without a list the emulator and a new phone are still there
    }
    const pick = await vscode.window.showQuickPick(mateDevices(list), {
      placeHolder: "TUMR Mate opens the project without installing it. Where?",
    });
    if (pick) await vscode.commands.executeCommand("tumr.mateTask", pick.message);
  });
  cmd("tumr.test", async () => {
    const folder = await pickFolder();
    if (folder) await tumrTask("Run the Tests", ["test", folder], folder);
  });
  cmd("tumr.buildRelease", async () => {
    const folder = await pickFolder();
    if (folder) await tumrTask("Build the Release Files", ["build", "--release", folder], folder);
  });
  cmd("tumr.reload", () => reload("hot", "Reload"));
  cmd("tumr.restart", () => reload("restart", "Restart"));
  cmd("tumr.rebuild", () => reload("full", "Rebuild"));
  cmd("tumr.stop", async () => {
    if (await coreCall("Stop", "project.stop", {})) vscode.window.setStatusBarMessage("$(debug-stop) App stopped", 3000);
  });
  cmd("tumr.openPreview", async () => {
    if (await requireTumr()) PreviewPanel.show(context, getCore);
  });
  cmd("tumr.connectCopilot", async () => {
    const folder = await pickFolder();
    if (folder) await tumrTask("Connect Copilot", ["agent", "setup", "vscode", "--project", folder], folder);
  });
  cmd("tumr.locate", locate);
  // OPT-139: which part of the runtime takes how much of the PC
  cmd("tumr.load", async () => {
    const folder = await pickFolder();
    if (folder) await tumrTask("Memory and Processor Use", ["status"], folder);
  });
  cmd("tumr.menu", async () => {
    const items: (vscode.QuickPickItem & { id: string })[] = [
      { id: "tumr.run", label: "$(play) Run on Emulator" },
      { id: "tumr.runOnPhone", label: "$(device-mobile) Run on Phone…" },
      { id: "tumr.mate", label: "$(rocket) Open in TUMR Mate…", description: "without installing the app" },
      { id: "tumr.openPreview", label: "$(split-horizontal) Open Mobile Preview" },
      { id: "tumr.reload", label: "$(refresh) Reload (hot)" },
      { id: "tumr.restart", label: "$(debug-restart) Restart the App" },
      { id: "tumr.rebuild", label: "$(tools) Rebuild and Reinstall" },
      { id: "tumr.stop", label: "$(debug-stop) Stop the App" },
      { id: "tumr.test", label: "$(beaker) Run the Tests" },
      { id: "tumr.buildRelease", label: "$(package) Build the Release Files" },
      { id: "tumr.connectCopilot", label: "$(copilot) Connect Copilot (agent mode)" },
      { id: "tumr.load", label: "$(pulse) Memory and Processor Use" },
    ];
    const pick = await vscode.window.showQuickPick(items, { placeHolder: "Toolchain Universal Mobile Runtime" });
    if (pick) vscode.commands.executeCommand(pick.id);
  });

  // status bar and Problems: what runs, every 2 s while VS Code is focused
  let busy = false;
  const refresh = async () => {
    if (busy || !vscode.window.state.focused) return;
    const c = getCore();
    if (!c) {
      status.text = "$(device-mobile) Mobile: install the runtime";
      status.tooltip = "Toolchain Universal Mobile Runtime is not installed on this PC. Click to download it.";
      status.command = "tumr.downloadRuntime";
      return;
    }
    status.command = "tumr.menu";
    busy = true;
    try {
      const s = await c.call("project.status", {}, 15_000);
      const run = s?.run;
      const mine = run && (vscode.workspace.workspaceFolders ?? []).some((f) => samePath(f.uri.fsPath, run.project));
      vscode.commands.executeCommand("setContext", "tumr.running", !!mine);
      const now = statusText(s ?? {});
      status.text = now.text;
      status.tooltip = now.tooltip;
      if (vscode.workspace.getConfiguration("tumr").get<boolean>("problems", true) && mine) {
        const d = await c.call("diagnostics.list", { limit: 200 }, 15_000);
        publish(diagnostics, (d?.entries ?? []) as RuntimeProblem[], run.project);
      } else {
        diagnostics.clear();
      }
    } catch {
      status.text = "$(device-mobile) Mobile: Runtime Core not reachable";
    } finally {
      busy = false;
    }
  };
  const timer = setInterval(refresh, 2000);
  context.subscriptions.push({ dispose: () => clearInterval(timer) });
  refresh();
}

function samePath(a: string, b: string): boolean {
  const n = (p: string) => path.normalize(p).replace(/[\\/]+$/, "").toLowerCase();
  return n(a) === n(b);
}

function publish(collection: vscode.DiagnosticCollection, problems: RuntimeProblem[], project: string): void {
  const byFile = new Map<string, vscode.Diagnostic[]>();
  for (const p of problems) {
    const at = place(p, project);
    const file = at.file ?? project;
    const range = new vscode.Range(at.line, at.column, at.line, at.column + 1000);
    const sev =
      at.severity === "error"
        ? vscode.DiagnosticSeverity.Error
        : at.severity === "warning"
          ? vscode.DiagnosticSeverity.Warning
          : vscode.DiagnosticSeverity.Information;
    const d = new vscode.Diagnostic(range, at.message, sev);
    d.source = at.source;
    d.code = at.code;
    const list = byFile.get(file) ?? [];
    list.push(d);
    byFile.set(file, list);
  }
  collection.clear();
  for (const [file, list] of byFile) collection.set(vscode.Uri.file(file), list);
}

export function deactivate(): void {
  core?.dispose();
}
