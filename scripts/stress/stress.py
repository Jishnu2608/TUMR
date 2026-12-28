"""OPT-146: how much of the PC do TUMR and its tools take, and how does the PC feel meanwhile?

  python scripts/stress/stress.py <test> [--times 5] [--out folder] [--tumr path\\to\\tumr.exe]
      [--check] [--against folder] [--pc 4:8] [--user]

Tests: core   the core alone: rest, 2,000 commands, rest
       day    emulator start, a minute of rest, a Kotlin run, 30 quick saves, other projects, stop
       build  a complete build of TUMR Mate (Expo, C++) beside the emulator
       flutter a complete build of the Flutter project given with --flutter, beside the emulator
       idle   what is left of the build tools 1, 5 and 11 minutes after a build

--check    ends red when a limit of OPT-146 does not hold: once before every release, all tests
--against  an earlier --out folder: red when a step takes over 20 % longer than there
--pc       a smaller PC: 4 processors for everything, TUMR believes in 4 processors and 8 GB
--user     TUMR believes that somebody is at the keyboard

Uses the installed TUMR and folders it trusts already. Changes sample files only for the saves and puts
them back. Deletes build output (build, .cxx) of the projects it builds, never emulators or their
states. Ends with `tumr stop` when less than 2 GB of memory are free.
"""
import argparse
import glob
import json
import os
import shutil
import statistics as st
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.stdout.reconfigure(encoding="utf8", line_buffering=True)
HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SAMPLES = ROOT / "sample-app"
MATE = ROOT / "apps/tumr-mate"
KOTLIN = SAMPLES / "Halden-Kotlin/app/src/main/kotlin/com/tumr/samples/halden/WorldTime.kt"
LOW = 2048  # MB free: the emergency stop
JAVA = ("gradle", "kotlin", "gclient", "gworker")
TOOLS = (*JAVA, "core", "emulator", "dart", "node", "adb", "window", "native", "cli")


def probe(file: str):
    """A small piece of work every 50 ms, as a window does it: how late is it done?"""
    with open(file, "w", buffering=1) as f:
        while True:
            b = time.perf_counter()
            time.sleep(0.02)
            x = 0
            for i in range(60000):
                x += i
            f.write(f"{time.time():.3f} {(time.perf_counter() - b) * 1000:.1f}\n")
            time.sleep(0.03)


