"""POC-12 + POC-01 test driver. Uses only the installed `tumr` CLI (no adb, no Gradle).

usage: python poc/android-app/scripts/poc01.py lifecycle|switch|edits
"""
import os, re, subprocess, sys, time

TUMR = os.path.join(os.environ["LOCALAPPDATA"], "Toolchain Universal Mobile Runtime", "tumr.exe")
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
MAIN = os.path.join(ROOT, "host", "app", "src", "main", "kotlin", "com", "tumr", "mate", "poc", "MainActivity.kt")
PKG = os.environ.get("MATE_PKG", "com.tumr.mate.poc")
OPEN = {"a": "Open Calculator (react-native)", "b": "Open Notes (expo)", "c": "Open Shop (flutter)"}


def tumr(*args):
    r = subprocess.run([TUMR, *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    return (r.stdout or "") + (r.stderr or "")


def ours():
    """Whether Mate is the app in front. Asks Android only for the focused window and keeps only
    yes or no: never which other app the owner is using."""
    env = {**os.environ, "ANDROID_ADB_SERVER_PORT": "5137"}
    r = subprocess.run([r"D:\UMR\android-sdk\platform-tools\adb.exe", "shell", "dumpsys window | grep mCurrentFocus"], capture_output=True, text=True, env=env)
    return PKG in (r.stdout or "") or "com.tumr.matetest" in (r.stdout or "")  # POC-16: our Google test app


def guard():
    """On a phone the screen belongs to the owner: look and tap only while Mate is in front."""
    if os.environ.get("MATE_PHONE") and not ours() and (time.sleep(2) or not ours()):
        raise SystemExit("STOPPED: another app is in front on the phone; nothing was read or tapped")


def ui():
    guard()
    out = {}
    for line in tumr("ui").splitlines():
        m = re.match(r"\s+\w+\s+(.*?)\s+at (\d+),(\d+)", line)
        if m:
            out[m.group(1)] = (m.group(2), m.group(3))
    return out


def wait(pred, seconds=30):
    end = time.time() + seconds
    while True:
        t = ui()
        if pred(t) or time.time() > end:
            return t, bool(pred(t))


def tap(tree, text):
    guard()
    tumr("input", "tap", *tree[text])


def home():
    return wait(lambda t: "TUMR Mate POC" in t)[0]


def check(name, ok, detail=""):
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}", flush=True)
    return ok


def lifecycle():
    tap(home(), OPEN["a"])
    t, ok = wait(lambda t: "Taps: 0" in t)
    check("open project", ok)
    for _ in range(3):
        tap(t, "Tap")
        time.sleep(0.5)
    _, ok = wait(lambda t: "Taps: 3" in t)
    check("tap counted 3 times", ok)
    print(tumr("device", "rotate").strip())
    t, ok = wait(lambda t: "Taps: 3" in t)
    check("state kept after rotation", ok, str(list(t)[:3]))
    print(tumr("device", "rotate", "right").strip())
    wait(lambda t: "Taps: 3" in t)
    tumr("input", "key", "home")
    time.sleep(2)
    check("in background", "Taps: 3" not in ui())
    tumr("app", "launch", PKG)
    t, ok = wait(lambda t: "Taps: 3" in t)
    check("state kept after background", ok, str(list(t)[:3]))
    tumr("input", "key", "back")
    _, ok = wait(lambda t: "TUMR Mate POC" in t)
    check("back closes the project", ok)


def switch(rounds=10):
    good = 0
    for i in range(rounds):
        for pid, label in OPEN.items():
            tap(home(), label)
            t, a = wait(lambda t: "Close project" in t)
            if a:
                tap(t, "Close project")
            _, b = wait(lambda t: "TUMR Mate POC" in t)
            good += a and b
    check("open and close", good == rounds * 3, f"{good} of {rounds * 3}")
    print(tumr("app", "perf"))


def edits(n=10):
    times = []
    for _ in range(n):
        src = open(MAIN, encoding="utf-8", newline="").read()
        cur = int(re.search(r"Edit cycle (\d+)", src).group(1))
        new = f"Edit cycle {cur + 1}"
        t0 = time.time()
        with open(MAIN, "w", encoding="utf-8", newline="") as f:
            f.write(src.replace(f"Edit cycle {cur}", new))
        _, ok = wait(lambda t: new in t, 120)
        times.append(time.time() - t0)
        check(new, ok, f"{times[-1]:.1f} s from save to seen (includes up to one UI read)")
    times.sort()
    print(f"median {times[len(times) // 2]:.1f} s, worst {times[-1]:.1f} s")


if __name__ == "__main__":
    {"lifecycle": lifecycle, "switch": switch, "edits": edits}[sys.argv[1]]()
