import { Check, Hand, RotateCcw } from "lucide-react";
import { Reveal } from "@/components/motion/Reveal";
import { LoopDemo } from "./loop/LoopDemo";
import { steps } from "./loop/loop-data";
import { SectionHead } from "./sections/SectionHead";

/**
 * WEB-022: the agent fix loop as a scene, from one recorded run (see `loop/loop-data.ts`). Three
 * parts: the agent, TUMR, the device. The words and the three device pictures are the run's own.
 */
export function FixLoop() {
  return (
    <section id="fix-loop" aria-labelledby="loop-title" className="section band loop-band">
      <Reveal className="wrap">
        <SectionHead
          id="loop-title"
          label="Agent loop"
          layout="split"
          title="Your agent keeps going until the app runs"
          lead="The agent writes the code. TUMR runs it on an Android device and sends every failure back, until the app is healthy."
        />
      </Reveal>

      <div className="wrap mt-12 lg:mt-14">
        <LoopDemo
          exits={
            <div>
              <h3 className="t-sub">What ends the loop</h3>
              <ul className="loop-exits">
                <li data-exit="clean">
                  <Check aria-hidden className="loop-exit-icon" />
                  <span>
                    <strong>The app is healthy.</strong> It builds, it runs and no problem is open.
                  </span>
                </li>
                <li>
                  <Hand aria-hidden className="loop-exit-icon" />
                  <span>
                    <strong>It needs you.</strong> The agent ends its turn without changing a file, or you answer Deny.
                  </span>
                </li>
                <li>
                  <RotateCcw aria-hidden className="loop-exit-icon" />
                  <span>
                    <strong>It gets nowhere.</strong> The same problem five times in a row, problems that go in circles, or ten rounds for one prompt.
                  </span>
                </li>
              </ul>
            </div>
          }
        />
        <noscript>
          <ol className="mt-8 grid gap-4">
            {steps.map((s) => (
              <li key={s.id} className="border-t border-line pt-4">
                <h3 className="t-sub">{s.title}</h3>
                <p className="t-body mt-1 text-ink-2">{s.why}</p>
                {s.record && <p className="mt-2 font-mono text-sm [overflow-wrap:anywhere]">{s.record.text}</p>}
                {s.diff && <pre className="mt-2 font-mono text-sm">{s.diff.lines.join("\n")}</pre>}
              </li>
            ))}
          </ol>
        </noscript>

        {/* the control over the loop (LOOP-07, LOOP-09) */}
        <div className="loop-policy">
          <div>
            <h3 className="t-sub">You set how far it goes</h3>
            <p className="t-desc mt-2">For each agent: Claude Code, Codex, Grok Build, Antigravity and VS Code.</p>
          </div>
          <dl>
            <div>
              <dt>Auto</dt>
              <dd>Sends the agent back by itself.</dd>
            </div>
            <div>
              <dt>Ask me</dt>
              <dd>Asks you before each round.</dd>
            </div>
            <div>
              <dt>Off</dt>
              <dd>Lists the problems, sends nothing.</dd>
            </div>
          </dl>
          <p className="loop-policy-cmd">tumr agent loop claude-code --mode ask</p>
        </div>
      </div>
    </section>
  );
}
