// Takes the pictures of the user guide from the desktop app's own pages, with sample data:
//   node scripts/guide-images.mjs [name …]
// Run it after a change of the setup or the Agent step. (preview-problems.png shows a running app and is
// taken by hand.) Needs Node 22, Chrome or
// Edge, and `npm --prefix apps/desktop/ui ci` once. Writes docs/user/images/*.png (twice the size,
// sharp on scaled screens). A picture whose page has changed too much stops the script by name.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const PAGE = "http://127.0.0.1:27309/";
const browser = ["C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// steps in the page: `press` clicks the first button that starts with the text
const HELP = `
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const find = (t) => [...document.querySelectorAll("button")].find((b) => b.textContent.trim().startsWith(t) && !b.disabled);
  const press = async (t) => { for (let i = 0; i < 200; i++) { const b = find(t); if (b) { b.click(); await wait(500); return; } await wait(100); } throw new Error("no button: " + t); };
`;
// `step`: the setup opens there, as after a restart of the app; without one it is the home screen
const PICTURES = {
  "home": { query: "?idle=1&ready=1", act: `await wait(2500);` },
  "wizard-runon": { step: "target", act: `await wait(1000);` },
  "wizard-plan": { step: "plan", act: `await wait(1500);` },
  "wizard-run": { query: "?ready=1", step: "run", act: `await press("Run the app"); await wait(2500);` },
  "wizard-agent": { step: "agents", act: `await wait(1500);` },
};

const profile = mkdtempSync(join(tmpdir(), "guide-images-"));
const vite = spawn(process.execPath, [join(root, "apps/desktop/ui/node_modules/vite/bin/vite.js"), "--port", "27309", "--strictPort", "--host", "127.0.0.1"], { cwd: join(root, "apps/desktop/ui"), stdio: "ignore" });
const chrome = spawn(browser, ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--remote-debugging-port=27310", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
let failed = 0;
try {
  for (let i = 0; ; i++) {
    const up = await Promise.all([fetch(PAGE), fetch("http://127.0.0.1:27310/json")]).then(() => true, () => false);
    if (up) break;
    if (i > 100) throw new Error("the page or the browser did not start");
    await wait(200);
  }
  const wanted = process.argv.slice(2);
  for (const [name, p] of Object.entries(PICTURES)) {
    if (wanted.length && !wanted.includes(name)) continue;
    const tab = await (await fetch("http://127.0.0.1:27310/json/new?about:blank", { method: "PUT" })).json();
    const ws = new WebSocket(tab.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    const waiting = new Map();
    let id = 0;
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      waiting.get(m.id)?.(m);
    };
    const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
    await send("Emulation.setDeviceMetricsOverride", { width: 1120, height: 760, deviceScaleFactor: 2, mobile: false });
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }, { name: "prefers-reduced-motion", value: "reduce" }] });
    // each picture starts as on a new PC
    await send("Storage.clearDataForOrigin", { origin: PAGE.slice(0, -1), storageTypes: "all" });
    await send("Page.navigate", { url: PAGE + (p.query ?? "") });
    await wait(2500);
    // a job in the saved state is what opens the setup instead of the home screen
    const saved = JSON.stringify(JSON.stringify({ step: p.step, projectPath: "D:\\Work\\my-app", jobId: "guide" }));
    if (p.step) await send("Runtime.evaluate", { expression: `localStorage.setItem("tumr-wizard", ${saved})` });
    await send("Page.reload");
    // the first page after a change takes longer
    for (let i = 0; i < 100; i++) {
      await wait(200);
      const ready = await send("Runtime.evaluate", { expression: `!!document.head && document.querySelectorAll("button").length > 2` });
      if (ready.result?.result?.value) break;
    }
    await wait(800);
    const r = await send("Runtime.evaluate", {
      expression: `(async () => { const s = document.createElement("style"); s.textContent = ".demo, .approvals, .ap { display: none !important }"; document.head.append(s); ${HELP}if (!document.querySelector("${p.step ? ".path [aria-current]" : ".hero-name"}")) throw new Error("the page did not open"); ${p.act} document.activeElement?.blur(); await wait(400); })()`,
      awaitPromise: true,
    });
    const error = r.result?.exceptionDetails?.exception?.description;
    const shot = await send("Page.captureScreenshot", { format: "png" });
    const to = error ? join(tmpdir(), `${name}-failed.png`) : join(root, "docs/user/images", `${name}.png`);
    writeFileSync(to, Buffer.from(shot.result.data, "base64"));
    console.log(error ? `${name}: ${error.split("\n")[0]} (${to})` : `${name}: done`);
    if (error) failed++;
    ws.close();
    await fetch(`http://127.0.0.1:27310/json/close/${tab.id}`);
  }
} finally {
  vite.kill();
  chrome.kill();
  await wait(800);
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {
    /* the browser still ends; Windows clears the folder for temporary files */
  }
}
process.exit(failed ? 1 : 0);
