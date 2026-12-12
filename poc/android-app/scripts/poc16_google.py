"""POC-16, part 2: push messages and Google sign-in, in Preview and in Full.

usage: python poc/android-app/scripts/poc16_google.py preview | full | listen
On a phone set MATE_PHONE=1 and MATE_SERIAL; the owner chooses the Google account there.
The push token is shown on the screen only, never logged or printed.
"""
import sys
import poc15
from mate_start import *
from poc01 import ROOT, check, ui

APP = os.path.join(ROOT, "projects", "google-test")
APK = os.path.join(APP, "app", "build", "outputs", "apk", "debug", "app-debug.apk")
GOOGLE = "com.tumr.matetest"
has, until, tap = poc15.has, poc15.until, poc15.tap


def heard(key, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if m := re.findall(rf"CHECK google-test {key} ((?:ok|failed)[^\r\n]*)", adb("logcat", "-d", "-v", "raw")):
            return re.sub(r"\S+@\S+", "(address)", m[-1])[:230]
        time.sleep(0.7)
    return "no answer"


def use(where):
    until(has("Push:"), 40)
    for button, key in (("PUSH TOKEN", "push"), ("SIGN IN WITH GOOGLE", "google-sign-in")):
        if key == "google-sign-in" and not os.environ.get("MATE_PHONE"):
            continue  # the emulator has no Google account
        t = ui()
        tap(t, next(k for k in t if k.upper() == button))
        print(f"{where:8} {key:15} {heard(key, 120 if os.environ.get('MATE_PHONE') else 25)}", flush=True)


def preview():
    limits = Limits(mine=lambda l: "CHECK " in l)
    run = Run(APP, say=lambda *_: None)
    adb("logcat", "-c")
    run.open()
    use("Preview")
    print("         card:", limits.found or "none")
    limits.stop()
    run.stop()


def full():
    adb("install", "-r", "-t", APK)
    adb("logcat", "-c")
    adb("shell", "am", "start", "-n", f"{GOOGLE}/.MainActivity")
    use("Full")


def listen():
    print("push message:", heard("push-message", 1500))


if __name__ == "__main__":
    globals()[sys.argv[1]]()
