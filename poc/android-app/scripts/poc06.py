"""POC-06 test driver: ordinary Kotlin and Java apps run from their APKs, never installed.

usage: python poc/android-app/scripts/poc06.py
The reload test serves the rebuilt APK over HTTP, because TUMR cannot hand a file to Mate (TB-13).
"""
import os, re, subprocess, sys, time
import poc03
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import close, has, memory, open_project

K, J = "Open Kotlin app (apk)", "Open Java app (apk)"
poc03.separate = True  # the app runs in its own process


def line(tree, start):
    return next((k for k in tree if k.startswith(start)), "")


def press(label, start, seconds=10):
    before = line(ui(), start)
    tap(ui(), label)
    t, _ = wait(lambda t: line(t, start) not in ("", before), seconds)
    return line(t, start)


def kotlin():
    got, ms = open_project(K, "K")
    check("Kotlin app opens", bool(got), f"{ms} ms")
    t, _ = wait(has("Kotlin edit"))
    check("own text and picture", "Text from K's resources" in t and "Own picture" in t)
    check("own Application class ran", "App class: started" in t)
    print("      it sees as its package name:", line(t, "Package:"))
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    check("reacts", wait(has("Count: 2"))[1])
    print(tumr("device", "rotate").strip())
    check("ViewModel kept after rotation", wait(has("Count: 2"))[1])
    print(tumr("device", "rotate", "right").strip())
    wait(has("Count: 2"))
    got = press("Use C++", "Native:")
    check("C++ library from the APK", "hello from K" in got, got)
    got = press("Save a file", "File:")
    check("file access", "saved by K" in got, got)
    print("      second activity:", press("Second screen", "Second:"))
    tap(ui(), "Throw in K")
    time.sleep(6)
    t = ui()
    check("a crash in the app leaves Mate running", has("TUMR Mate POC")(t), str(list(t)[:3]))
    print("      tumr problems:", [l.strip()[:170] for l in tumr("problems").splitlines() if "POC-06" in l])


def java():
    got, ms = open_project(J, "J")
    check("Java app opens", bool(got), f"{ms} ms")
    t, ok = wait(has("Java edit"))
    check("own XML layout and texts", ok and "Count: 0" in t)
    got = press("Add one", "Count:")
    check("reacts", got == "Count: 1", got)
    print("      second activity:", press("Second screen", "Second:"))
    close()


def samples():
    """TUMR's own sample apps, exactly as they were built for installing."""
    for label in ("Open Sample Kotlin (apk)", "Open Sample Java (apk)"):
        tap(home(), label)
        t, ok = wait(lambda t: "Close project" in t and "7" in t and "8" in t, 30)
        check(f"unchanged {label[5:-6]} opens", ok, str(list(t)[:8]))
        if ok:
            for key in ("7", "8"):
                tap(t, key)
                time.sleep(0.5)
            print("      after pressing 7 and 8:", "78" in ui())
        close()


def switches():
    first, good, times = memory(), 0, []
    for _ in range(10):
        for label, name in ((K, "K"), (J, "J")):
            got, ms = open_project(label, name)
            good += bool(got)
            times.append(ms)
            close()
    times.sort()
    check("switches", good == 20, f"{good} of 20; median {times[10]} ms, worst {times[-1]} ms; Mate's memory {first} -> {memory()} MB")


def reload():
    apk = os.path.join(ROOT, "projects", "kotlin-k", "app", "build", "outputs", "apk", "debug")
    src = os.path.join(ROOT, "projects", "kotlin-k", "app", "src", "main", "kotlin", "com", "example", "kotlink", "MainActivity.kt")
    served = os.path.join(os.environ["TEMP"], "poc06")
    os.makedirs(served, exist_ok=True)
    env = {**os.environ, "JAVA_HOME": r"D:\UMR\jdks\temurin-17.0.21_9", "ANDROID_HOME": r"D:\UMR\android-sdk", "ANDROID_USER_HOME": r"D:\UMR\android-user-home", "TEMP": r"D:\UMR\tmp", "TMP": r"D:\UMR\tmp"}
    server = subprocess.Popen([sys.executable, "-m", "http.server", "5303", "--bind", "127.0.0.1", "--directory", served], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(3):
            s = open(src, encoding="utf-8", newline="").read()
            n = int(re.search(r"Kotlin edit (\d+)", s).group(1))
            with open(src, "w", encoding="utf-8", newline="") as f:
                f.write(s.replace(f"Kotlin edit {n}", f"Kotlin edit {n + 1}"))
            t0 = time.time()
            r = subprocess.run([os.path.join(ROOT, "projects", "kotlin-k", "gradlew.bat"), ":app:assembleDebug", "-q"], cwd=os.path.join(ROOT, "projects", "kotlin-k"), env=env, capture_output=True, text=True)
            built = time.time()
            with open(os.path.join(apk, "app-debug.apk"), "rb") as a, open(os.path.join(served, "kotlin-k.apk"), "wb") as b:
                b.write(a.read())
            open_project(K, "K")
            _, ok = wait(has(f"Kotlin edit {n + 1}"), 20)
            check(f"changed app without reinstalling Mate: edit {n + 1}", ok and r.returncode == 0, f"build {built - t0:.1f} s, then {time.time() - built:.1f} s to see it")
            close()
    finally:
        server.terminate()


for step in [globals()[n] for n in sys.argv[1:]] or (kotlin, java, samples, switches, reload):
    step()
