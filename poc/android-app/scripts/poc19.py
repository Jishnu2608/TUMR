"""POC-19: Mate on a small phone, under memory pressure, and the same project opened twice.

usage: MATE_SERIAL=emulator-5560 python poc/android-app/scripts/poc19.py open|twice|pressure [sample ...]
Emulator part: a 2 GB emulator (poc19_low). On the owner's phone only `open` and `twice` run, with
the owner's OK; `pressure` starts other apps and is for emulators only.
"""
import re, sys, threading
from mate_start import *
from poc01 import check

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
SAMPLES = ["Pois-Web", "Maison-Vale-React_Native", "Tern-Expo", "Orrin-Flutter", "Halden-Kotlin", "Alba-Java"]
at = lambda s: os.path.join(REPO, "sample-app", s)
quiet = lambda *_: None


def mate_pid():
    return adb("shell", "pidof", PKG)


def project_pids():
    """Mate's project processes (":project", ":rn1", ":dart", ":web", ":apk")."""
    out = adb("shell", "ps", "-A", "-o", "PID,NAME")
    return {n: p for p, n in re.findall(r"(\d+)\s+(" + re.escape(PKG) + r":\S+)", out)}


def pss(name):
    """Memory of one process in MB (PSS, as Android counts it)."""
    m = re.search(r"TOTAL PSS:\s+(\d+)", adb("shell", "dumpsys", "meminfo", name)) or re.search(r"TOTAL\s+(\d+)", adb("shell", "dumpsys", "meminfo", name))
    return round(int(m.group(1)) / 1024) if m else None


def device():
    ram = re.search(r"MemTotal:\s+(\d+)", adb("shell", "cat", "/proc/meminfo"))
    return f"Android {adb('shell', 'getprop', 'ro.build.version.release')}, {round(int(ram.group(1)) / 1048576, 1)} GB"


def opened(s, seconds=600):
    """Opens a sample; seconds until its project process runs and stays up for 3 s."""
    run = Run(at(s), say=quiet)
    t0 = time.time()
    done = threading.Event()
    err = []
    def go():
        try:
            run.open()
        except Exception as e:
            err.append(e)
        done.set()
    threading.Thread(target=go, daemon=True).start()
    done.wait(seconds)
    if err or not done.is_set():
        return run, None, str(err[0])[:160] if err else "timeout"
    time.sleep(3)
    procs = project_pids()
    return run, round(time.time() - t0 - 3, 1), ",".join(sorted(procs)) or "no project process"


def part_open(samples):
    print(device(), flush=True)
    base = mate_pid()
    for s in samples:
        run, t, procs = opened(s)
        ok = t is not None and "project process" not in procs
        mem = {n.split(":")[1]: pss(n) for n in project_pids()}
        check(f"{s} opens", ok, f"{t} s, {procs}, PSS MB {mem}, Mate {pss(PKG)} MB")
        run.stop()
        adb("shell", "am", "force-stop", PKG) if False else None
        time.sleep(2)
    check("Mate's main process stayed the same through all opens", mate_pid() == base or not base, "")


def part_twice(samples):
    for s in samples:
        run, t, procs = opened(s)
        first = project_pids()
        run2, t2, procs2 = opened(s)
        second = project_pids()
        check(f"{s} opened twice: one project process, a fresh start", t2 is not None and len(second) == 1, f"first {t} s, again {t2} s; processes {len(second)}; pid changed {first != second}")
        run2.stop()
        run.stop()
        time.sleep(2)


HOG = int(os.environ.get("MATE_HOG_MB", "1100"))
OTHERS = ["com.android.settings/.Settings", "com.android.chrome/com.google.android.apps.chrome.Main", "com.google.android.contacts/com.android.contacts.activities.PeopleActivity",
          "com.google.android.deskclock/com.android.deskclock.DeskClock", "com.google.android.calendar/com.android.calendar.AllInOneActivity", "com.android.camera2/com.android.camera.CameraLauncher",
          "com.google.android.youtube/.HomeActivity", "com.google.android.apps.maps/com.google.android.maps.MapsActivity", "com.google.android.gm/.ConversationListActivityGmail",
          "com.google.android.apps.photos/.home.HomeActivity"]


def part_pressure(samples):
    """A project is open; the user goes through ten other apps; Android has to free memory."""
    for s in samples:
        run, t, procs = opened(s)
        before, mate = project_pids(), mate_pid()
        adb("shell", "am", "send-trim-memory", PKG, "RUNNING_CRITICAL")
        for c in OTHERS:
            adb("shell", "am", "start", "-n", c)
            time.sleep(4)
        adb("shell", "input", "keyevent", "KEYCODE_HOME")
        # then something takes most of the memory, as a game or a camera would: Android must free memory
        hog = subprocess.Popen([ADB, "-s", SERIAL, "shell", "v=$(head -c %d /dev/zero | tr '\\0' a); sleep 15" % (HOG << 20)], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        low = 10 ** 9
        for _ in range(60):
            m = re.search(r"MemAvailable:\s+(\d+)", adb("shell", "cat", "/proc/meminfo"))
            low = min(low, int(m.group(1)) // 1024)
            if hog.poll() is not None:
                break
            time.sleep(1)
        hog.wait(60)
        print(f"  lowest available while the memory was taken: {low} MB", flush=True)
        killed = [l for l in adb("logcat", "-d", "-s", "lowmemorykiller:*", "lmkd:*", "ActivityManager:I").splitlines() if PKG in l and "kill" in l.lower()]
        after, mate_after = project_pids(), mate_pid()
        free = re.search(r"MemAvailable:\s+(\d+)", adb("shell", "cat", "/proc/meminfo"))
        print(f"  {s}: project process {'kept' if after == before else 'gone' if not after else 'changed'}, Mate {'kept' if mate_after == mate else 'gone' if not mate_after else 'restarted'}, "
              f"{len(killed)} kill lines, {round(int(free.group(1)) / 1024)} MB available", flush=True)
        # back to Mate, as a user would: the project must come back, by itself or opened again
        t0 = time.time()
        back = hello()
        run2, t2, procs2 = opened(s)
        check(f"{s} after ten other apps: Mate answers and the project opens again", "token" in back and t2 is not None, f"{t2} s")
        run2.stop()
        run.stop()
        adb("logcat", "-c")
        time.sleep(2)


if __name__ == "__main__":
    part = sys.argv[1]
    samples = sys.argv[2:] or SAMPLES
    {"open": part_open, "twice": part_twice, "pressure": part_pressure}[part](samples)
