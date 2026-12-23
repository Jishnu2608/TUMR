import { Plug } from "lucide-react";
import links from "@/content/agent-links.json";

/**
 * One-click install (CON-006): the links hold no user name or full path, so one link fits every PC
 * with TUMR in its default folder. They are made and checked by `apps/cli/src/agent_setup.rs`
 * (test `site_install_links_are_current`); do not edit the JSON by hand.
 */
export function AgentLinks() {
  return (
    <section aria-labelledby="one-click" className="mt-8 max-w-[var(--reading-max)] rounded-md border border-line bg-surface p-5 sm:p-6">
      <h2 id="one-click" className="text-lg font-semibold text-ink">Add TUMR with one click</h2>
      <p className="mt-2 text-ink-2">
        Install TUMR on this PC and open it once. Then press the button for your editor: it shows the <code className="font-mono text-[0.9em]">tumr</code> server
        and asks before adding it.
      </p>
      <div className="mt-5 flex flex-col gap-3 sm:flex-row sm:flex-wrap">
        <a href={links.vscode} className="btn btn-wrap btn-primary">
          <Plug aria-hidden className="size-4" />
          Add to VS Code
        </a>
        <a href={links.cursor} className="btn btn-wrap btn-secondary">
          <Plug aria-hidden className="size-4" />
          Add to Grok Build (Cursor)
        </a>
      </div>
      <p className="mt-4 text-sm text-ink-2">
        Claude Code, Codex and Antigravity: <a className="link" href="#install-a-plugin-the-easy-way">install the plugin</a>. For VS Code, also run{" "}
        <code className="font-mono text-[0.95em]">tumr agent setup vscode</code> once: then errors of your app go back to Copilot by themselves.
      </p>
    </section>
  );
}
