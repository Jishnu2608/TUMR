// W-01: merges a release's own releases.json (the file attached to every GitHub release) into the
// website's download data, content/releases.json. A release with the same version is replaced;
// the list is kept newest first. Used by .github/workflows/website-release.yml when a release is
// published; it can also be run by hand:
//
//   node scripts/update-release.mjs <path to the release's releases.json>
//
// Prints "changed" or "unchanged" (the workflow commits only on "changed").
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = join(site, "content", "releases.json");

const source = process.argv[2];
if (!source) {
  console.error("usage: node scripts/update-release.mjs <release releases.json>");
  process.exit(2);
}

// PowerShell writes JSON with a byte order mark
const read = (p) => JSON.parse(readFileSync(p, "utf8").replace(/^﻿/, ""));
const incoming = read(source);
const current = read(target);

if (incoming.schema !== 1 || !Array.isArray(incoming.releases) || incoming.releases.length === 0) {
  console.error("the release's releases.json is not schema 1 with at least one release");
  process.exit(1);
}

const key = (v) => v.split(/[.-]/).map((p) => (/^\d+$/.test(p) ? Number(p) : p));
const newer = (a, b) => {
  const x = key(a.version);
  const y = key(b.version);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if (x[i] === y[i]) continue;
    if (x[i] === undefined) return 1;
    if (y[i] === undefined) return -1;
    return x[i] > y[i] ? -1 : 1;
  }
  return 0;
};

const byVersion = new Map((current.releases ?? []).map((r) => [r.version, r]));
for (const r of incoming.releases) {
  if (!r.version || !Array.isArray(r.files) || r.files.length === 0) {
    console.error(`release ${r.version ?? "?"} has no files`);
    process.exit(1);
  }
  byVersion.set(r.version, r);
}
const next = { ...current, releases: [...byVersion.values()].sort(newer) };

const before = JSON.stringify(current);
const after = JSON.stringify(next);
if (before === after) {
  console.log("unchanged");
} else {
  writeFileSync(target, JSON.stringify(next, null, 2) + "\n");
  console.log(`changed: newest ${next.releases[0].version}`);
}
