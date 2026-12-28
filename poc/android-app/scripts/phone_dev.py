"""Web projects and live editing on a phone over USB.

usage: python poc/android-app/scripts/phone_dev.py
Dev servers and the port links (`adb reverse` on TUMR's own adb server) are set up by this script:
TUMR does neither for a hosted project (TB-11). Both are removed at the end.
"""
import os, re, subprocess, sys, time

os.environ["MATE_PHONE"] = "1"
import poc03
from poc01 import ROOT, check, home, ours, tap, tumr, ui, wait
from poc03 import A, close, has, log, set_mode

poc03.separate = True
REPO = os.path.abspath(os.path.join(ROOT, "..", ".."))
RN = os.path.join(ROOT, "projects", "rn")
WEB = os.path.join(ROOT, "projects", "web-vite")
PORTS = (5301, 5302, 8081)


def adb(*args):
    env = {**os.environ, "ANDROID_ADB_SERVER_PORT": "5137"}
    return subprocess.run([r"D:\UMR\android-sdk\platform-tools\adb.exe", *args], capture_output=True, text=True, env=env).returncode


def edit(path, word):
    s = open(path, encoding="utf-8", newline="").read()
    n = int(re.search(word + r" edit (\d+)", s).group(1))
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(s.replace(f"{word} edit {n}", f"{word} edit {n + 1}"))
    return f"{word} edit {n + 1}", time.time()


def shown(word, before, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        if len(log(f"shown {word}")) > before:
            return True
        time.sleep(0.3)
    return False


def shot(name):
    time.sleep(2)
    if ours():
        tumr("screenshot", "--out", os.path.join(ROOT, "results", "phone", f"{name}.png"))


def live(title, path, word, keep=None):
    times, kept = [], True
    for _ in range(5):
        text, t0 = edit(path, word)
        t, ok = wait(has(text), 30)
        if ok:
            times.append(time.time() - t0)
        kept = kept and (keep is None or has(keep)(t))
        time.sleep(1)
    check(title, len(times) == 5 and kept, f"{len(times)} of 5, up to {max(times, default=0):.1f} s including one UI read" + (f"; state kept: {kept}" if keep else ""))


quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
servers = [
    subprocess.Popen(["node", os.path.join(REPO, "apps/desktop/ui/node_modules/vite/bin/vite.js"), WEB, "--host", "127.0.0.1", "--port", "5301", "--strictPort"], **quiet),
    subprocess.Popen([sys.executable, "-m", "http.server", "5302", "--bind", "127.0.0.1", "--directory", os.path.join(ROOT, "projects", "web-html")], **quiet),
    subprocess.Popen(["node", "node_modules/react-native/cli.js", "start", "--config", os.path.join(RN, "metro.config.js"), "--host", "127.0.0.1", "--port", "8081", "--no-interactive"],
                     cwd=os.path.join(REPO, "sample-app", "Maison-Vale-React_Native"), **quiet),
]
try:
    print("port links:", [adb("reverse", f"tcp:{p}", f"tcp:{p}") == 0 for p in PORTS])
    time.sleep(10)
    # Android's screen reading misses WebView content on this phone (TB-10), so the pages' own
    # log lines are the witness here, and a screenshot of Mate
    n = len(log("shown Vite"))
    tap(home(), "Open Vite page (web)")
    check("Vite project opens on the phone", shown("Vite", n))
    shot("web-vite")
    times = []
    for _ in range(5):
        n = len(log("shown Vite"))
        _, t0 = edit(os.path.join(WEB, "src", "main.ts"), "Vite")
        if shown("Vite", n):
            times.append(time.time() - t0)
        time.sleep(1)
    check("web: saved changes appear", len(times) == 5, f"{len(times)} of 5, up to {max(times, default=0):.1f} s")
    close()
    n = len(log("shown HTML"))
    tap(home(), "Open HTML page (web)")
    check("HTML folder opens on the phone", shown("HTML", n))
    close()
    set_mode("DEV")
    tap(home(), A)
    t, ok = wait(has("Count: 0"), 90)
    check("React Native project loads from the dev server", ok, "" if ok else str([k for k in t if k][:8]))
    if ok:
        for _ in range(2):
            tap(t, "Add one")
            time.sleep(0.6)
        live("React Native: Fast Refresh", os.path.join(RN, "Counter.js"), "Counter", keep="Count: 2")
    close()
finally:
    for p in PORTS:
        adb("reverse", "--remove", f"tcp:{p}")
    for s in servers:
        subprocess.run(["taskkill", "/PID", str(s.pid), "/T", "/F"], capture_output=True)
