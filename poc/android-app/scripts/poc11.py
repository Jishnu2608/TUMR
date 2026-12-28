"""POC-11 test driver: the same projects inside Mate and as standalone release apps.

usage: python poc/android-app/scripts/poc11.py mate | alone <folder with the exported APKs>
Emulator only: `alone` switches flight mode on and off again in Android's settings.
"""
import os, sys, time
import poc03
from poc01 import check, home, tap, tumr, ui, wait
from poc03 import close, has, set_mode

APPS = {"Maison-Vale-React_Native": ("Open Sample RN (rn)", "com.tumr.samples.maisonvale"), "Tern-Expo": ("Open Sample Expo (rn)", "com.tumr.samples.tern"),
        "Orrin-Flutter": ("Open Sample Flutter (dart)", "com.tumr.samples.orrin")}


def calculate(name, where):
    """7 + 8 = 15 on the sample calculators."""
    t, ok = wait(lambda t: "7" in t and "8" in t and "+" in t and "=" in t, 40)
    if not ok:
        return check(f"{name} {where}: opens", False, str([k for k in t if k][:8]))
    for key in ("7", "+", "8", "="):
        tap(t, key)
        time.sleep(0.6)
    check(f"{name} {where}: opens and calculates", wait(has("15"), 8)[1])


def flight_mode(on):
    tumr("app", "launch", "com.android.settings")
    time.sleep(3)
    for label in ("Network & internet", "Airplane mode"):
        t, ok = wait(lambda t: label in t, 10)
        if not ok:
            return False
        tap(t, label)
        time.sleep(2)
    for _ in range(3):
        tumr("input", "key", "home")
    return True


if sys.argv[1] == "mate":
    set_mode("PROCESS")
    for name, (label, _) in APPS.items():
        tap(home(), label)
        calculate(name, "inside Mate")
        close()
else:
    apps = [(n, p) for n, (_, p) in APPS.items()] + [("kotlin-k", "com.example.kotlink"), ("java-j", "com.example.javaj")]
    for name, package in apps:
        out = tumr("app", "install", os.path.join(sys.argv[2], f"{name}.apk"))
        # an older development install of a sample must not pass for the release app
        release = '"debuggable": false' in tumr("app", "info", package)
        check(f"{name}: release app installs", "failed" not in out and release, "" if release else out[-300:])
    time.sleep(5)
    print("flight mode on:", flight_mode(True))
    for name, package in apps:
        tumr("app", "launch", package)
        if name.startswith("sample"):
            calculate(name, "alone, in flight mode")
        else:
            check(f"{name} alone, in flight mode: opens", wait(has("edit"), 20)[1])
    print("flight mode off:", flight_mode(False))
