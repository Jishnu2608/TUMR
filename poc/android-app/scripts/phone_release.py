"""POC-09 on a real phone: are camera and microphone free after a careless project is closed?

usage: python poc/android-app/scripts/phone_release.py
Needs camera and microphone already allowed by the owner. Never reads or taps outside Mate.
"""
import os, re, time

os.environ["MATE_PHONE"] = "1"
from poc01 import PKG, check, home, tap, tumr, ui, wait
from poc03 import close, has, set_mode
from poc08_09 import crashes, line

RN, K = "Open RN hardware (rn)", "Open Kotlin app (apk)"


def held():
    """(microphones, cameras) in use, as Mate sees them."""
    m = re.search(r"Recording now: (\d+); cameras in use: (\d+)", line(ui(), "Recording now:"))
    return (int(m.group(1)), int(m.group(2))) if m else None


def hold(test, kind, mode, rounds):
    set_mode(mode)
    free = 0
    for _ in range(rounds):
        tap(home(), RN)
        t, _ = wait(has(f"Test {test}"), 30)
        tap(t, f"Test {test}")
        ok = wait(has(f"{test}: ok"), 12)[1]
        close()
        time.sleep(2)
        free += ok and held() == (0, 0)
        if held() != (0, 0):
            print("      still held (microphones, cameras):", held())
            tumr("app", "restart", PKG)
            time.sleep(4)
    check(f"{kind} free after closing, {mode}", free == rounds, f"{free} of {rounds}")


print("at the start:", held())
hold("HoldCamera", "camera", "PROCESS", 5)
hold("Hold", "microphone", "PROCESS", 5)
hold("HoldCamera", "camera", "FRESH", 1)
crashes()
