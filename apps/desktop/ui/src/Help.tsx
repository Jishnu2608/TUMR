// Help: the guides, the same steps as commands, and what to send when something is wrong.
import { useEffect, useState } from "react";
import { ArrowUpRight, Check, Copy, SquareTerminal } from "lucide-react";
import { call, openDocs, openTerminal, size, type DocsPage } from "./api";
import { baseName, type Journey, type Phase } from "./Journey";

/** A path as PowerShell takes it literally: in single quotes, unless it has plain characters only. */
export const quoted = (path: string): string => (/^[\w:\\./-]+$/.test(path) ? path : `'${path.replace(/['\u2018\u2019\u201a\u201b]/g, "$&$&")}'`);

type Line = [command: string, does: string];

function commandsOf(phase: Phase, fresh: boolean, j: Journey): Line[] {
  const at = j.path ? ` ${quoted(j.path)}` : "";
  const target = j.device === "mate" ? "phone" : j.device;
  switch (phase) {
    case "project":
      return fresh
        ? [["tumr create", "Asks for the framework, the name and the folder, then makes the project."]]
        : [
            [`tumr project${at}`, at ? "What TUMR found in this folder." : "What TUMR finds in the folder you are in."],
            [`tumr trust${at}`, "Lets TUMR build it. Only for projects you know."],
          ];
    case "device":
      return [
        ["tumr device list", "The phones and emulators TUMR sees now."],
        ["tumr device doctor", "Why a phone does not show up."],
        ...(j.device === "mate" ? ([["tumr mate pair", "Connects TUMR Mate on your phone over Wi-Fi."]] as Line[]) : []),
        [`tumr plan${at} --target ${target ?? "both"}`, `What it takes to run on ${target === "phone" ? "a phone" : target === "emulator" ? "the emulator" : "a phone and the emulator"}.`],
      ];
    case "tools":
      return [
        [`tumr plan${at}`, "What is here and what is missing. Installs nothing."],
        [`tumr install${at}`, "Installs what is missing, after you accept the licences."],
        ["tumr doctor", "Checks this PC."],
      ];
    case "run":
      return [
        ...(j.device === "phone" || j.device === "mate" ? ([["tumr device list", "Your phone's id. Add it to the next line as --device and the id; without it, the emulator is used."]] as Line[]) : []),
        [j.device === "mate" ? `tumr mate start${at}` : `tumr run${at}`, j.device === "mate" ? "Opens it in TUMR Mate and follows your changes." : "Builds, starts and follows your changes."],
        ["tumr problems", "What is wrong now, with file and line."],
        ["tumr run --stop", "Stops the app."],
        [`tumr build${at}`, "Makes a file of the app. Add --release for a store."],
        [`tumr test${at}`, "Runs the project's unit tests."],
      ];
    case "agent":
      return [
        [`tumr agent clients${at && ` --project${at}`}`, "The coding agents on this PC, and which are connected."],
        [`tumr agent setup claude-code${at && ` --project${at}`}`, "Connects Claude Code. Others: codex, grok-build, claude-desktop, vscode, antigravity."],
      ];
  }
}

function useCopy(): [string | null, (text: string) => void] {
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => {
    if (copied === null) return;
    const t = window.setTimeout(() => setCopied(null), 1800);
    return () => window.clearTimeout(t);
  }, [copied]);
  return [copied, (text) => void navigator.clipboard.writeText(text).then(() => setCopied(text), () => undefined)];
}

function CommandList({ lines }: { lines: Line[] }) {
  const [copied, copy] = useCopy();
  return (
    <ul className="commands">
      {lines.map(([command, does]) => (
        <li key={command}>
          <code>{command}</code>
          <button className="copy" onClick={() => copy(command)} aria-label={`Copy ${command}`}>
            {copied === command ? <><Check aria-hidden /> Copied</> : <><Copy aria-hidden /> Copy</>}
          </button>
          <p>{does}</p>
        </li>
      ))}
    </ul>
  );
}

function TerminalButton({ path }: { path: string }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <>
      <button className="secondary" onClick={() => { setError(null); openTerminal(path).catch((e) => setError(String(e))); }}>
        <SquareTerminal aria-hidden /> Open PowerShell{path ? ` in ${baseName(path)}` : ""}
      </button>
      {error && <p className="problem small" role="alert">{error}</p>}
    </>
  );
}

/** Under each step: the same thing as commands, for those who like them. */
export function Commands({ phase, fresh, journey }: { phase: Phase; fresh: boolean; journey: Journey }) {
  return (
    <details className="by-command">
      <summary>Prefer commands?</summary>
      <CommandList lines={commandsOf(phase, fresh, journey)} />
      <TerminalButton path={fresh ? "" : journey.path} />
    </details>
  );
}

