"""POC-17 test driver: projects with downloaded native parts, in the standard and the custom Mate.

usage: MATE_PKG=<app id> python poc/android-app/scripts/poc17.py [project ...]
"""
import sys
import mate_start
from poc14 import *

mate_start.detect = lambda f, real=detect: "android" if os.path.basename(f) in ANDROID else real(f)
WHICH = "custom" if PKG.endswith(".custom") else "standard"
for i in sys.argv[1:] or ("r-community", "f-community", "r-clean", "e-battery", "f-clean", "k-clean", "w-clean"):
    limits = Limits(mine=lambda l: "CHECK " in l)
    run = Sample(folder(i), say=lambda *_: None)
    adb("logcat", "-c")
    pid = adb("shell", "pidof", PKG)
    try:
        run.open()
        found = heard(i, 70)
        time.sleep(4)
        found.update({k: v for k, v in heard(i, 1).items() if k not in found})
    except (Failed, Refused) as e:
        found = {"opened": False, "why": " ".join(str(e).split())[:160]}
    now = adb("shell", "pidof", PKG)
    found["mate"] = "runs" if now and (not pid or now == pid) else "restarted"
    found["card"] = limits.found or "none"
    print(f"{WHICH:8} {i:12} {found}", flush=True)
    limits.stop()
    run.stop()
