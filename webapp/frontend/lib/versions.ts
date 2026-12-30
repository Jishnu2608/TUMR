import { readFileSync } from "node:fs";
import { join } from "node:path";

/** `knowledge-pack/versions.json`, the one list of tested versions; the user guide is made from it too. */
interface Entry {
  id: string;
  from: string;
  to: string;
  tested: Record<string, string>;
  mate?: { direct: string[] | "any"; built?: string[] };
}

export interface VersionRow {
  name: string;
  tumr: string;
  mate: string;
  /** What a TUMR Mate built on the PC opens as well. */
  built?: string;
}

const byNumber = (a: string, b: string) => a.localeCompare(b, "en", { numeric: true });

/** Only what passed, as `scripts/versions.py` writes it into the guide. */
function tested(e: Entry): string {
  const done = Object.keys(e.tested).sort(byNumber);
  return e.from !== e.to && done.includes(e.from) && done.includes(e.to) ? `${e.from} to ${e.to}` : done.join(", ");
}

export function versionRows(): { rows: VersionRow[]; checked: string } {
  const file = join(process.cwd(), "content", "generated", "versions.json");
  const data = JSON.parse(readFileSync(file, "utf8")) as { checked: string; frameworks: Entry[] };
  const entry = (id: string) => {
    const e = data.frameworks.find((f) => f.id === id);
    if (!e) throw new Error(`versions.json has no "${id}"`);
    return e;
  };
  const row = (name: string, id: string, before = ""): VersionRow => {
    const e = entry(id);
    const direct = e.mate?.direct;
    return {
      name,
      tumr: before + tested(e),
      mate: Array.isArray(direct) ? direct.join(" and ") : "The same versions",
      built: e.mate?.built?.join(" to "),
    };
  };
  return {
    checked: data.checked,
    rows: [
      row("Kotlin", "kotlin"),
      row("Java", "agp", "Android Gradle Plugin "),
      row("Flutter", "flutter"),
      row("React Native", "react-native"),
      row("Expo", "expo", "SDK "),
    ],
  };
}
