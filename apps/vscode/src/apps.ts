// V-02 / V-04: helpers without the vscode module, so plain Node tests can load them.
import * as fs from "node:fs";
import * as path from "node:path";

/** V-02: an older TUMR refuses methods this extension needs; say to update it. */
export function refusalText(message: string): string {
  return /not available to the VS Code extension/.test(message)
    ? `${message}. This needs a newer Toolchain Universal Mobile Runtime: run "tumr update" (or download it) and try again.`
    : message;
}

/** V-04: a folder holding an app this runtime runs: Android (Gradle), Flutter, React Native,
 * Expo, or a web app (a web framework in package.json, or an index.html). */
export function isAppFolder(dir: string): boolean {
  const has = (f: string) => fs.existsSync(path.join(dir, f));
  if (["settings.gradle", "settings.gradle.kts", "pubspec.yaml", "app.json", "index.html"].some(has)) return true;
  try {
    const p = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
    const deps = { ...(p.dependencies ?? {}), ...(p.devDependencies ?? {}) };
    return ["react-native", "expo", "vite", "next", "react", "vue", "svelte", "@angular/core", "nuxt", "astro"].some((d) => d in deps);
  } catch {
    return false;
  }
}
