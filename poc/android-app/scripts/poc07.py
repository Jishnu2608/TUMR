"""POC-07 test driver: TUMR's hardware sample, installed normally and then hosted by Mate; plus the
same kind of hardware from a React Native project.

usage: python poc/android-app/scripts/poc07.py installed|hosted|rn|compare
Emulator only: it answers Android's permission prompts. On a phone, the owner answers them.
"""
import json, os, re, sys, time
import poc03
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import close, has, open_project, set_mode

OUT = os.path.join(ROOT, "results", "poc-07")
TESTS = [("camera_rear_photo", "Rear camera: photo"), ("camera_front_photo", "Front camera: photo"), ("camera_video", "Rear camera: 2 s video"),
         ("flashlight", "Flashlight: 1 s"), ("mic_record", "Microphone: record 2 s"), ("audio_playback", "Speaker: 1 s tone"), ("biometric", "Biometric prompt"),
         ("location", "Location: one fix"), ("background_location", "Background location: ask"), ("contacts_undeclared", "Contacts: read"),
         ("sensors", "Sensors: 2 s of readings"), ("bluetooth_scan", "Bluetooth LE: 5 s scan"), ("nfc", "NFC: hold a tag"), ("vibration", "Vibration: 0.3 s"), ("notification", "Notification: post one")]
ALLOW = ("While using the app", "Allow", "Allow only while using the app")


def results():
    out = []
    for l in tumr("device", "logs", "--tag", "TumrHw", "--minutes", "30").splitlines():
        if m := re.search(r'(\{"test":.*\})', l):
            try:
                out.append(json.loads(m.group(1)))
            except ValueError:
                pass
    return out


def find(label):
    """Scrolls to the button whose text starts with `label`."""
    for move in (None, *["up"] * 7, *["down"] * 8):
        if move:
            tumr("input", "swipe", *(("540", "1700", "540", "900") if move == "up" else ("540", "900", "540", "1700")))
            time.sleep(0.8)
        t = ui()
        for k in t:
            if k.startswith(label) and 300 < int(t[k][1]) < (2730 if os.environ.get("MATE_PHONE") else 2250):
                return t, k
    raise SystemExit(f"no button {label}: {list(ui())[:12]}")


def hardware(kind):
    got = {}
    for test, label in TESTS:
        before = len([r for r in results() if r["test"] == test])
        t, k = find(label)
        tap(t, k)
        prompts, end, result = [], time.time() + 45, None
        while time.time() < end and not result:
            new = [r for r in results() if r["test"] == test][before:]
            result = next((r for r in new if r["result"] != "started"), None)
            if result:
                break
            t = ui()
            if any(x == "Location permission" for x in t):  # Android's settings page, not a prompt
                prompts.append("Android's settings page")
                tumr("input", "key", "back")
            elif button := next((b for b in ALLOW if b in t), None):
                prompts.append(next((x for x in t if x.startswith("Allow ") and "to" in x), button)[:60])
                tap(t, button)
            time.sleep(1)
        result = result or {"result": "no answer", "detail": ""}
        got[test] = {"result": result["result"], "detail": result["detail"], "prompts": prompts}
        print(f"{test:22} {result['result']:12} {result['detail'][:90]}  {prompts or ''}", flush=True)
    with open(os.path.join(OUT, f"{kind}.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(got, f, indent=1)


def rn():
    set_mode("FRESH")
    line, _ = open_project("Open RN hardware (rn)", "H")
    check("React Native project opens", bool(line))
    for name in ("Camera", "Microphone", "Sensor", "Vibrate"):
        tap(wait(has(f"Test {name}"))[0], f"Test {name}")
        for _ in range(12):
            t = ui()
            if any(k.startswith(f"{name}:") for k in t):
                break
            button = next((b for b in ALLOW if b in t), None)
            if button:
                print("      prompt:", next((x for x in t if x.startswith("Allow ")), button)[:80])
                tap(t, button)
            time.sleep(1)
        got = next((k for k in t if k.startswith(f"{name}:")), "no answer")
        check(f"React Native: {name}", ": ok" in got, got)
    close()


def compare():
    a, b = (json.load(open(os.path.join(OUT, f"{k}.json"), encoding="utf-8")) for k in ("installed", "hosted"))
    same = [t for t, _ in TESTS if a[t]["result"] == b[t]["result"]]
    for t, _ in TESTS:
        print(f"{t:22} installed: {a[t]['result']:12} in Mate: {b[t]['result']:12} {'' if t in same else '<-- differs: ' + b[t]['detail'][:120]}")
    check("same result inside Mate", len(same) == len(TESTS), f"{len(same)} of {len(TESTS)}")


if __name__ == "__main__":
    step = sys.argv[1]
    if step == "hosted":
        tap(home(), "Open Hardware (apk)")
        wait(has("TUMR hardware tests"), 40)
        hardware("hosted")
        close()
    elif step == "installed":
        hardware("installed")
    else:
        {"rn": rn, "compare": compare}[step]()
