"""TB-151: does every emulator size start and work, again and again, also beside heavy work?

  python scripts/stress/emulator.py --home D:\\bench [--times 20] [--busy 0 6] [--sizes standard fold flip tablet]
      [--tumr path\\to\\tumr.exe] [--sdk D:\\TUMR\\android-sdk] [--apk app.apk --activity com.x/.Main] [--quick]

Works with emulators of its own in --home (about 6 GB for each size), never with yours; the Android
tools are only linked there. First every size in turn (`--busy`: beside so many busy processors), then
the sizes that share an emulator, the hinge, a dialog of Android's own that is provoked on purpose,
and the end of TUMR in the middle of a start.

Red when: a start fails, the screen is black, an app does not open, a dialog stays longer than the limit,
the screen is turned off and on, software graphics are chosen, or an emulator is left behind.
"""
import argparse
import glob
import hashlib
import json
import os
import re
import statistics as st
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path

sys.stdout.reconfigure(encoding="utf8", line_buffering=True)
ROOT = Path(__file__).resolve().parent.parent.parent
HALDEN = ROOT / "sample-app/Halden-Kotlin/app/build/outputs/apk/debug/app-debug.apk"
PORT = 5141  # an adb server of its own, never 5037
# seconds: quiet PC, beside heavy work
APP_OPENS, DIALOG_STAYS = (10, 30), 45


def burn(seconds: float):
    """One busy processor, like a compiler."""
    data, end = b"x" * 65536, time.time() + seconds
    while time.time() < end:
        for _ in range(200):
            hashlib.sha256(data).digest()


