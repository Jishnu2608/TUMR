import assert from "node:assert/strict";
import * as path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

test("the panel's dark colours follow VS Code's theme, not Windows'", async () => {
  // a real import(): TypeScript would turn it into require(), which cannot load the script
  const load = new Function("u", "return import(u)") as (u: string) => Promise<{ followVsCode(css: string): string }>;
  const { followVsCode } = await load(pathToFileURL(path.join(__dirname, "..", "..", "scripts", "copy-ui.mjs")).href);
  const css = ":root{--a:#fff}@media (prefers-color-scheme:dark){:root{--a:#000}.stage .blob,.x{opacity:.5}}.y{color:red}";
  const own = followVsCode(css);
  assert.ok(!own.includes("prefers-color-scheme"));
  assert.ok(own.startsWith(":root{--a:#fff}:root:has(body.vscode-dark"));
  assert.match(own, /vscode-dark[^{]*\) \.stage \.blob,:root:has\([^{]*\) \.x\{opacity:\.5\}/);
  assert.ok(own.endsWith(".y{color:red}"));
  assert.equal(followVsCode(".y{color:red}"), ".y{color:red}");
});
