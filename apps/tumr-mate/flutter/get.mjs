// Fetches the Flutter plugins of plugins.json from pub.dev into plugins/, each checked against its
// SHA-256. Needs only Node.js; the Android build then links them (settings.gradle).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const { plugins } = JSON.parse(readFileSync(join(here, "plugins.json"), "utf8"));

await Promise.all(
  plugins.map(async ({ name, version, sha256 }) => {
    const folder = join(here, "plugins", name);
    const done = join(folder, ".fetched");
    if (existsSync(done) && readFileSync(done, "utf8") === sha256) return;
    const answer = await fetch(`https://pub.dev/api/archives/${name}-${version}.tar.gz`, { signal: AbortSignal.timeout(120_000) });
    if (!answer.ok) throw new Error(`${name} ${version}: pub.dev answered ${answer.status}`);
    const bytes = Buffer.from(await answer.arrayBuffer());
    const have = createHash("sha256").update(bytes).digest("hex");
    if (have !== sha256) throw new Error(`${name} ${version} has the SHA-256 ${have}, not ${sha256}`);
    rmSync(folder, { recursive: true, force: true });
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "archive.tar.gz"), bytes);
    execFileSync("tar", ["-xzf", "archive.tar.gz"], { cwd: folder });
    rmSync(join(folder, "archive.tar.gz"));
    writeFileSync(done, sha256);
    console.log(`${name} ${version}`);
  }),
);