class Run:
    def __init__(self, tumr: str, out: Path, name: str):
        self.tumr, self.file, self.marks, self.feel = tumr, out / f"{name}.jsonl", [], []
        for f in (self.file, Path(f"{self.file}.stop")):
            f.unlink(missing_ok=True)
        self.rec = subprocess.Popen(
            ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(HERE / "record.ps1"), "-Out", str(self.file), "-Max", "3600"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.on = True
        threading.Thread(target=self.guard, daemon=True).start()
        # a process of its own, so that this script's work does not disturb it
        self.feels = Path(f"{self.file}.feel")
        self.feels.unlink(missing_ok=True)
        self.probe = subprocess.Popen([sys.executable, __file__, "--probe", str(self.feels)])
        time.sleep(4)

    def lines(self) -> list[dict]:
        out = []
        for line in self.file.read_text("ascii", "ignore").splitlines() if self.file.exists() else []:
            try:
                out.append(json.loads(line))
            except ValueError:
                pass  # half written
        return out

    def guard(self):
        while self.on:
            time.sleep(3)
            last = self.lines()[-1:]
            if last and last[0]["free"] < LOW:
                print("!! little memory: stopping TUMR")
                self.cli("stop", limit=90)
                return

    def cli(self, *args: str, limit: int = 1500) -> tuple[int | str, float, str]:
        b = time.time()
        try:
            r = subprocess.run([self.tumr, *args], capture_output=True, text=True, encoding="utf8", errors="replace", stdin=subprocess.DEVNULL, timeout=limit)
            return r.returncode, time.time() - b, r.stdout + r.stderr
        except subprocess.TimeoutExpired:
            return "timeout", limit, ""

    def mark(self, name: str):
        self.marks.append((time.time(), name))

    def do(self, name: str, *args: str) -> float:
        self.mark(name)
        code, took, text = self.cli(*args)
        if code != 0:
            print(f"   {name}: ended with {code}: {text.strip()[-300:]}")
            self.failed = True
        return took

    failed = False

    def end(self) -> dict:
        self.mark("end")
        time.sleep(2)
        self.on = False
        self.probe.kill()
        self.feel = [tuple(map(float, x.split())) for x in self.feels.read_text().splitlines() if x.count(" ") == 1]
        Path(f"{self.file}.stop").write_text("")
        self.rec.wait(20)
        rows, out = self.lines(), {}
        for (a, name), (b, _) in zip(self.marks, self.marks[1:]):
            r = [x for x in rows if a <= x["t"] < b]
            f = sorted(v for t, v in self.feel if a <= t < b)
            if not r:
                continue
            g = lambda x, kinds, i: sum(x["g"].get(k, [0, 0, 0, 0])[i] for k in kinds)
            out[name] = {
                "seconds": round(b - a, 1),
                "pc": round(st.mean(x["cpu"] for x in r), 1),
                "pc_over_90": round(100 * sum(x["cpu"] > 90 for x in r) / len(r)),
                "tools_cpu": round(st.mean(g(x, TOOLS, 0) for x in r), 1),
                "tools_mb": max(g(x, TOOLS, 1) for x in r),
                "java_mb": max(g(x, JAVA, 1) for x in r),
                "java_mb_last": g(r[-1], JAVA, 1),
                "core_mb": max(g(x, ("core",), 1) for x in r),
                "free_mb": min(x["free"] for x in r),
                "feel_50": round(f[len(f) // 2], 1) if f else None,
                "feel_95": round(f[int(len(f) * 0.95)], 1) if f else None,
            }
        out["failed"] = self.failed
        return out


def put(path: Path, data: bytes):
    """The compiler may hold the file for a moment."""
    for _ in range(100):
        try:
            path.write_bytes(data)
            return
        except OSError:
            time.sleep(0.15)
    raise OSError(path)


def running(r: Run, limit: int = 180):
    b = time.time()
    while time.time() - b < limit:
        if '"running"' in r.cli("session", "status", "--json", limit=20)[2]:
            return
        time.sleep(1)


def core(r: Run, _):
    from concurrent.futures import ThreadPoolExecutor

    r.cli("stop")
    r.cli("start")
    r.mark("rest")
    time.sleep(15)
    r.mark("2000 commands")
    asks = [("status",), ("session", "status", "--json"), ("problems",), ("device", "list")]
    with ThreadPoolExecutor(8) as x:
        bad = sum(a[0] != 0 for a in x.map(lambda i: r.cli(*asks[i % 4], limit=40), range(2000)))
    r.failed = r.failed or bad > 0
    r.mark("rest after")
    time.sleep(12)


def day(r: Run, _):
    r.cli("stop")
    r.cli("start")
    r.do("emulator start", "device", "use", "standard")
    r.mark("60 s after it")
    time.sleep(60)
    old = KOTLIN.read_bytes()
    try:
        put(KOTLIN, old + b"\n// stress\n")
        r.do("kotlin run", "run", str(SAMPLES / "Halden-Kotlin"), "--no-preview")
        r.mark("30 saves")
        for i in range(30):
            put(KOTLIN, old + b"\n// stress %d\n" % i)
            time.sleep(1.5)
        running(r)
        # one save alone: until the app runs with it
        time.sleep(4)
        r.mark("one save")
        put(KOTLIN, old + b"\n// stress last\n")
        time.sleep(1.5)
        running(r)
    finally:
        put(KOTLIN, old)
    time.sleep(3)
    running(r)
    r.mark("app open, nobody works")
    time.sleep(30)
    for p in ("java", "dart", "react-native", "expo"):
        r.do(f"change to {p}", "run", str(SAMPLES / {"java": "Alba-Java", "dart": "Orrin-Flutter", "react-native": "Maison-Vale-React_Native", "expo": "Tern-Expo"}[p]), "--no-preview")
    r.mark("rest after")
    time.sleep(20)
    r.do("tumr stop", "stop")
    r.mark("after tumr stop")
    time.sleep(8)


def clean(*patterns: str):
    for p in patterns:
        for f in glob.glob(p, recursive=False):
            if Path(f).name not in ("build", ".cxx"):
                raise SystemExit(f"not build output: {f}")
            shutil.rmtree(f, ignore_errors=True)


def with_app(r: Run):
    """The emulator with an open app, calm."""
    r.cli("start")
    r.cli("run", str(SAMPLES / "Alba-Java"), "--no-preview")
    time.sleep(60)


def build(r: Run, _):
    m = str(MATE).replace("\\", "/")
    with_app(r)
    clean(f"{m}/android/app/build", f"{m}/android/app/.cxx", f"{m}/node_modules/*/android/build", f"{m}/node_modules/*/android/.cxx", f"{m}/node_modules/@*/*/android/build", f"{m}/node_modules/@*/*/android/.cxx")
    r.mark("before")
    time.sleep(10)
    r.do("complete build", "build", str(MATE / "android"))
    r.mark("after the build")
    time.sleep(15)


def flutter(r: Run, a):
    f = str(Path(a.flutter)).replace("\\", "/")
    with_app(r)
    clean(f"{f}/build")
    r.mark("before")
    time.sleep(10)
    r.do("complete build", "build", str(Path(a.flutter)), "--release", "--debug-key")
    r.mark("after the build")
    time.sleep(15)


def idle(r: Run, _):
    r.cli("stop")
    r.cli("start")
    old = KOTLIN.read_bytes()
    try:
        put(KOTLIN, old + b"\n// stress\n")
        r.do("kotlin run", "run", str(SAMPLES / "Halden-Kotlin"), "--no-preview")
        put(KOTLIN, old + b"\n// stress 2\n")
        time.sleep(3)
        running(r)
    finally:
        put(KOTLIN, old)
    time.sleep(3)
    running(r)
    r.mark("minute 1")
    time.sleep(60)
    r.mark("minutes 2 to 5")
    time.sleep(240)
    r.mark("minutes 6 to 11")
    time.sleep(375)
    r.mark("minute 12")
    time.sleep(20)
    # a save after the long break has to work, whatever ended meanwhile
    r.mark("save after the break")
    try:
        put(KOTLIN, old + b"\n// stress 3\n")
        time.sleep(3)
        running(r)
    finally:
        put(KOTLIN, old)
    running(r)


def limits(test: str, got: list[dict], cores: int) -> list[str]:
    """What must hold (OPT-146, "Limits that must hold"); the middle of all runs counts."""
    mid = lambda step, key: st.median(g[step][key] for g in got if step in g)
    steps = [k for k in got[0] if k != "failed"]
    bad = ["a step failed"] if any(g["failed"] for g in got) else []

    def under(step: str, key: str, most: float, what: str):
        if step in steps and mid(step, key) > most:
            bad.append(f"{step}: {what} {mid(step, key):g}, at most {most:g}")

    for s in steps:
        under(s, "core_mb", 60, "MB of TUMR itself")
        if mid(s, "free_mb") < 2048:
            bad.append(f"{s}: {mid(s, 'free_mb'):g} MB free, at least 2048")
    under("rest", "core_mb", 30, "MB of TUMR itself")
    # 31 ms: what a build with a quarter of the processors free measured, and a little room
    under("complete build", "feel_95", 33 if cores >= 8 else 80, "ms until the PC answers")
    under("minute 12", "java_mb_last", 0, "MB of idle Java")
    under("after tumr stop", "java_mb_last", 0, "MB of Java")
    return bad


def slower(folder: Path, test: str, got: list[dict]) -> list[str]:
    old = json.loads((folder / f"{test}.json").read_text("utf8"))
    bad = []
    for s in (k for k in got[0] if k != "failed" and k in old[0]):
        a, b = (st.median(g[s]["seconds"] for g in x if s in g) for x in (old, got))
        if b > a * 1.2 and b - a > 2:
            bad.append(f"{s}: {b:g} s, before {a:g} s")
    return bad


def main():
    p = argparse.ArgumentParser()
    p.add_argument("test", choices=["core", "day", "build", "flutter", "idle"])
    p.add_argument("--times", type=int, default=1)
    p.add_argument("--out", default="stress-out")
    p.add_argument("--flutter")
    p.add_argument("--tumr", default=os.path.join(os.environ["LOCALAPPDATA"], "Toolchain Universal Mobile Runtime", "tumr.exe"))
    p.add_argument("--check", action="store_true")
    p.add_argument("--against")
    p.add_argument("--pc")
    p.add_argument("--user", action="store_true")
    a = p.parse_args()
    cores = os.cpu_count() or 4
    if a.pc:
        import ctypes

        cores = min(cores, int(a.pc.split(":")[0]))
        os.environ["TUMR_PRETEND_PC"] = a.pc
        k = ctypes.WinDLL("kernel32")
        k.GetCurrentProcess.restype = ctypes.c_void_p
        # everything started from here has these processors only
        k.SetProcessAffinityMask(ctypes.c_void_p(k.GetCurrentProcess()), ctypes.c_size_t((1 << cores) - 1))
    if a.user:
        os.environ["TUMR_PRETEND_USER"] = "1"
    if a.pc or a.user:
        subprocess.run([a.tumr, "stop"], stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    got = []
    for n in range(1, a.times + 1):
        r = Run(a.tumr, out, f"{a.test}-{n}")
        try:
            globals()[a.test](r, a)
        finally:
            got.append(r.end())
        (out / f"{a.test}.json").write_text(json.dumps(got, indent=1), "utf8")
        print(f"[{time.strftime('%H:%M:%S')}] {a.test} {n} of {a.times}", "FAILED" if got[-1]["failed"] else "ok")
    for name in [k for k in got[0] if k != "failed"]:
        v = [g[name] for g in got if name in g]
        m = lambda k: "/".join(f"{x:g}" for x in sorted(q[k] for q in v if q[k] is not None)[:: max(1, (len(v) - 1) // 2)][:3])
        print(f"{name:24} {m('seconds'):>18} s | PC {m('pc'):>15} % | >90 % {m('pc_over_90'):>9} | tools {m('tools_mb'):>17} MB | java last {m('java_mb_last'):>15} | feel 95 % {m('feel_95'):>16} ms")
    print("three values: lowest / middle / highest")
    if a.pc or a.user:
        # the next Core sees the real PC again
        subprocess.run([a.tumr, "stop"], stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
    red = (limits(a.test, got, cores) if a.check else []) + (slower(Path(a.against), a.test, got) if a.against else [])
    for line in red:
        print("RED ", line)
    if a.check or a.against:
        print("red" if red else "all limits hold")
    sys.exit(1 if red else 0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--probe"]:
        probe(sys.argv[2])
    main()
