"""MATE-074: are the library names that the check of TUMR Mate knows still right?

Reads `dependencies` in crates/tumr-mate/data/rules.json and asks the official registries (Google's
Maven repository, Maven Central, npm, pub.dev). Sends public package names only.

Reports names that no longer exist or have a successor, and libraries that Google has added since the
last look to the groups where such libraries appear. For each new one: read its page, add a rule if it
needs the app's own identity, then run with --accept. Exit code 1 when there is something to do.

  python scripts/mate-library-names.py [--accept]
"""
import json
import re
import sys
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RULES = ROOT / "crates/tumr-mate/data/rules.json"
SEEN = ROOT / "crates/tumr-mate/data/libraries-seen.txt"
GOOGLE = "https://dl.google.com/dl/android/maven2/"
# where libraries for sign-in, push, payments, maps, ads and Google Play are published
GROUPS = [
    "androidx.credentials",
    "androidx.credentials.registry",
    "com.android.billingclient",
    "com.google.android.gms",
    "com.google.android.libraries.ads.mobile.sdk",
    "com.google.android.libraries.identity.googleid",
    "com.google.android.libraries.navigation",
    "com.google.android.libraries.places",
    "com.google.android.play",
    "com.google.firebase",
]


def get(url: str) -> str | None:
    """The page, or None where the registry has no such name. Any other trouble ends the script."""
    try:
        with urllib.request.urlopen(url, timeout=30) as r:
            return r.read().decode()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def google(group: str) -> list[str]:
    page = get(f"{GOOGLE}{group.replace('.', '/')}/group-index.xml") or ""
    return re.findall(r'<([\w.-]+) versions="', page)


def trouble(name: str) -> str | None:
    """What is wrong with a name of the rules, if anything."""
    if ":" in name:
        group, artifact = name.split(":")
        there = google(group)
        if any(a.startswith(artifact) if artifact.endswith("-") else a == artifact for a in there):
            return None
        central = f"https://repo1.maven.org/maven2/{group.replace('.', '/')}/{artifact}/maven-metadata.xml"
        return None if get(central) else "is in neither Google's Maven repository nor Maven Central"
    # Dart allows no `-` and npm hardly uses `_`; a plain word can be either
    found = False
    if "-" not in name and "/" not in name:
        options = get(f"https://pub.dev/api/packages/{name}/options")
        if options:
            found = True
            o = json.loads(options)
            if o["isDiscontinued"]:
                return f"is discontinued on pub.dev; successor: {o['replacedBy'] or 'none named'}"
    if not found:
        page = get(f"https://registry.npmjs.org/{name.replace('/', '%2f')}/latest")
        if page is None:
            return "is neither on npm nor on pub.dev"
        if old := json.loads(page).get("deprecated"):
            return f"is deprecated on npm: {old}"
    return None


def main() -> None:
    names = list(json.loads(RULES.read_text("utf8"))["dependencies"])
    with ThreadPoolExecutor(8) as pool:
        wrong = [(n, t) for n, t in zip(names, pool.map(trouble, names)) if t]
        now = {f"{g}:{a}" for g, all_ in zip(GROUPS, pool.map(google, GROUPS)) for a in all_}
    if len(now) < 100:
        sys.exit("Google's Maven repository answered with too little; try again later")
    seen = set(SEEN.read_text("utf8").split()) if SEEN.is_file() else set()
    new = sorted(now - seen)
    print(f"{len(names)} names checked, {len(now)} libraries in {len(GROUPS)} groups of Google")
    for n, t in wrong:
        print(f"  {n} {t}")
    if "--accept" in sys.argv:
        SEEN.write_text("\n".join(sorted(now)) + "\n", "utf8", newline="\n")
        print(f"  {len(new)} new libraries noted")
        new = []
    for n in new:
        print(f"  new: {n}")
    sys.exit(1 if wrong or new else 0)


if __name__ == "__main__":
    main()
