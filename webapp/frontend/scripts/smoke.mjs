// R0 safety net for the redesign (frontend_enhancements.md): checks the built static site in
// `out/` for the functionality every phase must keep. Run after `npm run build`.
// Exit code 1 lists what is missing.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const out = join(process.cwd(), "out");
const fail = [];
const read = (p) => readFileSync(join(out, p), "utf8");
const check = (ok, what) => {
  if (!ok) fail.push(what);
};

// routes
const routes = [
  "index.html",
  "download/index.html",
  "releases/index.html",
  "docs/index.html",
  "docs/getting-started/index.html",
  "docs/reference/mcp/index.html",
  "docs/guides/vscode/index.html",
  "security/index.html",
  "privacy/index.html",
  "pair/index.html",
  "licences/index.html",
  "open-source/index.html",
  "404.html",
  "search-index.json",
];
for (const r of routes) check(existsSync(join(out, r)), `route missing: ${r}`);
if (fail.length) report();

// hosting: Cloudflare reads the header rules from the build output
check(existsSync(join(out, "_headers")), "_headers missing: no caching and security headers on Cloudflare");

const home = read("index.html");

// search engines (DEC-045): each page may be listed, names its own address and is in the sitemap
const base = read("robots.txt").match(/^Sitemap: (https:\/\/[^/\s]+)\/sitemap\.xml$/m)?.[1];
check(base, "robots.txt does not name the sitemap");
const titles = new Set();
const listed = new Set([...read("sitemap.xml").matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]));
const built = readdirSync(out, { recursive: true })
  .map((p) => `/${String(p).replaceAll("\\", "/")}`)
  .filter((p) => p.endsWith("/index.html") && !/^\/(404|_not-found|pair)\//.test(p));
for (const p of built) {
  const url = base + p.replace(/index\.html$/, "");
  const html = read(p);
  check(listed.delete(url), `not in sitemap.xml: ${url}`);
  check(html.includes(`<link rel="canonical" href="${url}"/>`), `wrong or missing canonical link: ${p}`);
  check(!/<meta name="robots"[^>]*noindex/.test(html), `search engines are kept out of ${p}`);
  // what a search result or a shared link shows
  const meta = (attribute, name) => html.match(new RegExp(`<meta ${attribute}="${name}" content="([^"]*)"`))?.[1] ?? "";
  const title = html.match(/<title>([^<]*)<\/title>/)?.[1] ?? "";
  const text = meta("name", "description");
  check(title.includes("TUMR") && title.length <= 65, `title without TUMR or longer than 65: ${p} (${title})`);
  check(!titles.has(title), `two pages with the title: ${title}`);
  titles.add(title);
  check(text.length >= 60 && text.length <= 165, `description of ${text.length} characters, not 60 to 165: ${p}`);
  check(meta("property", "og:title") && meta("property", "og:url") === url, `shared links of ${p} have no title or a wrong address`);
  const picture = meta("property", "og:image").replace(base, "").split("?")[0];
  check(picture && existsSync(join(out, picture)), `shared links of ${p} have no picture: ${picture}`);
  for (const m of html.matchAll(/<script type="application\/ld\+json">(.*?)<\/script>/gs)) {
    try {
      JSON.parse(m[1]);
    } catch {
      check(false, `unreadable structured data: ${p}`);
    }
  }
}
check(/"@type":"SoftwareApplication"/.test(home), "the homepage does not tell search engines about the application");
// what answer engines read: the definition, the questions as data, the docs as plain text
check(/TUMR is a free, open source runtime for Windows 11/.test(home), "the homepage does not say what TUMR is");
check(/"@type":"FAQPage"/.test(home), "the homepage's questions are not given as data");
for (const p of built.filter((p) => p.startsWith("/docs/") && p !== "/docs/index.html")) {
  const md = p.replace("/docs/", "markdown/").replace("/index.html", ".md");
  check(existsSync(join(out, md)) && read(p).includes(`type="text/markdown"`), `no Markdown text for ${p}`);
  if (existsSync(join(out, md))) check(!/^<[A-Z]/m.test(read(md).replace(/```[\s\S]*?```/g, "")), `page components left in ${md}`);
}
const indexNow = readFileSync(join(process.cwd(), "scripts", "indexnow.mjs"), "utf8").match(/key = "(\w+)"/)?.[1];
check(existsSync(join(out, `${indexNow}.txt`)), "the key file of IndexNow is missing");
for (const f of ["favicon.ico", "icon-192.png", "icon.svg", "apple-icon.png", "llms.txt", "llms-full.txt", "images/share.png"]) check(existsSync(join(out, f)), `missing: ${f}`);
// Google Search Console: the owner's file must stay, at its exact address, or Google drops the site's owner
const google = "googlebc32f6a84f33bab9";
check(existsSync(join(out, `${google}.html`)) && read("_redirects").includes(`/${google}.html /${google} 200`), "Google's verification file is missing or redirected");
check(existsSync(join(out, "BingSiteAuth.xml")), "Bing Webmaster Tools' verification file is missing");
// the page behind a pairing code (MATE-101): only for a phone that scanned one
check(/<meta name="robots" content="noindex/.test(read("pair/index.html")), "the pairing page may be listed");
check(listed.size === 0, `sitemap.xml lists pages that do not exist: ${[...listed].join(", ")}`);
check(/<meta name="robots" content="noindex/.test(read("404.html")), "the 404 page may be listed");

// theme script runs before paint, theme toggle and skip link exist
check(/localStorage\.getItem\("theme"\)/.test(home), "no-flash theme script missing");
check(/Switch to (dark|light) theme|aria-label="[^"]*theme/i.test(home), "theme toggle missing");
check(/href="#main"/.test(home), "skip link missing");

// navigation and footer links
for (const href of ["/docs/getting-started/", "/download/", "/releases/", "/security/", "/privacy/", "/licences/", "/open-source/"]) {
  check(home.includes(`href="${href}"`), `link missing on the homepage: ${href}`);
}

// homepage sections (headings referenced by aria-labelledby)
for (const id of ["hero-title", "pillars-title", "how-title", "loop-title", "frameworks-title", "agents-title", "vscode-title", "arch-title", "privacy-title", "oss-title", "faq-title", "close-title"]) {
  check(home.includes(`id="${id}"`), `homepage section missing: ${id}`);
}

// MCP catalogue: every tool from content/mcp-tools.json is listed on the homepage
const tools = JSON.parse(readFileSync(join(process.cwd(), "content", "mcp-tools.json"), "utf8"));
for (const t of tools) check(home.includes(t.name), `MCP tool missing on the homepage: ${t.name}`);

// download logic: the latest stable installer from the manifest is linked with its checksum
const manifest = JSON.parse(readFileSync(join(process.cwd(), "content", "releases.json"), "utf8").replace(/^﻿/, ""));
const stable = manifest.releases.filter((r) => r.channel === "stable");
if (stable.length) {
  const latest = stable.sort((a, b) => b.version.localeCompare(a.version, undefined, { numeric: true }))[0];
  const installer = latest.files.find((f) => f.kind === "installer");
  const dl = read("download/index.html");
  check(dl.includes(installer.url), `download page lacks the ${latest.version} installer link`);
  check(dl.includes(installer.sha256), `download page lacks the ${latest.version} installer SHA-256`);
  check(home.includes("Download for Windows"), "homepage CTA does not offer the download");
}

// VS Code store links
const site = readFileSync(join(process.cwd(), "lib", "site.ts"), "utf8");
for (const store of ["marketplace", "openVsx"]) {
  const m = site.match(new RegExp(`${store}: \\{\\s*url: "([^"]+)",\\s*published: (true|false)`));
  if (m && m[2] === "true") check(read("download/index.html").includes(m[1]), `download page lacks the ${store} link`);
}

// search index
try {
  const idx = JSON.parse(read("search-index.json"));
  check(Array.isArray(idx) ? idx.length > 10 : Object.keys(idx).length > 0, "search index is empty");
} catch {
  fail.push("search-index.json is not valid JSON");
}

// documentation pages render their MDX (a heading and body text)
check(/<h1[^>]*>[^<]+/.test(read("docs/getting-started/index.html")), "getting-started page has no heading");

report();

function report() {
  if (fail.length) {
    console.error(`smoke: ${fail.length} problem(s)`);
    for (const f of fail) console.error(`  - ${f}`);
    process.exit(1);
  }
  console.log(`smoke: ${routes.length} routes, navigation, sections, ${tools.length} MCP tools, download, stores, search, docs — all present`);
}
