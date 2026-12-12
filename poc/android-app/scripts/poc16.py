"""POC-16 test driver: what happens at a limit while a project runs? Emulator only.

usage: python poc/android-app/scripts/poc16.py web | card [project ...] | quiet | switch
"""
import sys
import mate_start
from poc14 import *
from poc01 import check, tumr, ui
import poc15

mate_start.detect = lambda f, real=detect: "android" if os.path.basename(f) in ANDROID else real(f)
CARD = "Not available in Preview"
has, until, tap = poc15.has, poc15.until, poc15.tap
EXPECT = {"k-screens": "activities", "k-service": "services", "k-splash": "activities", "j-provider": "providers", "j-permission": "permissions", "j-link": "links",
          "r-throw": "module-missing", "e-throw": "module-missing", "f-throw": "module-missing", "k-key": None, "k-library": None, "j-reminder": None}


def web():
    """Web pages inside projects: do they work, and does one project see the other's storage?"""
    def said(i):
        adb("logcat", "-c")
        r = Sample(folder(i), say=lambda *_: None)
        r.open()
        end, m = time.time() + 60, None
        while time.time() < end and not m:
            m = re.search(rf"CHECK {i} web-view ok ?([^\r\n]*)", adb("logcat", "-d", "-v", "raw"))
            time.sleep(0.7)
        time.sleep(1)
        r.stop()
        return m.group(1).strip() if m else None
    first = said("k-web")
    check("Kotlin: web page works", first is not None, f"storage: {first}")
    other = said("j-web")
    check("Java: web page at the same address does not see Kotlin's storage", other in ("empty", "j-web"), f"storage: {other}")
    again = said("k-web")
    check("Kotlin: its own storage is kept", again == "k-web", f"storage: {again}")
    check("Expo: web page works", said("e-web") is not None)


def card(which):
    """Does the card appear by itself when a project meets its limit?"""
    seen = 0
    for i in which or EXPECT:
        limits = Limits(mine=lambda l: "CHECK " in l)
        r = Sample(folder(i), say=lambda *_: None)
        pid = None
        try:
            time.sleep(1)
            r.open()
            pid = adb("shell", "pidof", PKG)
            t, ok = until(has(CARD), 45 if EXPECT[i] and i[0] in "ref" else 15)
            text = next((k for k in t if "Preview" in k and k != CARD and "Stay" not in k), "")
            ok = bool(ok)
            seen += ok
            if EXPECT[i]:
                check(f"{i}: card", ok and EXPECT[i] in limits.found, f"{limits.found}")
            else:
                print(f"      {i}: {'card' if ok else 'no sign in the log: only the check before opening can tell'}", flush=True)
            if ok:
                tap(t, "STAY IN PREVIEW" if "STAY IN PREVIEW" in t else "Stay in Preview")
            check(f"{i}: Mate runs on", adb("shell", "pidof", PKG) == pid)
        finally:
            limits.stop()
            r.stop()


def quiet():
    """Projects without limits: no card may appear."""
    for i in ("w-clean", "r-clean", "e-battery", "f-clean", "k-clean", "j-clean"):
        limits = Limits(mine=lambda l: "CHECK " in l)
        r = Sample(folder(i), say=lambda *_: None)
        r.open()
        heard(i, 45)
        time.sleep(4)
        check(f"{i}: no card", not limits.found and not has(CARD)(ui()), str(limits.found))
        limits.stop()
        r.stop()


def switch():
    """The whole way: a limit appears, the user chooses Full, the same project opens as Full."""
    limits = Limits()
    r = Run(poc15.K, say=lambda *_: None)
    r.open()
    t, _ = until(has("Full:"), 40)
    tap(t, "Third")
    t, ok = until(has(CARD), 10)
    check("the card names the limit", ok, str(limits.found))
    tap(t, "OPEN FULL" if "OPEN FULL" in t else "Open Full")
    t0 = time.time()
    while limits.choice is None and time.time() - t0 < 10:
        time.sleep(0.2)
    check("TUMR hears the choice", limits.choice == "full")
    r.stop()
    limits.stop()
    out = tumr("run", poc15.K, "--profile", "standard")
    t, ok = until(lambda t: f"Package: {poc15.FULL_PKG}" in t, 40)
    check("the project opens as Full", ok, f"{time.time() - t0:.0f} s after the choice" if ok else out[-200:])
    tap(t, "Third")
    check("the same button works there", until(has("Third screen of K"), 10)[1])
    tumr("run", poc15.K, "--stop")
    adb("uninstall", poc15.FULL_PKG)


if __name__ == "__main__":
    globals()[sys.argv[1]](*([sys.argv[2:]] if sys.argv[1] == "card" else []))
