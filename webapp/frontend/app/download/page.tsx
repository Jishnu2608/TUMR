import type { Metadata } from "next";
import Link from "next/link";
import { ChevronRight, Download, FileArchive, PackageCheck, Puzzle, Terminal } from "lucide-react";
import { MarketplaceButton } from "@/components/home/VsCode";
import { site } from "@/lib/site";
import { OsNotice } from "@/components/download/OsNotice";
import { Status } from "@/components/ui/Status";
import { CodeBlock } from "@/components/docs/CodeBlock";
import { fileLabel, formatSize, latestStable, loadManifest, sortReleases, type Release, type ReleaseFile } from "@/lib/releases";

export const metadata: Metadata = {
  title: "Download for Windows 11",
  description: "Download TUMR for Windows 11 x64: version, date, size, SHA-256 checksum and signature status of every file.",
};

const icons = { installer: PackageCheck, portable: FileArchive, cli: Terminal } as Record<string, typeof Download>;

function date(d: string) {
  return new Date(`${d}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}

export default function DownloadPage() {
  const manifest = loadManifest();
  const latest = latestStable(manifest);
  const older = sortReleases(manifest.releases).filter((r) => r !== latest);

  return (
    <div className="wrap pb-24 pt-14 md:pt-20">
      <header className="max-w-3xl">
        <p className="eyebrow">Download</p>
        <h1 className="t-page mt-5">Download for Windows 11</h1>
        <p className="t-lead mt-5">
          One per-user installer, no administrator rights. The toolchain itself downloads later, inside the app, after you approve the plan.
        </p>
        <p className="mt-6 text-sm font-medium text-ink">Requires Windows 11 x64, build 22000 or later.</p>
        <OsNotice />
        <p className="t-desc mt-4">
          Not sure which file you need (VS Code, Claude Code, Codex, a terminal)? See{" "}
          <Link className="link" href="/docs/which-path/">which path is for you</Link>.
        </p>
      </header>

      {latest ? <Latest release={latest} /> : <NoRelease />}

      <VsCodeExtension />

      <section aria-labelledby="archive-title" className="mt-20 border-t border-line pt-14">
        <h2 id="archive-title" className="t-sub">
          Earlier releases
        </h2>
        {older.length === 0 ? (
          <p className="t-desc mt-3">No earlier releases.</p>
        ) : (
          <div className="table-wrap mt-6" role="region" aria-label="Earlier releases, table" tabIndex={0}>
            <table className="w-full min-w-[36rem] text-left text-[0.95rem]">
              <thead>
                <tr className="border-b border-line-strong">
                  <th scope="col" className="t-label py-3 pr-6 font-medium">Version</th>
                  <th scope="col" className="t-label py-3 pr-6 font-medium">Date</th>
                  <th scope="col" className="t-label py-3 font-medium">Files</th>
                </tr>
              </thead>
              <tbody>
                {older.map((r) => (
                  <tr key={r.version} className="border-b border-line align-top">
                    <th scope="row" className="py-3 pr-6 font-mono font-semibold">{r.version}</th>
                    <td className="t-num py-3 pr-6 text-ink-2">{date(r.date)}</td>
                    <td className="py-3">
                      {r.files.map((f) => (
                        <a key={f.name} href={f.url} className="link mr-4 font-mono text-sm">
                          {f.name}
                        </a>
                      ))}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <p className="t-desc mt-6">
          What changed in each version: <Link className="link" href="/releases/">release notes</Link>.
        </p>
      </section>
    </div>
  );
}

function Latest({ release }: { release: Release }) {
  const installer = release.files.find((f) => f.kind === "installer") ?? release.files[0];
  const others = release.files.filter((f) => f !== installer);
  return (
    <>
      <section aria-labelledby="latest-title" className="mt-14 rounded-lg border border-line bg-surface p-6 shadow-1 sm:p-8">
        <div className="flex flex-wrap items-center gap-3">
          <Status kind="ok">Recommended</Status>
          <Status kind={release.signed ? "ok" : "warn"}>{release.signed ? "Code-signed" : "Not code-signed"}</Status>
          {!release.signed && (
            <span className="t-desc">
              Windows may show a warning. Choose <strong>More info</strong>, then <strong>Run anyway</strong>.{" "}
              <a className="link" href="#verify">Verify this file</a>
            </span>
          )}
        </div>
        <h2 id="latest-title" className="t-section mt-5">
          {fileLabel.installer.title} <span className="font-mono text-ink-2">{release.version}</span>
        </h2>
        <p className="t-body mt-3 max-w-2xl">{fileLabel.installer.detail}</p>
        <FileFacts file={installer} release={release} />

        <div className="mt-8 rounded-md border border-line bg-bg-alt p-5">
          <p className="font-semibold text-ink">Licence</p>
          <p className="t-desc mt-2">
            The runtime is licensed under the{" "}
            <a className="link" href={`${site.repository}/blob/main/LICENSE`} rel="noreferrer">Apache License 2.0</a>. The components the app installs come with their own licences,
            which the setup wizard shows you one by one before anything downloads. The ones shipped inside the app are on the{" "}
            <Link className="link" href="/licences/">licences page</Link>.
          </p>
        </div>

        <div className="mt-6 flex flex-wrap items-center gap-4">
          <a className="btn btn-wrap btn-primary min-h-12 px-5 text-base" href={installer.url} download>
            <Download aria-hidden className="size-4" />
            Download {installer.name}
          </a>
        </div>
        <VerifyFile file={installer} id="verify" />
      </section>

      <section aria-labelledby="alt-title" className="mt-14">
        <h2 id="alt-title" className="t-sub">
          Other files in {release.version}
        </h2>
        <ul className="mt-6 grid gap-4 md:grid-cols-2">
          {others.map((f) => {
            const Icon = icons[f.kind] ?? FileArchive;
            const label = fileLabel[f.kind] ?? { title: f.kind, detail: "" };
            return (
              <li key={f.name} className="flex min-w-0 flex-col rounded-lg border border-line bg-surface p-6">
                <Icon aria-hidden className="size-5 text-icon" strokeWidth={1.75} />
                <h3 className="mt-4 font-semibold text-ink">{label.title}</h3>
                <p className="t-desc mt-2 flex-1">{label.detail}</p>
                <FileFacts file={f} release={release} compact />
                <a href={f.url} download className="btn btn-wrap btn-secondary mt-5 self-start">
                  <Download aria-hidden className="size-4" />
                  Download {f.name}
                </a>
                <VerifyFile file={f} />
              </li>
            );
          })}
        </ul>
      </section>
    </>
  );
}

function FileFacts({ file, release, compact }: { file: ReleaseFile; release: Release; compact?: boolean }) {
  const rows: [string, React.ReactNode][] = [
    ["Version", <span key="v" className="font-mono">{release.version}</span>],
    ["Released", date(release.date)],
    ["Size", formatSize(file.size)],
    ["Operating system", `Windows 11 x64 (build ${release.min_windows_build}+)`],
  ];
  return (
    <dl className={compact ? "mt-4 grid gap-1.5 text-sm" : "mt-6 grid gap-x-8 gap-y-3 text-[0.95rem] sm:grid-cols-2 lg:grid-cols-4"}>
      {rows.map(([k, v]) => (
        <div key={k} className={compact ? "flex justify-between gap-4" : ""}>
          <dt className="t-label">{k}</dt>
          <dd className={compact ? "t-num text-ink" : "t-num mt-1 font-medium text-ink"}>{v}</dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * The checksum and the command that compares it, closed until someone wants it. No script: a link
 * to `id` (inside the closed part) makes the browser open it and scroll there (an opening animation from height 0 stops the scroll).
 */
function VerifyFile({ file, id }: { file: ReleaseFile; id?: string }) {
  return (
    <details className="group mt-5 border-t border-line">
      <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 pt-2 text-sm font-medium text-ink-2 transition-colors hover:text-ink [&::-webkit-details-marker]:hidden">
        <ChevronRight aria-hidden className="size-4 shrink-0 transition-transform group-open:rotate-90" />
        Verify this file<span className="sr-only">: {file.name}</span>
      </summary>
      <div id={id} className="grid scroll-mt-32 gap-3 pb-1 pt-2 [&>*]:min-w-0">
        <CodeBlock data-language="SHA-256" className="whitespace-pre-wrap break-all">
          <code>{file.sha256}</code>
        </CodeBlock>
        <p className="t-desc">
          Or let PowerShell compare it, in the folder with the file. <strong>True</strong> means it is the published file. On <strong>False</strong>,
          delete it and download it again.
        </p>
        <CodeBlock data-language="powershell">
          <code>{`(Get-FileHash ".\\${file.name}").Hash -eq "${file.sha256}"`}</code>
        </CodeBlock>
      </div>
    </details>
  );
}

/** The VS Code extension, from the Marketplace (once published) or as a .vsix file. */
function VsCodeExtension() {
  const ovsx = site.vscode.openVsx;
  return (
    <section id="vscode" aria-labelledby="vscode-dl-title" className="mt-20 grid gap-8 border-t border-line pt-14 lg:grid-cols-12">
      <div className="min-w-0 lg:col-span-4">
        <Puzzle aria-hidden className="size-5 text-icon" strokeWidth={1.75} />
        <h2 id="vscode-dl-title" className="t-sub mt-4">
          VS Code extension
        </h2>
        <p className="t-desc mt-3">
          Run on the emulator or your phone, its screen in a Mobile Preview panel, runtime problems in the Problems panel, and Copilot agent mode. For
          Kotlin, Java, Flutter and React Native. Needs the runtime installed (above).
        </p>
        <p className="mt-4">
          <Link className="link" href="/docs/guides/vscode/">VS Code guide</Link>
        </p>
      </div>
      <div className="min-w-0 lg:col-span-8">
        <div className="flex flex-wrap items-center gap-3">
          <MarketplaceButton />
          {ovsx.published ? (
            <a className="btn btn-secondary btn-lg" href={ovsx.url} rel="noopener">Open VSX</a>
          ) : (
            <span className="btn btn-secondary btn-lg cursor-not-allowed opacity-70" aria-disabled="true">Open VSX · coming soon</span>
          )}
        </div>
        <div className="mt-6 flex flex-wrap items-center gap-3">
          {site.vscode.marketplace.published ? (
            <Status kind="ok">On the VS Code Marketplace (preview)</Status>
          ) : (
            <Status kind="info">Coming soon to the Marketplace</Status>
          )}
          <span className="t-desc">Extension ID <code>{site.vscode.id}</code></span>
        </div>
        {site.vscode.marketplace.published ? (
          <>
            <p className="t-body mt-6">
              In VS Code: Extensions, search <strong>Toolchain Universal Mobile Runtime</strong>, Install. Or from a terminal:
            </p>
            <CodeBlock data-language="powershell">
              <code>{`code --install-extension ${site.vscode.id}`}</code>
            </CodeBlock>
            <p className="t-desc mt-3">
              Then open your app&apos;s folder and click <strong>Mobile</strong> in the status bar. VS Code updates the extension by itself.
              Grok Build, Windsurf and VSCodium install it the same way from Open VSX.
            </p>
          </>
        ) : (
          <>
            <p className="t-body mt-6">
              Until the listing is live, install the <code>{site.vscode.vsix}</code> file. It will be attached to each release next to the
              installer; you can also build it from the repository (<code>npm --prefix apps/vscode run package</code>).
            </p>
            <CodeBlock data-language="powershell">
              <code>{`code --install-extension ${site.vscode.vsix}`}</code>
            </CodeBlock>
            <p className="t-desc mt-3">
              Or in VS Code: Extensions › … › Install from VSIX…. Then open your app&apos;s folder and click <strong>Mobile</strong> in the
              status bar.
            </p>
          </>
        )}
      </div>
    </section>
  );
}

function NoRelease() {
  return (
    <section aria-labelledby="none-title" className="mt-14 rounded-lg border border-dashed border-line-strong bg-bg-alt p-6 sm:p-10">
      <Status kind="info">Coming soon</Status>
      <h2 id="none-title" className="t-section mt-5 max-w-2xl">
        The first release is on its way
      </h2>
      <p className="t-body mt-4 max-w-2xl">
        The installer, a portable ZIP and a command-line ZIP will be published here and on the project&apos;s GitHub Releases page. Each
        release lists the file size, the SHA-256 checksum and the supported Windows build, from the same manifest the app&apos;s updater
        reads.
      </p>
      <p className="mt-8 font-semibold text-ink">Each release will show</p>
      <ul className="mt-3 grid gap-2 text-[0.95rem] text-ink-2 sm:grid-cols-2 lg:grid-cols-3">
        {["Version and release date", "File size", "SHA-256 checksum", "Signature status", "Supported Windows build", "Installer, portable ZIP and command-line ZIP"].map((x) => (
          <li key={x} className="flex items-center gap-2">
            <span aria-hidden className="size-1.5 rounded-full bg-ink-3" />
            {x}
          </li>
        ))}
      </ul>
      <div className="mt-8 flex flex-wrap gap-3">
        <Link href="/docs/requirements/" className="btn btn-secondary">Check the requirements</Link>
        <Link href="/releases/" className="btn btn-ghost">See releases</Link>
      </div>
    </section>
  );
}
