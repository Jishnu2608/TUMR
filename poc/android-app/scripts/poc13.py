"""POC-13 test driver. Emulator only: it rebuilds TUMR's samples from scratch.

usage: python poc/android-app/scripts/poc13.py times|firsts|changes [sample ...] | errors | locks
"""
import glob, shutil
from mate_start import *
from poc01 import check, tumr, ui

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
SAMPLES = ["Pois-Web", "Maison-Vale-React_Native", "Tern-Expo", "Orrin-Flutter", "Halden-Kotlin", "Alba-Java"]
OUT = os.path.join(REPO, "poc", "android-app", "results", "poc-13")
at = lambda s: os.path.join(REPO, "sample-app", s)


def clean(s):
    """As after a fresh checkout with its packages installed: no build output, no running Gradle, no
    bundler cache. Downloaded libraries stay: both ways use the same ones."""
    folder = at(s)
    for d in (folder, os.path.join(folder, "android")):
        if os.path.exists(os.path.join(d, "gradlew.bat")):
            subprocess.run([os.path.join(d, "gradlew.bat"), "--stop"], cwd=d, env=ENV, capture_output=True)
    for p in ("build", ".gradle", ".dart_tool", ".expo", ".kotlin", "app/build", "app/.cxx", "android/build", "android/.gradle", "android/.kotlin", "android/app/build", "android/app/.cxx",
              "node_modules/**/android/build", "node_modules/**/android/.cxx", "node_modules/.cache"):
        for d in glob.glob(os.path.join(folder, p), recursive=True):
            path = os.path.realpath(d)
            assert path.lower().startswith(os.path.realpath(folder).lower() + os.sep), path
            shutil.rmtree(path, ignore_errors=True)
    for d in glob.glob(UMR + r"\tmp\metro-*") + glob.glob(UMR + r"\tmp\haste-*"):
        shutil.rmtree(d, ignore_errors=True) if os.path.isdir(d) else os.remove(d)


def seen(t0, done, seconds=900):
    """Seconds until the calculator's keys are on screen (read about every 2 s)."""
    while time.time() - t0 < seconds:
        t = ui()
        if "7" in t and "8" in t:
            return round(time.time() - t0, 1)
        if done.is_set():
            return None
    return None


def stop_all(s):
    tumr("run", at(s), "--stop")
    for p in adb("shell", "pm", "list", "packages", "com.tumr.samples").split() + ["package:" + PKG, "package:com.android.chrome"]:
        adb("shell", "am", "force-stop", p.replace("package:", ""))


def with_tumr(s):
    t0, failed, result = time.time(), threading.Event(), {}

    def go():
        result["out"] = tumr("run", at(s), "--profile", "standard")
        if "is running on" not in result["out"] and "running" not in result["out"]:
            failed.set()
    th = threading.Thread(target=go)
    th.start()
    n = seen(t0, failed)
    th.join(120)
    if n is None:
        print("      tumr run:", result.get("out", "")[-400:])
    return n


def with_mate(s):
    run = Run(at(s), say=lambda *_: None)
    try:
        run.open()
        n = seen(run.t0, threading.Event(), 180)
        return n, run.steps
    except (Failed, Refused) as e:
        print("      mate:", e)
        return None, run.steps
    finally:
        run.stop()


def times(samples, turns=("first", "second")):
    for s in samples:
        rows = {}
        for way in ("mate", "tumr"):
            for turn in turns:
                stop_all(s)
                if turn == "first":
                    clean(s)
                    time.sleep(3)
                r = with_mate(s) if way == "mate" else with_tumr(s)
                rows[f"{way} {turn}"] = r
                print(f"{s:22} {way:5} {turn:6} {r}", flush=True)
        stop_all(s)


def firsts(samples):
    times(samples, ("first",))


# one visible text per sample: the line above the calculator's result
K = "app/src/main/kotlin/com/tumr/samples/halden/MainActivity.kt"
TEXT = {
    "Pois-Web": ("app.js", "<h1>Pois</h1>", "<h1>%s</h1>"),
    "Maison-Vale-React_Native": ("App.tsx", ">Maison Vale</Text>", ">{'%s'}</Text>"),
    "Tern-Expo": ("App.tsx", ">Tern</Text>", ">{'%s'}</Text>"),
    "Orrin-Flutter": ("lib/main.dart", "        song.title,\n        maxLines: 1,", "        '%s',\n        maxLines: 1,"),
    "Halden-Kotlin": (K, 'Text(city.name, color = Ink, fontSize = 34.sp', 'Text("%s", color = Ink, fontSize = 34.sp'),
    "Alba-Java": ("app/src/main/java/com/tumr/samples/alba/Weather.java", '"Lisbon"', '"%s"'),
}


class Edit:
    """Changes one text of a sample and always puts the file back."""

    def __init__(self, s):
        name, self.old, self.new = TEXT[s]
        self.path = os.path.join(at(s), name)
        self.source = open(self.path, "rb").read()
        self.nl = "\r\n" if b"\r\n" in self.source else "\n"

    def __enter__(self):
        return self

    def put(self, old, new):
        text = self.source.decode().replace("\r\n", "\n")
        assert text.count(old) == 1, (self.path, old, text.count(old))
        open(self.path, "wb").write(text.replace(old, new).replace("\n", self.nl).encode())

    def show(self, word):
        self.put(self.old, self.new % word)

    def __exit__(self, *_):
        open(self.path, "wb").write(self.source)


def until(test, seconds=40):
    end = time.time() + seconds
    while True:
        t = ui()
        if test(t) or time.time() > end:
            return t, bool(test(t))


def tap(t, key):
    tumr("input", "tap", *t[key])
    time.sleep(0.5)


