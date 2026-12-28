"""MATE-048: is TUMR Mate behind Expo, React Native or Flutter?

Compares the two engines of TUMR Mate with what Expo and Flutter publish today, and with the versions that
`tumr create` gives a new project. Changes nothing; sends only public package names. What to do about
each line: apps/tumr-mate/UPDATING.md. Exit code 1 when something is due.

  python scripts/mate-versions.py
"""
import json
import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MATE = ROOT / "apps/tumr-mate"
# one app with two engines (MATE-139): the newest, and the one before it in `sdk<number>`
ENGINES = [MATE, *(p for p in sorted(MATE.glob("sdk*")) if (p / "package.json").is_file())]
EXPO = "https://api.expo.dev/v2/"
FLUTTER = "https://storage.googleapis.com/flutter_infra_release/releases/releases_windows.json"


def get(url: str) -> dict:
    # Expo answers no unnamed client
    ask = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(ask, timeout=60) as r:
        return json.load(r)


def numbers(version: str) -> tuple[int, ...]:
    return tuple(int(n) for n in re.findall(r"\d+", version.split("-")[0])[:3])


def major(version: str) -> int:
    return numbers(version)[0]


def setting(folder: Path, name: str) -> str:
    text = (folder / "android/gradle.properties").read_text("utf8")
    return re.search(rf"^{name}=(.+)$", text, re.M)[1].strip()


def behind(have: str, wanted: str) -> bool:
    """`~58.0.4`, `^2.2.0` or `2.2.0` is newer than what Mate has."""
    return numbers(wanted) > numbers(have)


def look() -> tuple[list[str], list[str]]:
    """What is due, and what is only good to know."""
    due, notes = [], []
    mates = [json.loads((f / "package.json").read_text("utf8"))["dependencies"] for f in ENGINES]
    all_ = get(EXPO + "versions/latest")["data"]["sdkVersions"]
    stable = sorted((k for k, v in all_.items() if v.get("releaseNoteUrl") and not v.get("beta")), key=major)
    for name, v in all_.items():
        if v.get("beta") and major(name) > major(stable[-1]):
            notes.append(f"Expo SDK {major(name)} is in beta, with React Native {v['facebookReactNativeVersion']}: try the update on a branch")
    want = [major(s) for s in stable[-2:]][::-1]
    have = [major(m["expo"]) for m in mates]
    if want != have:
        due.append(f"new Expo SDK: the newest two are {want[0]} and {want[1]}, TUMR Mate has {' and '.join(map(str, have))}")
    for m in mates:
        sdk = f"{major(m['expo'])}.0.0"
        if sdk not in stable[-2:]:
            continue
        native = {n["npmPackage"]: n["versionRange"] for n in get(f"{EXPO}sdks/{sdk}/native-modules")["data"]}
        native["react-native"] = all_[sdk]["facebookReactNativeVersion"]
        late = [f"{n} {has} (now {native[n]})" for n, has in m.items() if n in native and behind(has, native[n])]
        if late:
            due.append(f"patches for the engine of SDK {major(sdk)}: {', '.join(late)}")
    f = get(FLUTTER)
    now = next(r["version"] for r in f["releases"] if r["hash"] == f["current_release"]["stable"])
    has = {setting(folder, "mateFlutter") for folder in ENGINES}
    if has != {now}:
        due.append(f"Flutter {now} is out, TUMR Mate has {' and '.join(sorted(has))}")
    # a new project must open in Mate at once (TMW-08)
    create = (ROOT / "crates/tumr-create/src/creators/mod.rs").read_text("utf8")
    for name, has in (("REACT_NATIVE", mates[0]["react-native"]), ("EXPO_SDK", str(have[0]))):
        gives = re.search(rf'pub const {name}: &str = "([^"]+)"', create)[1]
        if gives != has:
            due.append(f"`tumr create` gives {name} {gives}, Mate has {has}")
    return due, notes


def main() -> None:
    due, notes = look()
    for n in notes:
        print(f"  soon: {n}")
    for d in due:
        print(f"  due:  {d}")
    if not due:
        print("TUMR Mate has the current versions")
    sys.exit(1 if due else 0)


if __name__ == "__main__":
    main()
