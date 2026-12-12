"""POC-05: does Mate's memory keep growing when Flutter projects are opened and closed?

usage: python poc/android-app/scripts/poc05_memory.py <batches of 10> [FRESH|BOTH|PROCESS]
"""
import re, sys, time
from poc01 import tumr, home
import poc03
from poc03 import close, open_project, set_mode

PAIR = (("Open Alpha (dart)", "Alpha"), ("Open Beta (dart)", "Beta"))


def perf(label):
    time.sleep(6)
    p = tumr("app", "perf")
    n = {k: int(re.search(rf'"{k}": (\d+)', p).group(1)) // 1024 for k in ("pss_kb", "java_heap_kb", "native_heap_kb")}
    print(label, n, flush=True)


mode = sys.argv[2] if len(sys.argv) > 2 else "FRESH"
tumr("app", "restart", "com.tumr.mate.poc")
time.sleep(5)
set_mode(mode)
poc03.separate = mode == "PROCESS"
print("===", mode)
perf("start")
times, good = [], 0
for batch in range(1, int(sys.argv[1]) + 1):
    for _ in range(5):
        for label, name in PAIR:
            line, ms = open_project(label, name, word="drawn")
            good += bool(line)
            times.append(ms)
            close()
    perf(f"after {batch * 10} openings")
first, times = times[:2], sorted(times)
print(f"{good} of {len(times)} opened; first two {first} ms, median {times[len(times) // 2]} ms, worst {times[-1]} ms")
