"""POC-08 (permissions) and POC-09 (switching under load) test driver.

usage: python poc/android-app/scripts/poc08_09.py permissions|switching [part ...]
Emulator only: it answers Android's prompts and changes Android's settings. On a phone the owner does.
"""
import re, sys, time
from poc01 import check, home, tap, tumr, ui, wait
from poc03 import A, close, has, set_mode

K, RN, PKG = "Open Kotlin app (apk)", "Open RN hardware (rn)", "com.tumr.mate.poc"


def line(tree, start):
    return next((k for k in tree if k.startswith(start)), "")


def press(label, seconds=10):
    t, ok = wait(lambda t: label in t, seconds)
    if ok:
        tap(t, label)
        time.sleep(1.5)
    return ok


def set_microphone(option):
    """From Mate or a hosted app: Android's settings, Microphone, `option`; then back as far as needed."""
    press("App settings")
    press("Permissions")
    press("Microphone")
    press(option)
    time.sleep(2)


def back_to(text, tries=6):
    for _ in range(tries):
        t = ui()
        if has(text)(t):
            return t
        tumr("input", "key", "back")
        time.sleep(1.5)
    return ui()


def prompt():
    return line(wait(has("record audio?"), 5)[0], "Allow ")


def permissions():
    home()
    set_microphone("Ask every time")
    back_to("TUMR Mate POC")

    tap(home(), K)
    wait(has("Mic: not used"), 30)
    for attempt in (1, 2):
        press("Hold microphone")
        asked = prompt()
        refused = press("Don’t allow", 3)
        t, ok = wait(has("Mic: denied"), 8)
        check(f"Kotlin app: refusal {attempt} is answered, app runs on", ok, f"prompt: {bool(asked)}, pressed: {refused}")
    press("Hold microphone")
    print("      third time: prompt shown:", bool(prompt()), "|", line(ui(), "Mic:"))
    back_to("Kotlin edit", 1)
    close()

    set_mode("FRESH")
    tap(home(), RN)
    press("Test Microphone", 30)
    asked = prompt()
    print("      React Native project, after the Kotlin app was refused: prompt shown:", bool(asked), "|", line(ui(), "Microphone:"))
    if asked:
        press("Don’t allow", 3)
    print("     ", line(wait(has("Microphone:"), 5)[0], "Microphone:"))
    close()

    set_microphone("Ask every time")
    back_to("TUMR Mate POC")
    tap(home(), RN)
    press("Test Microphone", 30)
    asked = prompt()
    press("While using the app", 3)
    t, ok = wait(has("Microphone: ok"), 10)
    check("React Native project can ask by itself", bool(asked) and ok, line(t, "Microphone:"))
    close()

    set_microphone("Allow only while using the app")
    back_to("TUMR Mate POC")
    tap(home(), RN)
    press("Test Microphone", 30)
    t, ok = wait(has("Microphone: ok"), 10)
    check("allowed in Android's settings: works without a prompt", ok, line(t, "Microphone:"))
    close()

    tap(home(), K)
    press("Hold microphone", 30)
    check("Kotlin app holds the microphone", wait(has("Mic: holding"), 8)[1])
    press("Add one")
    set_microphone("Don’t allow")
    t = back_to("Kotlin edit", 5)
    print("      after withdrawing it while the app runs, back on:", [k for k in t if k][1:6], "|", line(t, "Count:"), "|", line(t, "Mic:"))
    if "Close project" in t:
        close()
    check("Mate is usable afterwards", has("TUMR Mate POC")(home()))


def holding(label, mode=None):
    """Opens a project that never lets go of the microphone, closes it, and looks who still records."""
    if mode:
        set_mode(mode)
    tap(home(), label)
    if label == K:
        press("Hold microphone", 30)
        ok = wait(has("Mic: holding"), 8)[1]
    else:
        press("Test Hold", 30)
        ok = wait(has("Hold: ok holding"), 8)[1]
    close()
    time.sleep(3)
    left = line(ui(), "Recording now:")
    check(f"microphone free after closing ({label[5:]}{', ' + mode if mode else ''})", ok and left.startswith("Recording now: 0"), f"held: {ok}; {left}")
    if not left.startswith("Recording now: 0"):
        tumr("app", "stop", "--force", PKG)
        time.sleep(1)
        tumr("app", "launch", PKG)
        time.sleep(4)


def microphone():
    home()
    set_microphone("Allow only while using the app")
    back_to("TUMR Mate POC")
    if not has("Recording now: 0")(home()):
        return check("nothing records at the start", False)
    for mode in ("FRESH", "SWAP", "BOTH", "PROCESS"):
        holding(RN, mode)
    for _ in range(10):
        holding(K)


def pid():
    m = re.search(r'"pid": (\d+)', tumr("app", "perf", PKG))
    return m and m.group(1)


def crashes():
    for mode in ("FRESH", "PROCESS"):
        set_mode(mode)
        before = pid()
        tap(home(), RN)
        press("Test Crash", 30)
        time.sleep(6)
        t = ui()
        # Android may start a crashed app again: the same process id is what counts
        after = pid()
        check(f"native crash in a React Native project, {mode}: Mate survives", has("TUMR Mate POC")(t) and before == after, f"process {before} -> {after}")
        if not has("TUMR Mate POC")(t):
            tumr("app", "launch", PKG)
            time.sleep(4)


def lifecycle():
    set_mode("FRESH")
    tap(home(), A)
    t, _ = wait(has("Count: 0"), 30)
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    tumr("device", "rotate")
    check("React Native: state kept after rotation", wait(has("Count: 2"))[1])
    tumr("device", "rotate", "right")
    wait(has("Count: 2"))
    tumr("input", "key", "home")
    time.sleep(20)
    tumr("app", "launch", PKG)
    check("React Native: state kept after 20 s in the background", wait(has("Count: 2"))[1])
    for _ in range(2):
        tumr("input", "key", "power")
        time.sleep(3)
    t, ok = wait(has("Count: 2"), 15)
    if not ok:
        tumr("input", "swipe", "540", "1900", "540", "600")
        t, ok = wait(has("Count: 2"), 10)
    check("React Native: state kept after the screen was off", ok, "" if ok else str(list(t)[:5]))
    close()
    tap(home(), K)
    wait(has("Kotlin edit"), 30)
    tumr("app", "stop", "--force", PKG)
    time.sleep(2)
    tumr("app", "launch", PKG)
    check("Mate killed while a project was open: starts with its list", wait(has("TUMR Mate POC"), 20)[1])
    tap(home(), K)
    check("the same project opens again", wait(has("Kotlin edit"), 30)[1])
    close()


def microphone_process():
    for _ in range(10):
        holding(RN, "PROCESS")


PARTS = {"permissions": [permissions], "switching": [microphone, crashes, lifecycle]}
if __name__ == "__main__":
    for step in [globals()[n] for n in sys.argv[2:]] or PARTS[sys.argv[1]]:
        step()
