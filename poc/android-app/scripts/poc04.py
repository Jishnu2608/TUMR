"""POC-04 test driver: Expo projects on the host that also runs React Native CLI projects.

usage: python poc/android-app/scripts/poc04.py
Expo's dev server is started by this script: TUMR cannot run it next to the host (TB-11).
"""
import os, re, subprocess, time
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import A, B, close, has, key, memory, open_project, set_mode

E, F = "Open Expo Notes (rn)", "Open Expo Other (rn)"
EXPO = os.path.join(ROOT, "projects", "expo")


def line(tree, start):
    return next((k for k in tree if k.startswith(start)), "")


def production():
    set_mode("FRESH")
    good = 0
    for label, name in ((A, "A"), (B, "B")):
        got, ms = open_project(label, name)
        good += bool(got)
        print(f"      {name} opens in {ms} ms")
        close()
    check("React Native projects still work", good == 2)

    got, ms = open_project(E, "E")
    if not check("Expo project opens", bool(got), f"{ms} ms"):
        print(list(ui()), tumr("problems"))
        return False
    t, _ = wait(has("Keep awake"))
    print("     ", line(t, "App name"), "|", line(t, "Environment"))
    tap(t, "Save a file")
    t, ok = wait(has("File: from Expo Notes"))
    check("expo-file-system writes and reads", ok, line(t, "File:"))
    tap(t, "Stay awake")
    t, ok = wait(has("Keep awake: on"), 15)
    check("expo-keep-awake", ok, line(t, "Keep awake:"))
    check("expo-constants", "none" not in line(t, "App name"), line(t, "App name"))
    close()

    got, _ = open_project(F, "F")
    t, _ = wait(has("Haptics:"))
    print("      second Expo project sees:", line(t, "Other project's file"))
    tap(t, "Use haptics")
    t, ok = wait(has("Cannot find native module"))
    check("missing module is named", ok, line(t, "Haptics:"))
    tap(t, "Unguarded haptics")
    time.sleep(5)
    print("      unguarded, on screen:", line(ui(), "RN:"))
    print("      tumr problems:", [l.strip()[:200] for l in tumr("problems").splitlines() if "Haptics" in l])
    close()

    first, good, times = memory(), 0, []
    for _ in range(5):
        for label, name in ((E, "E"), (A, "A")):
            got, ms = open_project(label, name)
            good += bool(got) and "global=none" in got
            times.append(ms)
            close()
    times.sort()
    check("switches Expo and React Native", good == 10, f"{good} of 10; median {times[5]} ms, worst {times[-1]} ms; memory {first} -> {memory()} MB")
    return True


def dev():
    env = {**os.environ, "CI": "0", "EXPO_NO_TELEMETRY": "1", "EXPO_OFFLINE": "1"}
    with open(os.path.join(os.environ["TEMP"], "expo-poc04.log"), "w") as out:
        server = subprocess.Popen(["node", "../../node_modules/expo/bin/cli", "start", "--localhost", "--port", "8081"], cwd=EXPO, env=env, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    try:
        time.sleep(15)
        set_mode("DEV")
        tap(home(), E)
        t, ok = wait(has("Expo edit"), 120)
        if not check("Expo project loads from Expo's dev server", ok):
            print(list(t), tumr("problems")[:600])
            return
        tap(t, "Save a file")
        wait(has("File: from Expo Notes"))
        path = os.path.join(EXPO, "Notes.js")
        for _ in range(5):
            s = open(path, encoding="utf-8", newline="").read()
            n = int(re.search(r"Expo edit (\d+)", s).group(1))
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(s.replace(f"Expo edit {n}", f"Expo edit {n + 1}"))
            t0 = time.time()
            t, ok = wait(has(f"Expo edit {n + 1}"), 30)
            check(f"Fast Refresh: Expo edit {n + 1}", ok, f"{time.time() - t0:.1f} s; state kept: {has('File: from Expo Notes')(t)}")
        close()
    finally:
        subprocess.run(["taskkill", "/PID", str(server.pid), "/T", "/F"], capture_output=True)


if production():
    dev()
