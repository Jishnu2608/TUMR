"""TB-111: the versions TUMR states for every framework, from about one year back to today.

Compares `knowledge-pack/versions.json` with the official lists. Changes nothing and sends only
public package names. Exit code 1 when a newer version is out or a base line can move.

  python scripts/versions.py            compare
  python scripts/versions.py --write    put the new versions into the file (what was tested stays)
  python scripts/versions.py --pages    write the tables of the user guide from the file (offline)
"""
import datetime as dt
import email.utils
import json
import re
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

FILE = Path(__file__).resolve().parent.parent / "knowledge-pack/versions.json"
NOW = dt.datetime.now(dt.timezone.utc)
YEAR_AGO = NOW - dt.timedelta(days=365)
STABLE = re.compile(r"\d+(\.\d+){1,2}")


def ask(url: str, method: str = "GET"):
    request = urllib.request.Request(url, method=method, headers={"User-Agent": "Mozilla/5.0"})
    return urllib.request.urlopen(request, timeout=60)


def get(url: str):
    with ask(url) as r:
        return json.load(r)


def date(text: str) -> dt.datetime:
    d = dt.datetime.fromisoformat(text.replace("Z", "+00:00"))
    return d if d.tzinfo else d.replace(tzinfo=dt.timezone.utc)


def numbers(version: str) -> tuple[int, ...]:
    return tuple(int(n) for n in version.split("."))


def npm(package: str):
    data = get(f"https://registry.npmjs.org/{package}")
    # a major version may be published as `next` for weeks before it is the stable one
    newest = numbers(data["dist-tags"]["latest"])
    return [(v, date(t)) for v, t in data["time"].items() if STABLE.fullmatch(v) and numbers(v) <= newest]


def flutter(_):
    all_ = get("https://storage.googleapis.com/flutter_infra_release/releases/releases_windows.json")
    return [(r["version"], date(r["release_date"])) for r in all_["releases"] if r["channel"] == "stable"]


def node(_):
    return [(r["version"][1:], date(r["date"])) for r in get("https://nodejs.org/dist/index.json") if r["lts"]]


def gradle(_):
    return [
        (r["version"], dt.datetime.strptime(r["buildTime"], "%Y%m%d%H%M%S%z"))
        for r in get("https://services.gradle.org/versions/all")
        if not r["snapshot"]
    ]


def maven(base: str):
    artifact = base.rsplit("/", 1)[1]
    with ask(f"{base}/maven-metadata.xml") as r:
        found = re.findall(r"<version>([^<]+)", r.read().decode())
    newest = sorted((v for v in found if STABLE.fullmatch(v)), key=numbers)[-60:]

    def when(v: str):
        with ask(f"{base}/{v}/{artifact}-{v}.pom", "HEAD") as r:
            return v, email.utils.parsedate_to_datetime(r.headers["Last-Modified"])

    with ThreadPoolExecutor(8) as pool:
        return list(pool.map(when, newest))


def java(_):
    # long-term versions only; the list carries no dates, so the base line is set by hand
    return [(f"{v}.0", NOW) for v in get("https://api.adoptium.net/v3/info/available_releases")["available_lts_releases"]]


LISTS = {"npm": npm, "flutter": flutter, "node": node, "gradle": gradle, "maven": maven, "java": java}


def line(version: str, parts: int) -> str:
    return ".".join(version.split(".")[:parts])


def look(entry: dict) -> tuple[str, str | None]:
    """The newest version line, and the one that was the newest a year ago."""
    rows = [(v, d) for v, d in LISTS[entry["list"]](entry.get("name_there")) if STABLE.fullmatch(v)]
    top = lambda r: line(max((v for v, _ in r), key=numbers), entry["parts"])  # noqa: E731
    old = [r for r in rows if r[1] <= YEAR_AGO]
    return top(rows), top(old) if old else None


def tested(e: dict) -> str:
    """Only what passed: `3.38 to 3.50` when both ends did."""
    done = sorted(e["tested"], key=numbers)
    if e["from"] in done and e["to"] in done and e["from"] != e["to"]:
        return f"{e['from']} to {e['to']}"
    return ", ".join(done)


def in_mate(e: dict) -> tuple[str, str]:
    """How a project opens in TUMR Mate: directly, and with a Mate built on the PC."""
    m = e["mate"]
    if m["direct"] == "any":
        return "All tested versions", "Not needed"
    built = f"{m['built'][0]} to {m['built'][1]}" if "built" in m else "–"
    return " and ".join(m["direct"]), built


def put(page: str, table: str) -> None:
    file = FILE.parent.parent / "docs/user" / page
    text = file.read_text("utf8")
    start, end = "<!-- versions: scripts/versions.py --pages -->", "<!-- /versions -->"
    before, rest = text.split(start)
    file.write_text(f"{before}{start}\n{table}\n{end}{rest.split(end)[1]}", "utf8", newline="\n")


def pages(data: dict) -> None:
    rows = [f"| {e['name']} | {tested(e)} |" for e in data["frameworks"] if e["tested"]]
    put("versions.md", "\n".join(["| Framework | Tested versions |", "|---|---|", *rows, "", f"Last checked: {data['checked']}"]))
    rows = [f"| {e['name']} | {' | '.join(in_mate(e))} |" for e in data["frameworks"] if "mate" in e and e["id"] not in ("agp", "gradle")]
    put("tumr-mate.md", "\n".join(["| Framework | Opens directly | With a TUMR Mate built on your PC |", "|---|---|---|", *rows]))


def main() -> int:
    data = json.loads(FILE.read_text("utf8"))
    if "--pages" in sys.argv:
        pages(data)
        return 0
    with ThreadPoolExecutor(6) as pool:
        found = list(pool.map(look, data["frameworks"]))
    due = []
    for entry, (newest, oldest) in zip(data["frameworks"], found):
        name = entry["name"]
        if newest != entry["to"]:
            due.append(f"{name}: {newest} is out, the file says {entry['to']}")
        if oldest and oldest != entry["from"]:
            due.append(f"{name}: a year ago {oldest} was the newest, the range begins at {entry['from']}")
        for end in ("from", "to"):
            if not entry["tested"].get(entry[end]):
                print(f"  not tested yet: {name} {entry[end]}")
        if "--write" in sys.argv:
            entry["to"] = newest
            entry["from"] = oldest or entry["from"]
    for d in due:
        print(f"  DUE: {d}")
    if "--write" in sys.argv:
        data["checked"] = f"{NOW:%Y-%m-%d}"
        FILE.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", "utf8", newline="\n")
        print("written")
        return 0
    print("The stated versions are current" if not due else f"{len(due)} to do")
    return 1 if due else 0


if __name__ == "__main__":
    sys.exit(main())
