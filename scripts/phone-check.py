"""Runs TUMR's sample apps on one phone (or the emulator) and writes what worked and how long it took.

    python scripts/phone-check.py --device d-0123456789ab            all samples
    python scripts/phone-check.py --device d-... --only kotlin expo
    python scripts/phone-check.py                                    on the emulator

For each sample: run, tap a key (hardware app: type a phrase), change a text and wait for it on the screen, break the code and wait for the problem
with its file and line, repair it, reload, screenshot, stop. The sample's file is put back in every case. It reads the
screen only through `tumr ui`, which refuses while another app is in front. Phones may ask before an install.
"""
import argparse, json, os, re, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEYS = ("['AC', '⌫', '%', '÷']", "['ZZ', '⌫', '%', '÷']")
JS = (*KEYS, "\nconst broken = = 1;\n")
KT = '\nval broken: Int = "text"\n'
# file, text to change, changed text, broken line (None: no build step to break), text that shows the app is there
SAMPLES = {
    "kotlin": ("app/src/main/kotlin/com/tumr/samples/kotlincalc/MainActivity.kt", 'listOf("AC", "⌫", "%", "÷")', 'listOf("ZZ", "⌫", "%", "÷")', KT, "AC"),
    "java": ("app/src/main/java/com/tumr/samples/javacalc/MainActivity.java", '{"AC", "⌫", "%", "÷"}', '{"ZZ", "⌫", "%", "÷"}', '\nclass Broken { int x = "text"; }\n', "AC"),
    "dart": ("lib/main.dart", *KEYS, '\nint broken = "text";\n', "AC"),
    "react-native": ("App.tsx", *JS, "AC"),
    "expo": ("App.tsx", *JS, "AC"),
    "web": ("index.html", ">AC<", ">ZZ<", None, "AC"),
    "hardware": ("app/src/main/kotlin/com/tumr/samples/hardware/MainActivity.kt", 'Text("TUMR hardware tests"', 'Text("TUMR hardware ZZ"', KT, "hardware tests"),
}

args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
args.add_argument("--device", help="the phone's id from `tumr device list` (d-...); without it: the emulator")
args.add_argument("--only", nargs="+", choices=list(SAMPLES), default=list(SAMPLES))
args.add_argument("--tumr", default="tumr", help="the tumr.exe to test")
args.add_argument("--out", type=Path, default=ROOT / "target" / "phone-check.json")
a = args.parse_args()
on = ["--device", a.device] if a.device else []
at = ["--target", a.device] if a.device else []


def tumr(*words, limit=900):
    try:
        r = subprocess.run([a.tumr, *words], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=limit)
        return r.returncode, r.stdout + r.stderr
    except subprocess.TimeoutExpired:
        return 124, f"no answer within {limit} s"


def ui():
    return tumr("ui", *at, limit=60)[1]


def errors():
    try:
        found = json.loads(tumr("problems", "--json", limit=30)[1])["entries"]
    except (ValueError, KeyError):
        return []
    return [f"{p.get('file') or 'no file'}:{p.get('line')}" for p in found if p.get("severity") == "error"]


def seconds(until, limit):
    begun = time.time()
    while time.time() - begun < limit:
        if until():
            return round(time.time() - begun, 1)
        time.sleep(1)
    return None


def check(name):
    file, old, new, broken, shown = SAMPLES[name]
    folder = ROOT / "sample-app" / f"sample-{name}"
    path, r = folder / file, {}
    source = path.read_bytes()
    text = source.decode("utf-8")
    if text.count(old) != 1:
        return {"run": f"not run: {file} has changed"}
    write = lambda t: path.write_bytes(t.encode("utf-8"))
    try:
        begun = time.time()
        _, out = tumr("run", str(folder), *on, "--no-preview")
        if "is running on" not in out:
            return {"run": "failed: " + out.strip()[-400:]}
        r["run"] = round(time.time() - begun)
        r["shown"] = seconds(lambda: shown in ui(), 40)
        key = re.search(r"^\s*\S+\s+7\s.*? at (\d+),(\d+)", ui(), re.M)
        if key and name != "hardware":
            tumr("input", "tap", key[1], key[2], *at, limit=30)
            time.sleep(1)
            r["tap"] = len(re.findall(r"^\s*\S+\s+7\s", ui(), re.M)) >= 2
        field = re.search(r"^.*Type: .*? at (\d+),(\d+)", ui(), re.M)
        if name == "hardware" and field:
            tumr("input", "tap", field[1], field[2], *at, limit=30)
            time.sleep(1.5)
            tumr("input", "text", "Hello 42, ok?", *at, limit=30)
            r["typing"] = seconds(lambda: "typed correctly" in ui(), 10)
            tumr("input", "key", "back", *at, limit=30)
        write(text.replace(old, new))
        r["change"] = seconds(lambda: "ZZ" in ui(), 120)
        if broken:
            write(text + broken)
            r["error"] = seconds(errors, 90)
            r["where"] = errors()[:2]
        write(text)
        r["fixed"] = seconds(lambda: not errors() and shown in ui(), 120)
        r["reload"] = tumr("reload", "full", limit=300)[0] == 0
        r["screenshot"] = tumr("screenshot", *at, limit=30)[0] == 0
    finally:
        path.write_bytes(source)
        tumr("run", "--stop", limit=60)
    return r


def good(r):
    return isinstance(r["run"], int) and all(v is not None and v is not False and v != [] for v in r.values())


begun, results = time.time(), {}
for sample in a.only:
    results[sample] = r = check(sample)
    print(f"{'passed' if good(r) else 'LOOK  '} {sample:13} {json.dumps(r, ensure_ascii=False)}", flush=True)
a.out.parent.mkdir(parents=True, exist_ok=True)
a.out.write_text(json.dumps({"tumr": tumr("--version")[1].strip(), "minutes": round((time.time() - begun) / 60, 1), "samples": results}, ensure_ascii=False, indent=1), encoding="utf-8")
print(f"{sum(map(good, results.values()))} of {len(results)} passed in {(time.time() - begun) / 60:.0f} min; {a.out}")
sys.exit(0 if all(map(good, results.values())) else 1)
