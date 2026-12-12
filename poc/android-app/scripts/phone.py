"""Every framework in the one central app, on a real phone (MATE-015).

usage: python poc/android-app/scripts/phone.py [frameworks] [fit] [modes] [kotlin_app]
Touches only Mate's own screens. It never answers a permission prompt, never opens Android's
settings and never rotates or locks the phone: the owner does that (see phone_hardware.py).
"""
import os, re, sys, time

os.environ["MATE_PHONE"] = "1"  # before the helpers: they then look only while Mate is in front
import poc03
from poc01 import check, home, tap, tumr, ui, wait
from poc03 import A, B, clean, close, has, memory, open_project, set_mode

poc03.separate = True  # projects run in processes of their own, which `tumr logs` does not show
E, F = "Open Expo Notes (rn)", "Open Expo Other (rn)"
ALPHA, BETA = "Open Alpha (dart)", "Open Beta (dart)"
K, J = "Open Kotlin app (apk)", "Open Java app (apk)"


def switches(title, pair, rounds=10, word="shown"):
    first, good, times = memory(), 0, []
    for _ in range(rounds):
        for label, name in pair:
            line, ms = open_project(label, name, word=word)
            if not line:  # is it on screen although the phone's log lost the line?
                t = ui()
                drawn = has(f"{name} edit")(t) or has("Asset:")(t)
                print(f"      {name}: no log line; on screen: {drawn}", flush=True)
                good += drawn
            else:
                good += 1
                times.append(ms)
            close()
    times.sort()
    n = rounds * 2
    check(f"{title}: switches", good == n, f"{good} of {n}; median {times[n // 2]} ms, worst {times[-1]} ms; Mate's memory {first} -> {memory()} MB")


def frameworks():
    """The design POC-09 recommends: each project in its own process."""
    set_mode("PROCESS")
    switches("React Native", ((A, "A"), (B, "B")))
    switches("Expo", ((E, "E"), (F, "F")))
    switches("Flutter", ((ALPHA, "Alpha"), (BETA, "Beta")))
    switches("Kotlin and Java, not installed", ((K, "K"), (J, "J")))
    switches("React Native and Flutter", ((A, "A"), (ALPHA, "Alpha")), 5)
    for label in ("Open Sample RN (rn)", "Open Sample Expo (rn)", "Open Sample Flutter (dart)", "Open Sample Kotlin (apk)", "Open Sample Java (apk)"):
        tap(home(), label)
        t, ok = wait(lambda t: all(k in t for k in ("7", "8", "=")), 40)
        if ok:
            for key in ("7", "+", "8", "="):
                tap(t, key)
                time.sleep(0.5)
            ok = wait(has("15"), 8)[1]
        check(f"TUMR's sample: {label[5:]} calculates 7 + 8", ok, "" if ok else str([k for k in t if k][:6]))
        close()


def modes():
    """React Native and Flutter in Mate's own process, for comparison with the emulator."""
    for mode in ("FRESH", "BOTH"):
        set_mode(mode)
        switches(f"React Native, {mode}", ((A, "A"), (B, "B")), 5)
        switches(f"Flutter, {mode}", ((ALPHA, "Alpha"), (BETA, "Beta")), 5, word="drawn")


def fit():
    set_mode("PROCESS")
    for label, name, expected in (("Open Needs battery (rn)", "C", "number"), ("Open Needs stepper 2 (rn)", "D", "number"), ("Open Needs stepper 1 (rn)", "S", "error")):
        open_project(label, name)
        tap(wait(has("Use module"))[0], "Use module")
        time.sleep(3)
        t = ui()
        shown = next((k for k in t if k.startswith(("Result:", "RN: stopped"))), "?")
        good = bool(re.fullmatch(r"Result: \d+", shown)) if expected == "number" else "stopped" in shown
        check(f"{label[5:-5]}", good, f"expected {expected}; {shown}")
        close()
    tap(home(), "Open Other Flutter (dart)")
    check("another Flutter version is refused", wait(has("Other Flutter: built with another"), 10)[1])


def kotlin_app():
    open_project(K, "K")
    t, _ = wait(has("Kotlin edit"))
    check("own text, picture, Application class", "Text from K's resources" in t and "Own picture" in t and "App class: started" in t)
    for button, start, want in (("Use C++", "Native:", "hello from K"), ("Save a file", "File:", "saved by K"), ("Second screen", "Second:", "ActivityNotFound")):
        tap(ui(), button)
        t, ok = wait(has(want), 8)
        check(f"{button}: as on the emulator", ok, next((k for k in t if k.startswith(start)), ""))
    tap(ui(), "Throw in K")
    time.sleep(5)
    check("a crash in the app leaves Mate running", has("TUMR Mate POC")(home()))


def repeat():
    """Flutter again, where the first run missed a few."""
    set_mode("PROCESS")
    switches("Flutter", ((ALPHA, "Alpha"), (BETA, "Beta")), 15)
    switches("React Native and Flutter", ((A, "A"), (ALPHA, "Alpha")), 5)


for step in [globals()[n] for n in sys.argv[1:]] or (frameworks, fit, modes, kotlin_app):
    print("===", step.__name__, flush=True)
    step()
