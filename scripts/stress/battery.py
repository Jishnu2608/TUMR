"""OPT-144: what does a build cost on battery, for each way to slow it down?

  python scripts/stress/battery.py <ninja.exe> <C++ build folder> [--rounds 2] [--seconds 100] [--dry]

Waits until the charger is out. Then, per way: C++ code is built again and again for about
`--seconds`, and the battery's own meter is read every second. Prints seconds and energy (mWh) per
build, with and without what the PC takes anyway. Ends when the charger is back or under 25 %.

Ways: all        normal, all processors
      quarter    a quarter of the processors stays free (as while somebody uses the PC)
      half       half of them stays free
      low        all processors, lower priority
      eco        all processors, Windows' energy-saving mode for the compilers (EcoQoS)
--dry: also with the charger in; energy is not measured then.
"""
import argparse
import ctypes
import os
import subprocess
import sys
import threading
import time
from ctypes import wintypes

sys.stdout.reconfigure(encoding="utf8", line_buffering=True)
K = ctypes.WinDLL("kernel32", use_last_error=True)
K.GetCurrentProcess.restype = K.OpenProcess.restype = K.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
K.SetProcessAffinityMask.argtypes = [wintypes.HANDLE, ctypes.c_size_t]
K.SetProcessInformation.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
K.CloseHandle.argtypes = [wintypes.HANDLE]
CORES = os.cpu_count() or 4
WAYS = ("all", "quarter", "half", "low", "eco")


class Power(ctypes.Structure):
    _fields_ = [("line", ctypes.c_byte), ("flag", ctypes.c_byte), ("percent", ctypes.c_ubyte), ("saver", ctypes.c_byte), ("left", wintypes.DWORD), ("full", wintypes.DWORD)]


def power() -> Power:
    p = Power()
    K.GetSystemPowerStatus(ctypes.byref(p))
    return p


class Meter:
    """The battery's discharge in mW, about once a second."""

    ASK = "while($true){$b=Get-CimInstance -Namespace root/wmi -ClassName BatteryStatus | Select-Object -First 1; \"$($b.DischargeRate) $($b.RemainingCapacity)\"; Start-Sleep -Milliseconds 900}"

    def __init__(self):
        self.rows: list[tuple[float, float, float]] = []
        self.p = subprocess.Popen(["powershell", "-NoProfile", "-Command", self.ASK], stdout=subprocess.PIPE, text=True)
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.p.stdout:
            v = line.split()
            if len(v) == 2:
                self.rows.append((time.time(), float(v[0]), float(v[1])))

    def watts(self, a: float, b: float) -> float:
        v = [w for t, w, _ in self.rows if a <= t <= b]
        return sum(v) / len(v) / 1000 if v else 0.0


class Entry(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD), ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD), ("parent", wintypes.DWORD), ("base", wintypes.LONG), ("flags", wintypes.DWORD), ("exe", ctypes.c_char * 260)]


def eco(on: list[bool]):
    """Children do not take this mode over, so every new compiler gets it."""
    state = (wintypes.ULONG * 3)(1, 1, 1)  # version, mask and state: execution speed
    done = set()
    while on[0]:
        snap = K.CreateToolhelp32Snapshot(2, 0)
        e = Entry(size=ctypes.sizeof(Entry))
        more = K.Process32First(snap, ctypes.byref(e))
        while more:
            if e.exe.lower().startswith(b"clang") and e.pid not in done:
                done.add(e.pid)
                h = K.OpenProcess(0x0200, False, e.pid)
                if h:
                    K.SetProcessInformation(h, 4, ctypes.byref(state), ctypes.sizeof(state))
                    K.CloseHandle(h)
            more = K.Process32Next(snap, ctypes.byref(e))
        K.CloseHandle(snap)
        time.sleep(0.1)


def build(ninja: str, folder: str, way: str):
    subprocess.run([ninja, "-C", folder, "clean"], stdout=subprocess.DEVNULL, check=True)
    free = {"quarter": max(1, CORES // 4), "half": CORES // 2}.get(way, 0)
    flags = subprocess.BELOW_NORMAL_PRIORITY_CLASS if way == "low" else 0
    # a child takes the processors of its parent over
    K.SetProcessAffinityMask(K.GetCurrentProcess(), (1 << (CORES - free)) - 1)
    on = [way == "eco"]
    if on[0]:
        threading.Thread(target=eco, args=(on,), daemon=True).start()
    begun = time.time()
    try:
        subprocess.run([ninja, "-C", folder], stdout=subprocess.DEVNULL, creationflags=flags, check=True, timeout=600)
    finally:
        on[0] = False
        K.SetProcessAffinityMask(K.GetCurrentProcess(), (1 << CORES) - 1)
    return begun, time.time()


def stop(dry: bool) -> bool:
    p = power()
    return not dry and (p.line != 0 or p.percent < 25)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("ninja")
    p.add_argument("folder")
    p.add_argument("--rounds", type=int, default=2)
    p.add_argument("--seconds", type=int, default=100)
    p.add_argument("--ways", default=",".join(WAYS))
    p.add_argument("--dry", action="store_true")
    a = p.parse_args()
    # no sleep and no dark screen meanwhile: both would change what the battery gives
    K.SetThreadExecutionState(ctypes.c_uint(0x80000003))
    if not a.dry and power().line != 0:
        print("Pull the charger out now; the test begins by itself.")
        while power().line != 0:
            time.sleep(1)
    print(f"battery {power().percent} %, energy saver {'on' if power().saver == 1 else 'off'}")
    m = Meter()
    try:
        time.sleep(5 if a.dry else 20)  # the meter follows slowly
        b = time.time()
        time.sleep(5 if a.dry else 45)
        rest = m.watts(b, time.time())
        print(f"at rest {rest:.1f} W")
        got: dict[str, list[tuple[float, float]]] = {}
        ways = a.ways.split(",")
        plan = [way for n in range(a.rounds) for way in (ways if n % 2 == 0 else ways[::-1])]
        for way in plan:
            first = begun = time.time()
            builds, busy = 0, 0.0
            while builds == 0 or begun - first < a.seconds:
                if stop(a.dry):
                    break
                s, begun = build(a.ninja, a.folder, way)
                builds, busy = builds + 1, busy + begun - s
            if stop(a.dry):
                print("the charger is back, or little is left: the test ends, this round does not count")
                break
            w = m.watts(first + (0 if a.dry else 8), begun)
            got.setdefault(way, []).append((busy / builds, w))
            print(f"[{time.strftime('%H:%M:%S')}] {way:8} {builds} builds, {busy / builds:.1f} s each, {w:.1f} W, battery {power().percent} %")
        print("way         s per build   W     mWh per build   of it for the build")
        for way, v in got.items():
            s, w = (sum(x[i] for x in v) / len(v) for i in (0, 1))
            print(f"{way:10} {s:10.1f} {w:7.1f} {s * w / 3.6:12.0f} {s * max(0, w - rest) / 3.6:18.0f}")
    finally:
        m.p.kill()


main()