const GUIDES: [DocsPage, string, string][] = [
  ["getting-started", "First setup", "From the install to your running app"],
  ["create-project", "New projects", "Flutter, Expo, React Native, Kotlin, Java"],
  ["phones", "Your phone", "Cable, USB debugging and what to do on the phone"],
  ["tumr-mate", "TUMR Mate", "All your projects in one app on the phone"],
  ["agents", "Coding agents", "Connect them, and how errors reach them"],
  ["web-apps", "Web apps", "Your site in Chrome on the device"],
  ["vscode", "VS Code", "The phone beside your code"],
  ["versions", "Versions", "Which Flutter, Expo, Kotlin and Node fit"],
  ["troubleshooting", "Troubleshooting", "Common messages and what helps"],
  ["privacy-and-security", "Privacy", "What stays on your PC, and who may do what"],
  ["cli-reference", "All commands", "Every tumr command with its options"],
];

/** What a report needs, without paths, names or device numbers. */
async function report(j: Journey): Promise<string> {
  const ask = (method: string, params = {}) => call<any>(method, params).catch(() => null);
  const [core, scan, session, problems] = await Promise.all([ask("core.info"), ask("env.scan"), ask("session.status"), ask("diagnostics.list", { limit: 1 })]);
  const h = scan?.host;
  const jdks = (scan?.jdks ?? []).filter((x: any) => x.is_jdk).map((x: any) => x.version ?? x.major);
  const tools = (scan?.tools ?? []).map((t: any) => `${t.name} ${t.version ?? "?"}`);
  return [
    `TUMR ${core?.version ?? "(version not known)"}${core ? "" : ", Runtime Core does not answer"}`,
    h && `Windows build ${h.windows_build}, ${size(h.ram_total_bytes)} memory, ${size(h.disk_free_bytes)} free, fast emulator: ${h.virtualization?.acceleration_available ? "yes" : "no"}`,
    (jdks.length || tools.length) && `Tools: ${[...jdks.map((v: string) => `JDK ${v}`), ...tools].join(", ")}`,
    `Runs on: ${j.device ?? "not chosen"}${j.missing === null ? "" : `, tools missing: ${j.missing}`}`,
    `Session: ${session?.session?.state ?? "none"}${session?.session?.profile ? ` (${session.session.profile})` : ""}${problems?.total ? `, problems: ${problems.total}` : ""}`,
  ].filter(Boolean).join("\n");
}

export function Help({ here, journey }: { here: [DocsPage, string, string] | null; journey: Journey }) {
  const [text, setText] = useState<string | null>(null);
  const [copied, copy] = useCopy();
  const open = (page: DocsPage, anchor?: string) => void openDocs(page, anchor).catch(() => undefined);
  useEffect(() => {
    let stop = false;
    report(journey).then((t) => !stop && setText(t));
    return () => { stop = true; };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <>
      <section>
        <h2>How can we help?</h2>
        <p className="why">The guides open in your browser. Everything else is right here.</p>
        {here && (
          <button className="here" onClick={() => open(here[0], here[1])}>
            <span>For the step you were on</span>
            <b>{here[2]}</b>
            <ArrowUpRight aria-hidden />
          </button>
        )}
        <ul className="guides">
          {GUIDES.map(([page, name, what]) => (
            <li key={page}>
              <button onClick={() => open(page)}><b>{name}</b><span>{what}</span></button>
            </li>
          ))}
        </ul>
      </section>
      <section>
        <h3>With commands</h3>
        <p className="muted">The same steps work in PowerShell. In the one you open here, <code>tumr</code> is ready to use.</p>
        <CommandList lines={[["tumr --help", "All commands."], ["tumr status", "Whether TUMR runs, and its version."]]} />
        <TerminalButton path={journey.path} />
      </section>
      <section>
        <h3>Something is wrong?</h3>
        <p className="muted">Copy this and add what you did and what you saw. It holds no paths, names or device numbers.</p>
        <pre className="report">{text ?? "Looking…"}</pre>
        <p className="report-do">
          <button className="secondary" disabled={!text} onClick={() => text && copy(text)}>{copied && copied === text ? <><Check aria-hidden /> Copied</> : <><Copy aria-hidden /> Copy</>}</button>
          <button className="secondary" onClick={() => open("report")}>Report a problem <ArrowUpRight aria-hidden /></button>
        </p>
      </section>
    </>
  );
}