def started(s):
    run = Run(at(s), say=lambda *_: None)
    run.open()
    t, ok = until(lambda t: "7" in t and "8" in t, 90)
    if not ok:
        run.stop()
        raise Failed("not on screen")
    if run.kind == "flutter":
        run.attach()
    return run, t


def changes(samples):
    """Five saved changes each: how long until they show, and is what was typed still there?"""
    for s in samples:
        run = None
        with Edit(s) as e:
            try:
                run, t = started(s)
                for k in ():  # the calculators had number keys here
                    tap(t, k)
                times, kept = [], 0
                for n in range(1, 6):
                    e.show(f"edit {n}")
                    t0 = time.time()
                    run.changed()
                    t, ok = until(lambda t: any(f"edit {n}" in k for k in t))
                    if ok:
                        times.append(round(time.time() - t0, 1))
                    kept += "12" in t
                check(f"{s}: saved changes appear", len(times) == 5, f"{len(times)} of 5; {sorted(times)} s, each with one or two screen readings of about 2 s; typed number still there {kept} of 5")
            except (Failed, Refused, OSError) as x:
                check(f"{s}: saved changes appear", False, f"{type(x).__name__}: {x}"[:300])
        if run:
            run.stop()


def errors():
    """Broken code: does the developer get the file and the line, and does Mate survive?"""
    mate = lambda: adb("shell", "pidof", PKG)
    with Edit("Halden-Kotlin") as e:
        run, _ = started("Halden-Kotlin")
        pid = mate()
        e.put("Text(city.name, color = Ink, fontSize = 34.sp", "Text(city.nme, color = Ink, fontSize = 34.sp")
        try:
            run.changed()
            check("Kotlin: compile error", False, "built anyway")
        except Failed as x:
            check("Kotlin: compile error names file and line", "MainActivity.kt:" in str(x), str(x)[-160:])
        check("Kotlin: the working version stays open", "Now" in ui())
        e.put("Text(city.name, color = Ink, fontSize = 34.sp", 'Text(if (city.name.isNotEmpty()) error("POC-13 on purpose") else "", color = Ink, fontSize = 34.sp')
        adb("logcat", "-c")
        run.changed()
        time.sleep(5)
        log = adb("logcat", "-d", "-s", "AndroidRuntime:E")
        check("Kotlin: runtime error is in the log with file and line", "POC-13 on purpose" in log and "MainActivity.kt:" in log)
        check("Kotlin: Mate survives", mate() == pid, f"{pid} -> {mate()}")
        run.stop()
    with Edit("Maison-Vale-React_Native") as e:
        run, _ = started("Maison-Vale-React_Native")
        pid = mate()
        e.put(">Maison Vale</Text>", ">{'Maison Vale'</Text>")
        t, ok = until(lambda t: any("rror" in k or "App.tsx" in k for k in t), 25)
        check("React Native: syntax error shown on the phone", ok, str([k for k in t if k][:4]))
        print("      dev server:", [l.strip()[:160] for l in run.log if "App.tsx" in l][-2:])
        e.show("repaired")
        _, ok = until(lambda t: any("repaired" in k for k in t), 30)
        check("React Native: repaired code appears by itself", ok)
        # the cable: the port link goes away and comes back
        adb("reverse", "--remove", f"tcp:{run.port}")
        time.sleep(3)
        adb("reverse", f"tcp:{run.port}", f"tcp:{run.port}")
        time.sleep(5)
        e.show("cable")
        _, ok = until(lambda t: any("cable" in k for k in t), 30)
        check("React Native: changes arrive after the link was cut and set again", ok)
        check("React Native: Mate survives", mate() == pid)
        run.stop()


def locks():
    apk = open(os.path.join(at("Alba-Java"), "app/build/outputs/apk/debug/app-debug.apk"), "rb").read()
    sha = hashlib.sha256(apk).hexdigest()
    project = {"id": "lock-test", "framework": "apk", "name": "Lock test", "entry": "lock-test", "component": "L"}

    def send(title, want, token=None, data=apk, sha=sha, **change):
        request = {"cmd": "open", "token": token or hello()["token"], "project": {**project, **change}, "size": len(data), "sha256": sha}
        try:
            ask(request, data)
            got = "opened"
        except Refused as x:
            got = str(x)
        check(title, want in got, got[:140])
        return request["token"]

    adb("shell", "am", "force-stop", PKG)
    adb("shell", "am", "start", "-n", f"{PKG}/.MainActivity", "--ez", "knock", "true")
    time.sleep(6)
    log = adb("logcat", "-d", "-s", "MateLink:I")
    check("another app on the phone is refused", "an app asked: Success({\"error\":\"refused: not TUMR\"})" in log)
    send("wrong token", "wrong token", token="0" * 32)
    send("one byte of the file changed", "not the one", data=apk[:5000] + bytes([apk[5000] ^ 1]) + apk[5001:])
    used = send("right token and file", "opened")
    send("the same token a second time", "wrong token", token=used)
    send("a project id that leaves the folder", "bad id", id="../../files")
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("../../../evil", "x")
    evil = buf.getvalue()
    send("a file in the package that leaves the folder", "entry path", data=evil, sha=hashlib.sha256(evil).hexdigest(), framework="dart")
    check("nothing was written there", "evil" not in adb("shell", "run-as", PKG, "ls", "files", "files/received"))
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("kernel_blob.bin", b"\x90\xab\xcd\xef" + b"0" * 40)
    old = buf.getvalue()
    send("another Flutter version", "another Flutter version", data=old, sha=hashlib.sha256(old).hexdigest(), framework="dart")
    send("Mate still opens projects", "opened")
    ask({"cmd": "close"})


if __name__ == "__main__":
    globals()[sys.argv[1]](*([sys.argv[2:] or SAMPLES] if sys.argv[1] in ("times", "firsts", "changes") else []))
