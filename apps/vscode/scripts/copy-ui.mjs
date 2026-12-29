// Copies the desktop app's built UI (the same Preview component the desktop window shows) into
// media/ui, where the Mobile Preview panel loads it from. Build the UI first:
//   npm --prefix ../desktop/ui run build
import { cpSync, existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const DARK = ":root:has(body.vscode-dark, body.vscode-high-contrast:not(.vscode-high-contrast-light))";

/**
 * The desktop window follows Windows (`prefers-color-scheme`); the panel follows VS Code's own
 * theme, whose kind VS Code writes on the page's body. So each dark block becomes rules for it.
 */
export function followVsCode(css) {
  const block = /@media\s*\(prefers-color-scheme:\s*dark\)\s*\{/g;
  let out = "";
  let from = 0;
  for (let m = block.exec(css); m; m = block.exec(css)) {
    let depth = 1;
    let end = block.lastIndex;
    while (depth && end < css.length) depth += { "{": 1, "}": -1 }[css[end++]] ?? 0;
    const rules = css.slice(block.lastIndex, end - 1);
    if (/@/.test(rules)) throw new Error("a dark block with a nested at-rule: teach followVsCode about it");
    const scoped = rules.replace(/([^{}]+)(\{[^{}]*\})/g, (_, selectors, body) => {
      const each = selectors.split(",").map((s) => s.trim());
      return each.map((s) => (s === ":root" ? DARK : `${DARK} ${s}`)).join(",") + body;
    });
    out += css.slice(from, m.index) + scoped;
    from = block.lastIndex = end;
  }
  return out + css.slice(from);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const here = dirname(fileURLToPath(import.meta.url));
  const from = join(here, "..", "..", "desktop", "ui", "dist", "assets");
  const to = join(here, "..", "media", "ui");
  if (!existsSync(from)) {
    console.error(`missing ${from}: run \`npm --prefix apps/desktop/ui run build\` first`);
    process.exit(1);
  }
  rmSync(to, { recursive: true, force: true });
  // the main window's own faces are never used in the panel
  cpSync(from, to, { recursive: true, filter: (f) => !f.endsWith(".woff2") });
  for (const f of readdirSync(to).filter((f) => f.endsWith(".css"))) {
    const css = readFileSync(join(to, f), "utf8");
    const own = followVsCode(css);
    if (own === css) throw new Error(`${f}: no dark colours found`);
    writeFileSync(join(to, f), own);
  }
  console.log(`copied ${readdirSync(to).length} files to media/ui`);
}
