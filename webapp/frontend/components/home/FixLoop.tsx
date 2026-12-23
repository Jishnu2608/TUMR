import type { ReactNode } from "react";

/**
 * WEB-015b: the agent fix loop as it happened, not as a drawing. One run of 2026-12-23: Claude
 * Code (Haiku 5.5) on a copy of the Kotlin sample, on the emulator, with TUMR's stop hook. The
 * crash was planted: a key without a name for screen readers. All quoted words are from the run's
 * record; "…" marks what was left out. Plain HTML: readable without JavaScript, nothing moves.
 */
export function FixLoop() {
  return (
    <div className="mt-20 border-t border-line pt-14" data-reveal>
      <h3 className="t-sub text-ink">Stages seven and eight, from a real run</h3>
      <p className="t-body mt-3 max-w-[44rem]">
        We planted a crash in the sample calculator and asked Claude Code for something else. The words below are its own and the runtime&apos;s,
        shortened. The whole run took one minute.
      </p>

      <div className="mt-10 grid gap-10 lg:grid-cols-12 lg:gap-10">
        <ol className="min-w-0 border-t border-line lg:col-span-8">
          <Step n={1} title="Claude Code finishes its task">
            <Quote who="You">Make the = key blue.</Quote>
            <Quote who="Claude Code">
              The <code>=</code> key is now blue (<code>#0A84FF</code>) instead of green. … I haven&apos;t built or run the app, so I haven&apos;t
              seen it on a device.
            </Quote>
          </Step>
          <Step n={2} title="The runtime builds it, sees the crash and hands it back">
            <Quote who="Runtime" mono>
              crash at app/src/main/kotlin/…/SpokenNames.kt:17: java.util.NoSuchElementException: Key x² is missing in the map.
            </Quote>
            <p className="t-desc mt-3">The code compiles; the app closes as soon as it starts. Claude Code had not opened this file.</p>
          </Step>
          <Step n={3} title="Claude Code fixes it">
            <Quote who="Claude Code">
              The map has no entry for <code>x²</code>, which is a key on the keypad, so <code>getValue</code> throws. I&apos;ll add the missing
              entry.
            </Quote>
            <Quote who="SpokenNames.kt" mono>
              <span className="block">- &quot;%&quot; to &quot;percent&quot;,</span>
              <span className="block">+ &quot;x²&quot; to &quot;square&quot;,</span>
            </Quote>
          </Step>
          <Step n={4} title="The app runs, and only then Claude Code stops">
            <Quote who="Runtime" mono>
              {'{ "status": "ready", "app_alive": true, "problems": [] }'}
            </Quote>
            <p className="t-desc mt-3">28 seconds from the report to here, with the build and a look at the phone&apos;s screen.</p>
          </Step>
        </ol>

        <figure className="mx-auto w-full max-w-[15rem] lg:col-span-3 lg:col-start-10 lg:mx-0">
          {/* eslint-disable-next-line @next/next/no-img-element -- static export, pre-sized WebP */}
          <img
            src="/images/fix-loop-calculator.webp"
            width={540}
            height={1200}
            loading="lazy"
            decoding="async"
            className="block h-auto w-full rounded-lg border border-line"
            alt="The sample calculator running on the emulator after the fix, with the new x² key in the top row and a blue = key"
          />
          <figcaption className="t-desc mt-3">Real capture after the fix: the x² key that crashed the app, and the blue = key.</figcaption>
        </figure>
      </div>

      {/* the control over the loop (LOOP-07, LOOP-09), new in 0.1.40 */}
      <div className="mt-12 grid gap-x-10 gap-y-3 lg:grid-cols-12">
        <h4 className="t-sub text-ink lg:col-span-4">You control the loop</h4>
        <div className="min-w-0 lg:col-span-8">
          <p className="t-body text-ink-2">
            Set it to Auto, Ask me or Off for each agent. The loop belongs to your prompt: it runs until the task is done and the app is clean, and
            stops by itself if the agent goes in circles. It works with Claude Code, Codex, Grok Build, Antigravity and
            VS Code.
          </p>
          <p className="mt-4 font-mono text-[0.9375rem] text-ink [overflow-wrap:anywhere]">tumr agent loop claude-code --mode ask</p>
        </div>
      </div>
    </div>
  );
}

function Step({ n, title, children }: { n: number; title: string; children: ReactNode }) {
  return (
    <li className="grid gap-x-6 gap-y-2 border-b border-line py-6 sm:grid-cols-[2rem_minmax(0,1fr)]">
      <span aria-hidden className="font-mono text-sm tabular-nums leading-7 text-ink-2">
        {n}
      </span>
      <div className="min-w-0">
        <h4 className="text-[1.0625rem] font-medium leading-7 tracking-tight text-ink">{title}</h4>
        {children}
      </div>
    </li>
  );
}

function Quote({ who, mono = false, children }: { who: string; mono?: boolean; children: ReactNode }) {
  return (
    <div className="mt-3 grid gap-x-4 gap-y-1 sm:grid-cols-[8.5rem_minmax(0,1fr)]">
      <span className="t-meta leading-6 text-ink-2">{who}</span>
      <blockquote className={mono ? "min-w-0 font-mono text-sm leading-6 text-ink [overflow-wrap:anywhere]" : "min-w-0 leading-6 text-ink"}>
        {children}
      </blockquote>
    </div>
  );
}
