"""POC-03 test driver: two React Native projects in one host, in each switching mode.

usage: python poc/android-app/scripts/poc03.py [SWAP FRESH BOTH PROCESS]
"""
import re, sys, time
from poc01 import check, home, tap, tumr, ui, wait

A, B = "Open Counter (rn)", "Open List (rn)"


def has(text):
    return lambda t: any(text in k for k in t)


def key(tree, text):
    return next(k for k in tree if text in k)


separate = False  # PROCESS mode: `tumr logs` has only the app's main process, so read the device's log


def log(text, n=1000):
    if separate:
        return [l for l in tumr("device", "logs", "--grep", text, "--minutes", "12").splitlines() if text in l]
    return [l for l in tumr("logs", "--source", "logcat", "--grep", text, "-n", str(n)).splitlines() if "logcat" in l]


def stamps(text):
    """Log lines that carry a time, oldest first, as (time in ms, line)."""
    return sorted((int(m.group(1)), l) for l in log(text) if (m := re.search(r"at=(\d+)", l)))


def open_project(label, name, seconds=40, word="shown"):
    """Returns (the page said it was drawn, milliseconds from the activity's start to that)."""
    before = max([t for t, _ in stamps(f"{word} {name}")], default=0)
    tap(home(), label)
    end = time.time() + seconds
    while time.time() < end:
        new = [x for x in stamps(f"{word} {name}") if x[0] > before]
        if new:
            return new[-1][1], new[-1][0] - max([t for t, _ in stamps(f"open {name}")], default=0)
        time.sleep(0.3)
    return None, 0


def close():
    tap(wait(has("Close project"))[0], "Close project")
    return wait(has("TUMR Mate POC"))[1]


def memory():
    m = re.search(r'"pss_kb": (\d+)', tumr("app", "perf"))
    return int(m.group(1)) // 1024 if m else 0


def set_mode(mode):
    for _ in range(6):
        t = home()
        if f"RN mode: {mode}" in t:
            return
        tap(t, key(t, "RN mode:"))
        time.sleep(1)
    raise SystemExit(f"mode {mode} not reachable")


def clean(line, name):
    """No other project's global. A kept engine (BOTH) finds its own value again: that is right."""
    return bool(line) and any(f"global={g} " in line for g in ("none", name))


def run(mode):
    global separate
    separate = mode == "PROCESS"
    print(f"=== {mode}", flush=True)
    set_mode(mode)
    line, ms = open_project(A, "A")
    if not check("A opens", bool(line), f"{ms} ms"):
        print(list(ui()), tumr("problems"))
        return close()
    t, _ = wait(has("Count: 0"))
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    check("A reacts", wait(has("Count: 2"))[1])
    close()
    line, ms = open_project(B, "B")
    check("B opens after A", bool(line), f"{ms} ms")
    check("B does not see A's global", clean(line, "B"), line or "")
    ticks = len(log("tick A"))
    time.sleep(4)
    check("A's timer stopped", len(log("tick A")) == ticks, f"{len(log('tick A')) - ticks} ticks in 4 s")
    close()

    first, times, good = memory(), [], 0
    for _ in range(10):
        for label, name in ((A, "A"), (B, "B")):
            line, ms = open_project(label, name)
            good += clean(line, name)
            times.append(ms)
            close()
    times.sort()
    last = memory()
    check("switches", good == 20, f"{good} of 20")
    print(f"      switch: median {times[10]} ms, worst {times[-1]} ms; Mate memory {first} -> {last} MB", flush=True)

    open_project(B, "B")
    t, _ = wait(has("Throw in B"))
    tap(t, "Throw in B")
    time.sleep(5)
    t = ui()
    print("      after the error:", [k for k in t if "RN:" in k or "Mate" in k] or list(t)[:4], flush=True)
    print("      tumr problems:", [l.strip()[:150] for l in tumr("problems").splitlines() if "POC-03" in l][:2], flush=True)
    if "Close project" in t:
        close()
    check("Mate still running", has("TUMR Mate POC")(home()))
    line, ms = open_project(A, "A")
    check("A opens after B failed", bool(line), f"{ms} ms")
    close()


if __name__ == "__main__":
    for m in sys.argv[1:] or ["SWAP", "FRESH", "BOTH", "PROCESS"]:
        run(m)
