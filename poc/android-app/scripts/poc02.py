"""POC-02 test driver: web projects inside the Mate host. `tumr` CLI only, apart from the two
dev servers, which TUMR cannot run next to the host today (logged as a TUMR problem).

usage: python poc/android-app/scripts/poc02.py
"""
import os, re, subprocess, sys, time
from poc01 import ROOT, check, home, tap, tumr, ui, wait

REPO = os.path.abspath(os.path.join(ROOT, "..", ".."))
VITE = os.path.join(REPO, "apps", "desktop", "ui", "node_modules", "vite", "bin", "vite.js")
P1, P2 = (os.path.join(ROOT, "projects", p) for p in ("web-vite", "web-html"))
W1, W2 = "Open Vite page (web)", "Open HTML page (web)"


def has(text):
    return lambda t: any(text in k for k in t)


def key(tree, text):
    return next(k for k in tree if text in k)


def edit(path, pattern):
    """Raises the number after `pattern`; returns the new text and when it was saved."""
    s = open(path, encoding="utf-8", newline="").read()
    n = int(re.search(pattern + r" (\d+)", s).group(1))
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(s.replace(f"{pattern} {n}", f"{pattern} {n + 1}"))
    return f"{pattern} {n + 1}", time.time()


def shown(text=""):
    """How many times a page said it was drawn (its own console line). `tumr ui` sometimes returns
    an outdated tree for WebView content, so it cannot be the only witness."""
    return tumr("logs", "--source", "logcat", "--grep", f"shown {text}", "-n", "1000").count("MateWeb")


def wait_shown(text, before, seconds=30):
    end = time.time() + seconds
    while time.time() < end:
        if shown(text) > before:
            return True
        time.sleep(0.2)
    return False


def open_project(label, text):
    tap(home(), label)
    return wait(has(text))


def close():
    tap(ui(), "Close project")
    home()


def run():
    t, ok = open_project(W1, "Count: 0")
    check("Vite page opens", ok)
    for _ in range(2):
        tap(t, key(t, "Add one"))
        time.sleep(0.5)
    t, ok = wait(has("Count: 2"))
    check("page reacts to taps", ok)
    print(tumr("device", "rotate").strip())
    _, ok = wait(has("Count: 2"))
    check("page state kept after rotation", ok)
    print(tumr("device", "rotate", "right").strip())
    wait(has("Count: 2"))

    for _ in range(5):
        text, t0 = edit(os.path.join(P1, "src", "main.ts"), "Vite edit")
        ok = wait_shown(text, 0)
        check(f"{text} without touching the phone", ok, f"{time.time() - t0:.1f} s from save to page drawn")
        time.sleep(2)

    t = ui()
    tap(t, key(t, "Throw error"))
    time.sleep(6)
    print("--- tumr problems\n" + tumr("problems").strip())
    print("--- tumr logs\n" + tumr("logs", "--source", "logcat", "--grep", "MateWeb", "-n", "3").strip())

    tap(ui(), "Kill page")
    _, ok = wait(has("Web: Crashed"))
    check("page crash leaves Mate running", ok)
    close()
    again = 0
    for i in range(5):
        t, ok = open_project(W1, "Count: 0")
        again += ok
        if not ok:
            print("seen instead:", list(t))
            print(tumr("logs", "--source", "logcat", "--grep", "MateWeb", "-n", "6").strip())
        if i < 4:
            tap(ui(), "Kill page")
            wait(has("Web: Crashed"))
        close()
    check("crashed project opens again", again == 5, f"{again} of 5")

    t, ok = open_project(W2, "HTML edit")
    check("HTML page opens", ok)
    check("storage not shared with the other project", has("Storage owner: none")(t))
    text, t0 = edit(os.path.join(P2, "index.html"), "HTML edit")
    time.sleep(8)
    check("HTML page reloads by itself", has(text)(ui()))
    tap(ui(), "Reload")
    _, ok = wait(has(text))
    check("HTML page shows the change after Reload", ok)
    close()

    print(tumr("app", "perf").split('"limits"')[0])
    good = 0
    for _ in range(10):
        for label in (W1, W2):
            before = shown()
            tap(home(), label)
            good += wait_shown("", before)
            close()
    check("switches", good == 20, f"{good} of 20")
    print(tumr("app", "perf").split('"limits"')[0])


servers = [
    subprocess.Popen(["node", VITE, P1, "--host", "127.0.0.1", "--port", "5301", "--strictPort"], stdout=subprocess.DEVNULL),
    subprocess.Popen([sys.executable, "-m", "http.server", "5302", "--bind", "127.0.0.1", "--directory", P2], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL),
]
try:
    time.sleep(4)
    run()
finally:
    for s in servers:
        s.terminate()