def lit(png: bytes) -> int:
    """The share of a PNG's pixels that are not black, in percent; -1: no picture."""
    if png[:8] != b"\x89PNG\r\n\x1a\n":
        return -1
    at, data, head = 8, b"", None
    while at < len(png):
        size, kind = struct.unpack(">I4s", png[at : at + 8])
        part = png[at + 8 : at + 8 + size]
        head = part if kind == b"IHDR" else head
        data += part if kind == b"IDAT" else b""
        at += 12 + size
    width, height, _, colour = struct.unpack(">IIBB", head[:10])
    step = {2: 3, 6: 4}.get(colour)
    if not step:
        return -1
    raw, line = zlib.decompress(data), width * step
    last, seen, bright = bytearray(line), 0, 0
    for y in range(height):
        row = y * (line + 1)
        how, now = raw[row], bytearray(raw[row + 1 : row + 1 + line])
        for i in range(line):
            a = now[i - step] if i >= step else 0
            b = last[i]
            if how == 1:
                now[i] = (now[i] + a) & 255
            elif how == 2:
                now[i] = (now[i] + b) & 255
            elif how == 3:
                now[i] = (now[i] + (a + b) // 2) & 255
            elif how == 4:
                c = last[i - step] if i >= step else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                now[i] = (now[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        if height * 0.06 < y < height * 0.88:
            picked = now[0 : line : step * 8]
            seen += len(picked)
            bright += sum(v > 24 for v in picked)
        last = now
    return round(100 * bright / max(seen, 1))


class Bench:
    def __init__(self, a):
        self.a, self.red = a, []
        self.home, self.tools = Path(a.home) / "home", Path(a.home) / "tools"
        self.adb = str(Path(a.sdk) / "platform-tools/adb.exe")
        self.env = {**os.environ, "TUMR_HOME": str(self.home)}
        self.home.mkdir(parents=True, exist_ok=True)
        self.tools.mkdir(parents=True, exist_ok=True)
        link = self.tools / "android-sdk"
        if not link.exists():
            subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(Path(a.sdk))], check=True, capture_output=True)
        (self.home / "config.toml").write_text(f"[storage]\ntoolchains_dir = '{self.tools}'\n[device]\nadb_port = {PORT}\nsleep_minutes = 0\n[update]\nmanifest_url = \"off\"\n")

    def cli(self, *args: str, limit: int = 900) -> tuple[int, str]:
        r = subprocess.run([self.a.tumr, *args], env=self.env, capture_output=True, text=True, encoding="utf8", errors="replace", stdin=subprocess.DEVNULL, timeout=limit)
        return r.returncode, r.stdout + r.stderr

    def sh(self, serial: str, command: str, limit: int = 60) -> str:
        try:
            r = subprocess.run([self.adb, "-P", str(PORT), "-s", serial, "shell", command], capture_output=True, timeout=limit)
            return r.stdout.decode("utf8", "replace")
        except subprocess.TimeoutExpired:
            return ""

    def log(self, since: float) -> list[str]:
        start = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(since))
        lines = []
        for f in glob.glob(str(self.home / "logs/core.*.log")):
            for line in open(f, encoding="utf8", errors="replace"):
                line = re.sub(r"\x1b\[[0-9;]*m", "", line)
                if line[:19] >= start:
                    lines.append(line)
        return lines

    def fail(self, what: str):
        self.red.append(what)
        print(f"   RED: {what}")

    def boot(self, size: str, *more: str) -> tuple[str | None, float, dict]:
        begun = time.time()
        code, text = self.cli("device", "boot", size, "--json", *more)
        took = time.time() - begun
        try:
            v = json.loads(text[text.index("{") :])
        except ValueError:
            v = {}
        if code or "serial" not in v:
            self.fail(f"{size}: did not start after {took:.0f} s: {text.strip()[-200:]}")
            return None, took, v
        return v["serial"], took, v

    def stop(self, size: str) -> float:
        begun = time.time()
        code, text = self.cli("device", "stop", size)
        if code or "stopped" not in text:
            self.fail(f"{size}: did not stop: {text.strip()[-200:]}")
        # TB-160: the answer comes at once; the state is saved and tried out after it
        while time.time() - begun < 180 and not any("emulator stopped" in x for x in self.log(begun - 1)):
            time.sleep(0.5)
        return time.time() - begun

    def pictures(self, serial: str) -> tuple[int, int]:
        """What Android draws, and what TUMR (the phone window, an agent) sees."""
        r = subprocess.run([self.adb, "-P", str(PORT), "-s", serial, "exec-out", "screencap", "-p"], capture_output=True, timeout=60)
        out = self.home / "bench.png"
        out.unlink(missing_ok=True)
        self.cli("screenshot", "--out", str(out), "--target", serial, limit=60)
        return lit(r.stdout), lit(out.read_bytes()) if out.exists() else -1

    def app(self, serial: str) -> float | None:
        """Seconds until the app is there; None: it did not open."""
        package = self.a.activity.split("/")[0]
        if f"package:{package}" not in self.sh(serial, f"pm list packages {package}"):
            subprocess.run([self.adb, "-P", str(PORT), "-s", serial, "install", "-r", self.a.apk], capture_output=True, timeout=180)
        begun = time.time()
        # Android stops waiting after 10 s ("Status: timeout"), the app may still come
        text = self.sh(serial, f"am force-stop {package}; am start -W -n {self.a.activity}", 90)
        while "Status: ok" not in text and time.time() - begun < 45:
            if f"{package}/" in self.sh(serial, "dumpsys activity activities | grep -m1 'topResumedActivity'", 20):
                break
            time.sleep(0.5)
        else:
            if "Status: ok" not in text:
                return None
        return time.time() - begun

    def front(self, serial: str) -> str:
        """The package Android shows now."""
        text = self.sh(serial, "dumpsys activity activities | grep -m1 topResumedActivity", 20)
        found = re.search(r" ([\w.]+)/", text)
        return found[1] if found else "unknown"

    def keep_logs(self, serial: str, name: str):
        """For a fault: Android's log and the emulator's."""
        where = self.home / "faults"
        where.mkdir(exist_ok=True)
        (where / f"{name}.logcat.txt").write_text(self.sh(serial, "logcat -d", 40), encoding="utf8")
        for f in glob.glob(str(self.home / "logs/emulator-*.log")):
            if "failed" not in f and time.time() - os.path.getmtime(f) < 300:
                (where / f"{name}.{Path(f).name}").write_bytes(Path(f).read_bytes())

    def rounds(self, busy: int):
        limit = APP_OPENS[1 if busy else 0]
        load = [subprocess.Popen([sys.executable, __file__, "--burn", "36000"]) for _ in range(busy)]
        print(f"\n## {busy} busy processors, {self.a.times} starts of each size")
        try:
            for size in self.a.sizes:
                waits, opens, second, caught, fresh = [], [], 0, 0, 0
                for n in range(self.a.times):
                    begun = time.time()
                    serial, took, v = self.boot(size)
                    if not serial:
                        continue
                    waits.append(took)
                    # used like by a person, so that the stop saves a new state each time
                    self.cli("input", "key", "home", "--target", serial)
                    time.sleep(1.5)  # Android may act on it late, and would put the app away again
                    opened = self.app(serial)
                    time.sleep(1.5)
                    android, tumr = self.pictures(serial)
                    front = self.front(serial)
                    if opened is not None and (min(android, tumr) < self.a.drawn or front != self.a.activity.split("/")[0]):
                        # black, or something else in front: does it stay so, and what does Android say?
                        since = time.time()
                        while time.time() - since < 25 and not any("is advised" in x for x in self.log(since - 15)):
                            time.sleep(1)
                        # TB-158: TUMR has to notice it and offer a restart
                        told = f"TUMR says so after {time.time() - since:.0f} s" if time.time() - since < 25 else "TUMR says NOTHING"
                        later = self.pictures(serial)
                        crash = " / ".join(self.sh(serial, "logcat -d -b crash -t 6").split("\n")[:4])[:300]
                        self.keep_logs(serial, f"{size}-{busy}-{n + 1}")
                        print(f"   LOOK: {size}, start {n + 1}: {told}; front {front}, then {self.front(serial)}, lit {later[0]}/{later[1]} %; crash log: {crash or 'empty'}")
                    self.stop(size)
                    log = self.log(begun)
                    bad = sum("the saved state is bad" in x for x in log)
                    second += bad > 0
                    where = f"{size}, start {n + 1}, {busy} busy"
                    if opened is None or opened > limit:
                        self.fail(f"{where}: the app did not open within {limit} s")
                    else:
                        opens.append(opened)
                    if opened is not None and front != self.a.activity.split("/")[0]:
                        self.fail(f"{where}: {front} is in front, not the app")
                    if min(android, tumr) < self.a.drawn:
                        self.fail(f"{where}: black, or not the app's picture (Android {android} %, TUMR {tumr} %)")
                    if v.get("gpu") != "host":
                        self.fail(f"{where}: software graphics")
                    if any("turned off and on" in x for x in log):
                        self.fail(f"{where}: the screen was turned off and on")
                    fresh += not any("saved=true" in x for x in log)
                    caught += sum("tried out" in x and "good=false" in x for x in log)
                    kind = str(v.get("mode")) + (f", {bad} bad saved state(s) first" if bad else "")
                    print(f"   {where}: {took:.0f} s ({kind}), app {opened or -1:.1f} s, lit {android}/{tumr} %")
                if waits and opens:
                    print(f"   {size}: start median {st.median(waits):.0f} s, longest {max(waits):.0f} s; app median {st.median(opens):.1f} s; {second} of {len(waits)} needed another try; {caught} dead states caught at the stop, {fresh} times nothing saved")
        finally:
            for p in load:
                p.kill()

    def sizes(self):
        print("\n## sizes on one emulator, taps, hinge")
        self.cli("device", "size", "add", "bench-wide", "2000x1200", "--density", "240")
        for size, want in (("standard", "1080x2400"), ("compact", "1080x2340"), ("large", "1440x3120"), ("custom-bench-wide", "2000x1200")):
            code, text = self.cli("device", "use", size)
            serial = self.serial()
            if code or not serial:
                self.fail(f"{size}: {text.strip()[-200:]}")
                continue
            shown = re.findall(r"size: (\d+x\d+)", self.sh(serial, "wm size"))[-1:]
            self.app(serial)
            time.sleep(2)
            hit = self.tap_lands(serial, want)
            print(f"   {size}: Android shows {shown}, a tap lands {'right' if hit else 'WRONG'}")
            if shown != [want] or not hit:
                self.fail(f"{size}: size {shown}, tap {hit}")
        self.stop("large")  # shares the standard emulator (TB-147)
        for size, cover in (("fold", "884x2208"), ("flip", "1080x1124")):
            serial, _, _ = self.boot(size)
            if not serial:
                continue
            for angle in (90, 0, 180, 0):
                self.cli("device", "posture", "--angle", str(angle), "--target", serial)
            shown = re.findall(r"size: (\d+x\d+)", self.sh(serial, "wm size"))[-1:]
            if shown != [cover]:
                self.fail(f"{size} closed: {shown}")
            self.stop(size)
            serial, _, _ = self.boot(size)
            text = self.sh(serial, "wm size") if serial else ""
            print(f"   {size}: closed {shown}, after the next start {text.split()[-1:]}")
            if "Override" in text:
                self.fail(f"{size}: open again, but still on the cover screen (TB-146)")
            self.stop(size)

    def serial(self) -> str | None:
        out = subprocess.run([self.adb, "-P", str(PORT), "devices"], capture_output=True, text=True).stdout
        found = re.findall(r"^(emulator-\d+)\s+device", out, re.M)
        ours = [s for s in found if self.sh(s, "echo here").strip() == "here"]
        return ours[0] if ours else None

    def tap_lands(self, serial: str, size: str) -> bool:
        """TB-153: a tap at the numbers Android uses arrives there. Android logs touches in the pixels
        of the panel, where another size is drawn as large as it fits, in the middle."""
        width, height = map(int, size.split("x"))
        panel = re.findall(r"Physical size: (\d+)x(\d+)", self.sh(serial, "wm size"))
        if not panel:
            return False
        pw, ph = map(int, panel[0])
        scale = min(pw / width, ph / height)
        x, y = int(width * 0.8), int(height * 0.7)
        want = (x * scale + (pw - width * scale) / 2, y * scale + (ph - height * scale) / 2)
        self.cli("input", "tap", str(x), str(y), "--target", serial)
        time.sleep(0.7)
        text = self.sh(serial, "dumpsys input | grep -oE 'pointers=\\[0: \\([0-9.]+, [0-9.]+' | tail -1")
        points = [(float(a), float(b)) for a, b in re.findall(r"\(([\d.]+), ([\d.]+)", text)]
        return any(abs(a - want[0]) < 6 and abs(b - want[1]) < 6 for a, b in points)

    def dialog(self):
        print("\n## Android's own user interface does not answer (provoked)")
        serial, _, _ = self.boot("standard")
        if not serial:
            return
        pid = self.sh(serial, "pidof com.android.systemui").strip()
        self.app(serial)
        begun = time.time()
        self.sh(serial, f"su 0 kill -STOP {pid}")
        first = last = None
        while time.time() - begun < 150:
            self.sh(serial, "input swipe 3 1200 300 1200 100", 8)
            if "Application Not Responding: com.android.systemui" in self.sh(serial, "dumpsys window | grep mCurrentFocus", 15):
                first = first or time.time()
                last = time.time()
            elif first and time.time() - last > 40:
                break
        package = self.a.activity.split("/")[0]
        stays = last - first if first else -1
        alive = bool(self.sh(serial, f"pidof {package}").strip())
        print(f"   over after {stays:.0f} s, the app is still open: {alive}")
        if not first or stays > DIALOG_STAYS or not alive:
            self.fail(f"dialog: {stays:.0f} s, app open {alive}")
        self.stop("standard")

    def end_in_a_start(self):
        print("\n## TUMR ends in the middle of a start")
        p = subprocess.Popen([self.a.tumr, "device", "boot", "standard", "--cold"], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        time.sleep(9)
        self.cli("stop", limit=200)
        time.sleep(5)
        p.kill()
        left = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'qemu|tumr-core' }).CommandLine"], capture_output=True, text=True).stdout
        ours = [x for x in left.splitlines() if str(self.tools).lower() in x.lower()]
        print(f"   left behind: {len(ours)}")
        if ours:
            self.fail("an emulator is left behind (TB-143)")

    def run(self):
        self.cli("stop", limit=200)  # no emulator of an earlier run
        self.cli("start")
        try:
            for busy in self.a.busy:
                self.rounds(busy)
            if not self.a.quick:
                self.sizes()
                self.dialog()
                self.end_in_a_start()
        finally:
            self.cli("stop", limit=200)
        print(f"\n{'RED: ' + str(len(self.red)) if self.red else 'all green'}")
        for x in self.red:
            print(f"  {x}")
        return 1 if self.red else 0


def main():
    if sys.argv[1:2] == ["--burn"]:
        return burn(float(sys.argv[2]))
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    installed = Path(os.environ["LOCALAPPDATA"]) / "Toolchain Universal Mobile Runtime/tumr.exe"
    p.add_argument("--home", required=True)
    p.add_argument("--tumr", default=str(installed))
    p.add_argument("--sdk", required=True)
    p.add_argument("--apk", default=str(HALDEN))
    p.add_argument("--activity", default="com.tumr.samples.halden/.MainActivity")
    p.add_argument("--times", type=int, default=20)
    p.add_argument("--busy", type=int, nargs="*", default=[0, 6])
    p.add_argument("--sizes", nargs="*", default=["standard", "fold", "flip", "tablet"])
    p.add_argument("--quick", action="store_true", help="only the starts")
    p.add_argument("--drawn", type=int, help="percent of the screen the app lights; less is a fault")
    a = p.parse_args()
    if a.drawn is None:
        # the default app is bright (99 %), the home screen that may be left standing is not (32 %)
        a.drawn = 60 if a.activity == p.get_default("activity") else 2
    return Bench(a).run()


if __name__ == "__main__":
    sys.exit(main())
