"""Stage 6: questions the POCs left open. Emulator only.

usage: python poc/android-app/scripts/stage6.py [times] [web] [memory]
"""
import os, re, subprocess, sys, time
import poc03
from poc01 import ROOT, check, home, tap, tumr, wait
from poc03 import close, has, log, open_project, set_mode

poc03.separate = True
APP = "com.tumr.mate.poc"
CASES = (("React Native", "Open Counter (rn)", "A", "shown"), ("Expo", "Open Expo Notes (rn)", "EXPO", "shown"),
         ("Flutter", "Open Alpha (dart)", "Alpha", "shown"), ("Kotlin, not installed", "Open Kotlin app (apk)", "K", "shown"))


def adb(cmd):
    env = {**os.environ, "ANDROID_ADB_SERVER_PORT": "5137"}
    return subprocess.run([r"D:\UMR\android-sdk\platform-tools\adb.exe", "-s", "emulator-5554", "shell", cmd], capture_output=True, text=True, env=env).stdout


def num(line, name):
    return int(re.search(name + r"=(\d+)", line).group(1))


def newest(text, name):
    lines = [l for l in log(text) if re.search(name + r"=\d", l)]
    return max(lines, key=lambda l: num(l, name)) if lines else None


def times():
    """From the tap (measured in Mate) to the project drawn, and the part before its process ran our code."""
    for mode in ("PROCESS", "FRESH"):
        set_mode(mode)
        for title, label, name, word in CASES[: 4 if mode == "PROCESS" else 3]:
            total, start = [], []
            for _ in range(10):
                shown_name = "E" if name == "EXPO" else name
                before = num(newest(f"shown {shown_name}", " at") or " at=0", " at")
                tap(home(), label)
                end = time.time() + 40
                while time.time() < end:
                    s, o = newest(f"shown {shown_name}", " at"), newest(f"open {name}", " at")
                    if s and o and num(s, " at") > before:
                        total.append(num(s, " at") - num(o, " at"))
                        if "start=" in o:
                            start.append(num(o, "start") - num(o, " at"))
                        break
                    time.sleep(0.4)
                close()
            total.sort(), start.sort()
            m = lambda x: x[len(x) // 2] if x else None
            print(f"{mode:8} {title:22} {len(total)} of 10; tap to drawn: median {m(total)} ms, worst {total[-1] if total else None} ms; before our code runs: {m(start)} ms", flush=True)


def memory():
    """What a project's own process costs (PSS), while it is open."""
    set_mode("PROCESS")
    for title, label, name, word in CASES:
        tap(home(), label)
        wait(has("Close project"), 40)
        time.sleep(8)
        rows = {}
        for pid, proc in re.findall(r"(\d+)\s+(" + re.escape(APP) + r"\S*)", adb("ps -A -o PID,NAME")):
            m = re.search(r"TOTAL PSS:\s+(\d+)", adb(f"dumpsys meminfo {pid}"))
            rows[proc.replace(APP, "") or "Mate"] = int(m.group(1)) // 1024 if m else None
        print(f"{title:22} {rows} MB", flush=True)
        close()


def web():
    """Two processes with a WebView, and two projects with one address."""
    server = subprocess.Popen([sys.executable, "-m", "http.server", "5302", "--bind", "127.0.0.1", "--directory", os.path.join(ROOT, "projects", "web-html")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def visit(label):
        n = len(log("visited before"))
        tap(home(), label)
        end = time.time() + 25
        while time.time() < end and len(log("visited before")) <= n:
            time.sleep(0.4)
        lines = log("visited before")
        got = re.search(r"visited before: (\w+)", lines[-1]).group(1) if len(lines) > n else "did not open"
        if got != "did not open":
            close()
        else:
            time.sleep(2)
        return got

    try:
        html, twin = "Open HTML page (web)", "Open HTML twin (web)"
        tumr("app", "clear", APP) if "clear" in sys.argv else None
        set_mode("SWAP")
        print("in Mate's process:     first", visit(html), "| same address, other project:", visit(twin), flush=True)
        set_mode("BOTH")
        print("own process, shared data folder, after Mate used a WebView:", visit(html), flush=True)
        for l in [l for l in log("more than one process") if l][-1:]:
            print("   ", l[:260])
        tumr("app", "restart", APP)
        time.sleep(5)
        set_mode("SWAP")
        print("in Mate again:", visit(html))
        set_mode("PROCESS")
        print("own process, own data:  first", visit(html), "| other project:", visit(twin), "| first again:", visit(html), flush=True)
    finally:
        server.terminate()


for step in [globals()[n] for n in sys.argv[1:] if n != "clear"] or (times, web, memory):
    step()
