import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { test } from "node:test";
import { isAppFolder, refusalText } from "../apps";

test("a refused method asks for a newer runtime", () => {
  assert.match(refusalText("method 'device.list' is not available to the VS Code extension"), /tumr update/);
  assert.equal(refusalText("no device is running"), "no device is running");
});

test("app folders are told apart from other JavaScript projects", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "tumr-app-"));
  try {
    const write = (f: string, t: string) => fs.writeFileSync(path.join(dir, f), t);
    write("package.json", JSON.stringify({ dependencies: { lodash: "1" } }));
    assert.equal(isAppFolder(dir), false, "a library is not an app");
    write("package.json", JSON.stringify({ dependencies: { "react-native": "0.80" } }));
    assert.equal(isAppFolder(dir), true);
    write("package.json", JSON.stringify({ devDependencies: { vite: "7" } }));
    assert.equal(isAppFolder(dir), true, "a web app");
    fs.rmSync(path.join(dir, "package.json"));
    write("index.html", "<!doctype html>");
    assert.equal(isAppFolder(dir), true, "a plain web page");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
