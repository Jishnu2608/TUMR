"""POC-05 test driver: Flutter projects loaded from app storage, next to React Native.

usage: python poc/android-app/scripts/poc05.py [run|rest|reload]
`reload` starts Flutter's own `flutter attach`: TUMR cannot attach to a hosted project (TB-11).
"""
import json, os, re, subprocess, sys, threading, time
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import A, clean, close, has, log, memory, open_project, set_mode

ALPHA, BETA = "Open Alpha (dart)", "Open Beta (dart)"
FLUTTER = "D:/UMR/flutter/3.50.0/bin/flutter.bat"


def switches(title, pair, rounds, word="shown"):
    first, good, times = memory(), 0, []
    for _ in range(rounds):
        for label, name in pair:
            if name == "A":
                line, ms = open_project(label, name)
                good += clean(line, name)
            else:
                line, ms = open_project(label, name, word=word)
                good += bool(line) and (word == "drawn" or "global=none" in line)
            times.append(ms)
            close()
    times.sort()
    n = rounds * 2
    check(title, good == n, f"{good} of {n}; median {times[n // 2]} ms, worst {times[-1]} ms; memory {first} -> {memory()} MB")


def run():
    line, ms = open_project(ALPHA, "Alpha")
    check("Alpha opens", bool(line), f"{ms} ms")
    t, ok = wait(has("Asset: asset of Alpha"))
    check("Alpha has its own asset", ok)
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    check("Alpha reacts", wait(has("Count: 2"))[1])
    print(tumr("device", "rotate").strip())
    check("state kept after rotation", wait(has("Count: 2"))[1])
    print(tumr("device", "rotate", "right").strip())
    wait(has("Count: 2"))
    close()
    line, ms = open_project(BETA, "Beta")
    check("Beta opens after Alpha", bool(line) and "global=none" in line, f"{ms} ms")
    check("Beta has its own asset", wait(has("Asset: asset of Beta"))[1])
    ticks = len(log("tick Alpha"))
    time.sleep(4)
    check("Alpha's timer stopped", len(log("tick Alpha")) == ticks)
    tap(ui(), "Throw in Beta")
    time.sleep(4)
    check("Beta keeps running after an error", has("Beta edit")(ui()))
    print("      tumr problems:", [l.strip()[:170] for l in tumr("problems").splitlines() if "POC-05" in l])
    close()
    switches("switches Alpha and Beta", ((ALPHA, "Alpha"), (BETA, "Beta")), 10)
    set_mode("FRESH")
    switches("switches Flutter and React Native", ((ALPHA, "Alpha"), (A, "A")), 5)
    rest()


def rest():
    set_mode("BOTH")
    # a kept engine does not start again, so its project does not say "shown" again
    switches("the same with both engines kept alive", ((ALPHA, "Alpha"), (A, "A")), 5, word="drawn")
    set_mode("FRESH")
    tap(home(), "Open Other Flutter (dart)")
    t, ok = wait(has("Other Flutter: built with another"), 10)  # `tumr ui` shortens long texts
    check("a project of another Flutter version is refused", ok)
    check("Mate still running", has("TUMR Mate POC")(home()))
    line, _ = open_project(ALPHA, "Alpha")
    check("Alpha opens afterwards", bool(line))
    close()


def reload():
    """Hot reload through `flutter attach --machine`, on TUMR's own adb server."""
    open_project(ALPHA, "Alpha")
    t, _ = wait(has("Count: 0"))
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    env = {**os.environ, "ANDROID_HOME": "D:\\UMR\\android-sdk", "ANDROID_ADB_SERVER_PORT": "5137", "JAVA_HOME": "D:\\UMR\\jdks\\temurin-17.0.21_9",
           # as TUMR does: Flutter's settings file would name another Android SDK
           "APPDATA": "D:\\UMR\\appdata", "LOCALAPPDATA": "D:\\UMR\\localappdata", "ANDROID_USER_HOME": "D:\\UMR\\android-user-home"}
    project = os.path.join(ROOT, "projects", "flutter-a")
    p = subprocess.Popen([FLUTTER, "--suppress-analytics", "attach", "--machine", "-d", "emulator-5554", "--app-id", "com.tumr.mate.poc"],
                         cwd=project, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8")
    lines = []
    threading.Thread(target=lambda: [lines.append(l) for l in p.stdout], daemon=True).start()

    def event(test, seconds):
        end = time.time() + seconds
        while time.time() < end:
            for l in list(lines):
                if l.startswith("[{") and (m := json.loads(l)[0]) and test(m):
                    return m
            time.sleep(0.2)

    try:
        started = event(lambda m: m.get("event") == "app.started", 120)
        if not check("flutter attach connects", bool(started)):
            return print("".join(lines[-15:])[:1500])
        app = started["params"]["appId"]
        path = os.path.join(project, "lib", "main.dart")
        for i in range(5):
            s = open(path, encoding="utf-8", newline="").read()
            n = int(re.search(r"Alpha edit (\d+)", s).group(1))
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(s.replace(f"Alpha edit {n}", f"Alpha edit {n + 1}"))
            t0 = time.time()
            p.stdin.write(json.dumps([{"id": i, "method": "app.restart", "params": {"appId": app, "fullRestart": False}}]) + "\n")
            p.stdin.flush()
            t, ok = wait(has(f"Alpha edit {n + 1}"), 30)
            answer = event(lambda m: m.get("id") == i, 5)
            check(f"hot reload: Alpha edit {n + 1}", ok, f"{time.time() - t0:.1f} s; state kept: {has('Count: 2')(t)}; {(answer or {}).get('result', (answer or {}).get('error'))}"[:200])
    finally:
        subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
    close()


{"run": run, "rest": rest, "reload": reload}[sys.argv[1] if len(sys.argv) > 1 else "run"]()
