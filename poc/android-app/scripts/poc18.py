"""POC-18 test driver: real projects of other people.

usage: python poc/android-app/scripts/poc18.py check | truth [project ...]
The projects were chosen before any result was known (plan §11, POC-18).
"""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mate_check import check

REAL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "projects", "check", "real")
PROJECTS = {
    "web": ["vite/packages/create-vite/template-" + t for t in ("react-ts", "vue-ts", "svelte-ts", "preact-ts", "vanilla-ts")],
    "expo": ["expo/" + t for t in ("with-router", "with-camera", "with-maps", "with-sqlite", "with-svg")],
    "react-native": ["calendars", "mmkv/example", "flash-list/fixture/react-native", "safe-area/example", "pager-view/example"],
    "flutter": ["flutter/" + t for t in ("animations", "form_app", "material_3_demo", "navigation_and_routing", "google_maps")],
    "kotlin": ["compose/JetNews", "compose/Jetchat", "compose/Reply", "architecture", "ui/Haptics"],
    "java": ["connectivity/" + t for t in ("BluetoothChat", "BluetoothLeGatt", "BluetoothAdvertisements", "NetworkConnect", "WifiRttScan")],
}


def run_check():
    out = {}
    for fw, paths in PROJECTS.items():
        for p in paths:
            folder = os.path.join(REAL, p)
            try:
                c = check(folder)
            except Exception as e:  # the check itself must not fail on a real project
                c = {"kind": "?", "answer": f"CHECK FAILED: {type(e).__name__}: {e}"[:160], "reasons": [], "seconds": 0}
            out[p] = c
            print(f"{fw:12} {p:40} {c['kind']:12} {c['answer']:20} {c['seconds']:>5} s  " + "; ".join(f"{r['key']}: {', '.join(r['what'])[:70]}" for r in c["reasons"]), flush=True)
    json.dump(out, open(os.path.join(REAL, "..", "..", "..", "results", "poc-18", "check.json"), "w", encoding="utf-8", newline="\n"), indent=1)


def apk_of(folder):
    """The debug APK the project's own build made, and its start activity."""
    import glob, re, subprocess
    from mate_start import AAPT
    from mate_check import app_modules
    for module in app_modules(folder):
        for apk in glob.glob(os.path.join(module, "build", "outputs", "apk", "debug", "*.apk")):
            out = subprocess.run([AAPT, "dump", "badging", apk], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
            m = re.search(r"launchable-activity: name='([^']+)'", out)
            return apk, m.group(1) if m else None, re.search(r"package: name='([^']+)'", out).group(1)
    return None, None, None


def truth(which):
    """Open each project in Mate for 15 s: did it draw, did it keep running, what went wrong?"""
    import re, time
    import mate_start
    from mate_start import Run, Limits, adb, hello, ask, PKG, Failed, Refused
    from mate_check import installed
    from poc01 import ui
    results = json.load(open(RESULT, encoding="utf-8")) if os.path.exists(RESULT) else {}
    for fw, paths in PROJECTS.items():
        for p in paths:
            if which and p not in which:
                continue
            folder = os.path.join(REAL, p)
            answer = json.load(open(CHECK, encoding="utf-8"))[p]["answer"]
            if answer == "Full only" and not which:
                continue  # decided by its version: nothing to open
            limits = Limits()
            adb("logcat", "-c")
            run = Run(folder, say=lambda *_: None)
            if fw in ("kotlin", "java"):
                apk, activity, package = apk_of(folder)
                if not apk:
                    results[p] = {"opened": False, "why": "the project's own build made no APK"}
                    print(p, results[p], flush=True)
                    continue
                run.package = lambda apk=apk, activity=activity: ({"framework": "apk", "entry": run.id, "component": p, "name": p, "activity": activity}, open(apk, "rb").read())
            if fw == "react-native":  # a library's example: its packages are in the folder above
                cli = installed(folder, "react-native")
                run.serve(["node", os.path.join(cli, "cli.js"), "start", "--host", "127.0.0.1", "--port", "PORT", "--no-interactive"], mate_start.ENV)
            found = {}
            try:
                run.open()
                time.sleep(15)
                t = [k for k in ui() if k and ":id/" not in k]
                own = {"Close project", "Reload", "Kill page", "Web: Loaded", "Web: Loading"}
                found["drew"] = [k for k in t if k not in own and not k.startswith(("RN: ", "Web: "))][:4]
                found["web"] = next((k for k in t if k.startswith("Web: ")), None)
                found["still runs"] = any(":" in x for x in adb("shell", "ps", "-A", "-o", "NAME").split() if x.startswith(PKG))
            except (Failed, Refused, OSError) as e:
                found["opened"] = False
                found["why"] = " ".join(str(e).split())[:200]
            log = adb("logcat", "-d", "-v", "brief")
            found["errors"] = sorted({re.sub(r"\s+", " ", m)[:150] for m in re.findall(r"(?m)(?:FATAL EXCEPTION.*|E/ReactNativeJS.*|MissingPluginException[^\n]*|E/MateWeb[^\n]*|E/flutter[^\n]*|Caused by: [^\n]*)", log)})[:4]
            found["card"] = limits.found
            results[p] = found
            print(p, found, flush=True)
            limits.stop()
            run.stop()
            json.dump(results, open(RESULT, "w", encoding="utf-8", newline="\n"), indent=1)


RESULTS = os.path.join(REAL, "..", "..", "..", "results", "poc-18")
CHECK, RESULT = os.path.join(RESULTS, "check.json"), os.path.join(RESULTS, "truth.json")


if __name__ == "__main__":
    os.makedirs(os.path.join(REAL, "..", "..", "..", "results", "poc-18"), exist_ok=True)
    {"check": run_check, "truth": lambda: truth(sys.argv[2:])}[sys.argv[1]]()
