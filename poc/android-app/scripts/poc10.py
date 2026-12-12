"""POC-10 test driver: opens the projects with native modules of their own, whatever Mate has.

usage: python poc/android-app/scripts/poc10.py <what Mate was built with>
"""
import os, subprocess, sys, time
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import A, close, has, open_project, set_mode

PROJECTS = [("needs-battery", "Open Needs battery (rn)", "C"), ("needs-stepper1", "Open Needs stepper 1 (rn)", "S"), ("needs-stepper2", "Open Needs stepper 2 (rn)", "D")]

print("=== Mate has:", sys.argv[1], flush=True)
set_mode("FRESH")
for folder, label, name in PROJECTS:
    fit = subprocess.run(["node", "scripts/modules.mjs", "check", f"projects/{folder}"], cwd=ROOT, capture_output=True, text=True)
    opened, _ = open_project(label, name)
    shown = "did not draw"
    if opened:
        t, _ = wait(has("Result:"))
        tap(t, "Use module")
        time.sleep(4)
        t = ui()
        shown = next((k for k in t if k.startswith("Result:") or k.startswith("RN: stopped")), "?")
        if any("RN: stopped" in k for k in t):
            shown = next(k for k in t if "RN: stopped" in k)
    works = shown.startswith("Result:") and shown.split(": ")[1].isdigit()
    close()
    check(f"check was right for {folder}", works == (fit.returncode == 0), f"check: '{fit.stdout.strip()}'; really: '{shown}'")
got, ms = open_project(A, "A")
check("plain React Native project still works", bool(got))
close()
print("problems:", [l.strip()[:170] for l in tumr("problems").splitlines() if "ERROR" in l])
