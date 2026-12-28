import Link from "next/link";
import { Puzzle } from "lucide-react";
import { Reveal } from "@/components/motion/Reveal";
import { mateIsOut } from "@/lib/docs";
import { SectionHead } from "./sections/SectionHead";
import { site } from "@/lib/site";

/* The VS Code extension on the home page. */

/** Six short points, so that the picture does the talking. The sixth changes with the release of TUMR Mate. */
const features = [
  { title: "Run it from the editor", body: "On the emulator or on your own phone, with one command." },
  { title: "A live phone beside your code", body: "Click, type, rotate it and take screenshots." },
  { title: "Save, and it is there", body: "Flutter and React Native apps update live. Kotlin and Java rebuild by themselves." },
  { title: "Errors in the Problems panel", body: "Build errors and crashes, with file and line." },
  { title: "Tools for Copilot", body: "Its agent sees the screen, taps and checks its own work." },
  mateIsOut
    ? { title: "TUMR Mate", body: "Opens the project on your phone without installing it." }
    : { title: "Fingerprint included", body: "A sensor appears on the phone when your app asks for one." },
];

/** R10: the second store (Grok Build, Windsurf and VSCodium install from Open VSX). */
function OpenVsxButton() {
  const o = site.vscode.openVsx;
  if (!o.published) return null;
  return (
    <a href={o.url} className="btn btn-secondary btn-lg" rel="noopener">
      Open VSX
    </a>
  );
}

/** The store button: a link once the extension is published, a labelled placeholder until then. */
export function MarketplaceButton({ className = "" }: { className?: string }) {
  const m = site.vscode.marketplace;
  if (m.published) {
    return (
      <a href={m.url} className={`btn btn-wrap btn-primary btn-lg ${className}`} rel="noopener">
        <Puzzle aria-hidden className="size-4" />
        Get it on the VS Code Marketplace
      </a>
    );
  }
  return (
    <span className={`btn btn-secondary btn-lg cursor-not-allowed opacity-70 ${className}`} aria-disabled="true" title="Not published yet">
      <Puzzle aria-hidden className="size-4" />
      VS Code Marketplace, coming soon
    </span>
  );
}

export function VsCode() {
  return (
    <section aria-labelledby="vscode-title" className="section border-t border-line" id="vscode">
      {/* the picture leads, as wide as the page, so its code and its errors can be read */}
      <Reveal className="wrap">
        <SectionHead
          id="vscode-title"
          label="VS Code"
          layout="split"
          title="Your Android app inside VS Code"
          lead="See the running app beside your code, and its errors where your compiler's already are."
        />
        <div className="mt-10 lg:mt-12" data-reveal>
          <EditorShot />
        </div>
        <ul className="mt-10 grid gap-x-10 gap-y-7 sm:grid-cols-2 lg:grid-cols-3" data-reveal>
          {features.map((f) => (
            <li key={f.title}>
              <h3 className="font-semibold text-ink">{f.title}</h3>
              <p className="mt-1 text-ink-2">{f.body}</p>
            </li>
          ))}
        </ul>
        <div className="mt-10 flex flex-wrap items-center gap-x-6 gap-y-4" data-reveal>
          <div className="flex flex-wrap gap-3">
            <MarketplaceButton />
            <OpenVsxButton />
          </div>
          <p className="t-desc">
            <Link className="link" href="/docs/guides/vscode/">
              VS Code guide
            </Link>
            {" · "}
            <Link className="link" href="/download/#vscode">
              VSIX file
            </Link>
            {" · "}
            <a className="link" href={`${site.repository}/tree/main/sample-app`} rel="noopener">
              Sample apps
            </a>
            <br />
            Works together with <Link className="link" href="/download/">TUMR for Windows</Link>.
          </p>
        </div>
      </Reveal>
    </section>
  );
}

/**
 * Real captures of VS Code with the extension (WEB-015, WEB-025): the sample Orrin in Flutter, in VS
 * Code's dark and light themes. The one for the page's theme shows; the other is not even loaded. On a
 * phone only the right half shows: the live preview.
 */
const alt =
  "VS Code with songs.dart in the editor. Line 73 is underlined in red and listed in the Problems panel below. Beside the code, the Mobile Preview says that the build failed, and the phone still plays Gymnopédie No. 1 in the last working version of the music player Orrin.";

function EditorShot() {
  return (
    <figure className="editor-shot">
      {(["light", "dark"] as const).map((theme) => (
        // eslint-disable-next-line @next/next/no-img-element -- static export, pre-sized WebP
        <img
          key={theme}
          src={`/images/vscode-preview-${theme}.webp`}
          width={2000}
          height={1251}
          loading="lazy"
          decoding="async"
          className={`aspect-[970/1251] h-auto w-full object-cover object-right sm:aspect-auto ${theme === "dark" ? "hidden dark:block" : "block dark:hidden"}`}
          alt={alt}
        />
      ))}
      <figcaption className="editor-shot-cap">Real capture: a mistake on line 73. The Problems panel names it, and the phone keeps playing the last working version.</figcaption>
    </figure>
  );
}
