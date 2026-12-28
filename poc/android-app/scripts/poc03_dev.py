"""POC-03: Fast Refresh from a dev server inside Mate, and a bundle for another RN version.

The Metro server is started by this script: TUMR cannot run it next to the host (TB-11).
"""
import os, re, subprocess, time
from poc01 import ROOT, check, home, tap, tumr, ui, wait
from poc03 import A, B, close, has, set_mode

SAMPLE = os.path.abspath(os.path.join(ROOT, "..", "..", "sample-app", "Maison-Vale-React_Native"))
RN = os.path.join(ROOT, "projects", "rn")


def edit(name, word):
    path = os.path.join(RN, name)
    s = open(path, encoding="utf-8", newline="").read()
    n = int(re.search(word + r" edit (\d+)", s).group(1))
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(s.replace(f"{word} edit {n}", f"{word} edit {n + 1}"))
    return f"{word} edit {n + 1}", time.time()


def dev():
    set_mode("DEV")
    tap(home(), A)
    t, ok = wait(has("Count: 0"), 120)
    check("A loads from the dev server", ok, "" if ok else str(list(t)))
    if not ok:
        return
    for _ in range(2):
        tap(t, "Add one")
        time.sleep(0.6)
    wait(has("Count: 2"))
    for _ in range(5):
        text, t0 = edit("Counter.js", "Counter")
        t, ok = wait(has(text), 30)
        check(f"Fast Refresh: {text}", ok, f"{time.time() - t0:.1f} s (includes up to one UI read); state kept: {has('Count: 2')(t)}")
    close()
    tap(home(), B)
    _, ok = wait(has("List edit"), 60)
    check("B loads from the same dev server", ok)
    text, _ = edit("List.js", "List")
    check(f"Fast Refresh: {text}", wait(has(text), 30)[1])
    close()


def mismatch():
    set_mode("FRESH")
    tap(home(), "Open Wrong version (rn)")
    time.sleep(6)
    print("wrong version, on screen:", list(ui()))
    print("wrong version, problems:", [l.strip()[:260] for l in tumr("problems").splitlines() if "ersion" in l])
    print("wrong version, log:", [l[:300] for l in tumr("logs", "--source", "logcat", "--grep", "ersion mismatch", "-n", "3").splitlines()])
    close()


metro = subprocess.Popen(
    ["node", "node_modules/react-native/cli.js", "start", "--config", os.path.join(RN, "metro.config.js"), "--host", "127.0.0.1", "--port", "8081", "--no-interactive"],
    cwd=SAMPLE, stdout=open(os.path.join(os.environ["TEMP"], "metro-poc03.log"), "w"), stderr=subprocess.STDOUT)
try:
    time.sleep(10)
    dev()
finally:
    subprocess.run(["taskkill", "/PID", str(metro.pid), "/T", "/F"], capture_output=True)
mismatch()
