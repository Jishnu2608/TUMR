"""POC-19 / MATE-057: one long session on the owner's phone.

usage: MATE_SERIAL=<phone> python poc/android-app/scripts/poc19_long.py [changes] [seconds between]
The React Native sample stays open in Mate; every interval the script saves a change to App.tsx
(one log line with a number) and waits for that number in the phone's log, only that line. The
owner meanwhile locks the phone and uses other apps. App.tsx is restored at the end.
Reads no screen: only Mate's own log line and the memory of Mate's processes.
"""
import re, sys, threading
from mate_start import *
from poc01 import check
from poc19 import at, mate_pid, project_pids, pss

N = int(sys.argv[1]) if len(sys.argv) > 1 else 100
GAP = float(sys.argv[2]) if len(sys.argv) > 2 else 72
APP = os.path.join(at("Maison-Vale-React_Native"), "App.tsx")
ORIGINAL = open(APP, encoding="utf-8").read()
seen = {}


def watch():
    adb("logcat", "-c")
    p = subprocess.Popen([ADB, "-s", SERIAL, "logcat", "-v", "brief", "-s", "ReactNativeJS:*"], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8", errors="replace")
    for line in p.stdout:
        m = re.search(r"mate-long (\d+)", line)
        if m:
            seen.setdefault(int(m.group(1)), time.time())


def save(n):
    open(APP, "w", encoding="utf-8", newline="\n").write(f'console.log("mate-long {n}");\n' + ORIGINAL)


def main():
    run = Run(at("Maison-Vale-React_Native"), say=lambda s: print(s, flush=True))
    times, late, lost, restarts = [], [], [], 0
    try:
        run.open()
        threading.Thread(target=watch, daemon=True).start()
        mate, procs = mate_pid(), project_pids()
        print(f"open; Mate {pss(PKG)} MB, project {[pss(n) for n in procs]} MB", flush=True)
        start = time.time()
        for n in range(1, N + 1):
            t0 = time.time()
            save(n)
            while n not in seen and time.time() - t0 < 30:
                time.sleep(0.2)
            if n in seen:
                times.append(round(seen[n] - t0, 1))
            else:
                late.append(n)
            if mate_pid() != mate or project_pids() != procs:
                restarts += 1
                print(f"  {n}: a process changed (Mate {'up' if mate_pid() else 'gone'}, project {sorted(project_pids()) or 'gone'})", flush=True)
                mate, procs = mate_pid(), project_pids()
            if n % 10 == 0:
                arrived_late = [k for k in late if k in seen]
                print(f"  {n:3d} changes, {round((time.time() - start) / 60)} min: on screen in {sorted(times)[len(times) // 2] if times else '-'} s (median), "
                      f"{len(late) - len(arrived_late)} still missing, {len(arrived_late)} arrived later; Mate {pss(PKG)} MB, project {[pss(p) for p in project_pids()]} MB", flush=True)
            time.sleep(max(0, GAP - (time.time() - t0)))
        time.sleep(30)
        lost = [k for k in late if k not in seen]
        check(f"{N} changes: every one reached the phone", not lost, f"median {sorted(times)[len(times) // 2]} s, worst {max(times)} s within 30 s; "
              f"{len(late) - len(lost)} later (phone locked or app in the back), missing {lost}")
        check("Mate stayed up the whole session", bool(mate_pid()), f"process changes: {restarts}")
    finally:
        open(APP, "w", encoding="utf-8", newline="\n").write(ORIGINAL)
        run.stop()


if __name__ == "__main__":
    main()
