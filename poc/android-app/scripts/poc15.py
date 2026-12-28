"""POC-15 test driver: a project goes from Preview to Full and back. Emulator only.

usage: python poc/android-app/scripts/poc15.py preview | full | edit | icons | signature | remove
"""
import sys
from mate_start import *
from poc01 import ROOT, check, tumr, ui

K = os.path.join(ROOT, "projects", "kotlin-k")
K_APK = os.path.join(K, "app", "build", "outputs", "apk", "debug", "app-debug.apk")
MAIN = os.path.join(K, "app", "src", "main", "kotlin", "com", "example", "kotlink", "MainActivity.kt")
FULL_PKG = "com.example.kotlink"
has = lambda text: lambda t: any(text in k for k in t)


def until(test, seconds=20):
    end = time.time() + seconds
    while True:
        t = ui()
        if test(t) or time.time() > end:
            return t, bool(test(t))


def tap(t, text):
    tumr("input", "tap", *t[text if text in t else next(k for k in t if k.startswith(text))])
    time.sleep(1)


def line(t, start):
    return next((k for k in t if k.startswith(start)), "")


def log(text):
    return [l for l in adb("logcat", "-d", "-s", "KotlinK:I").splitlines() if text in l]


def front():
    return adb("shell", "dumpsys window | grep mCurrentFocus").split(" ")[-1].strip("}")


def features(where, expect):
    """Uses each feature and says what happened."""
    adb("logcat", "-c")
    t, _ = until(has("Full:"), 40)
    tap(t, "Ask")
    t, asked = until(lambda t: has("Allow")(t) or has("notifications")(t), 6)
    if line(t, "Allow"):
        print("      the prompt names:", line(t, "Allow"))
        tap(t, "Allow")
        t, _ = until(has("Full:"))
    for name in ("Third", "Service", "Remind"):
        tap(t, name)
        time.sleep(1.5)
        if name == "Third" and has("Third screen of K")(ui()):
            adb("shell", "input", "keyevent", "4")
        t, _ = until(has("Full:"))
        print(f"      {where}: {name}: {line(t, 'Full:')}", flush=True)
    check(f"{where}: third screen", bool(log("full third started")) == expect)
    check(f"{where}: background service", bool(log("service runs")) == expect)
    if expect:  # the app is closed, not force-stopped: a reminder must still come
        adb("shell", "input", "keyevent", "3")
        time.sleep(1)
        adb("shell", "am", "stop-app", FULL_PKG)
    time.sleep(22)
    check(f"{where}: reminder after {'the app was closed' if expect else '15 s'}", bool(log("reminder fired")) == expect)


def preview():
    run = Run(K)
    try:
        run.open()
        print("      the check says:", *limits(K_APK), sep="\n        - ")
        until(has("Full:"), 40)
        adb("shell", "input", "swipe", "540", "1900", "540", "700", "400")
        t, _ = until(has("Save a file"), 10)
        tap(t, "Save a file")
        adb("shell", "input", "swipe", "540", "700", "540", "1900", "400")
        print("     ", line(until(has("Full:"))[0], "Package:"))
        features("Preview", False)
        check("Preview: the project stays open and Mate runs", has("Full:")(ui()) and bool(adb("shell", "pidof", PKG)))
    finally:
        run.stop()


def register():
    """What TUMR would do after its install: tell Mate what it may open."""
    activity = next(a for a in manifest(K_APK)[1]["activity"] if a.endswith(".MainActivity"))
    mate = hello()
    ask({"cmd": "full", "token": mate["token"], "project": {"id": "kotlin-k", "name": "Kotlin K", "package": FULL_PKG, "activity": activity}})


def full():
    t0 = time.time()
    out = tumr("run", K, "--profile", "standard")
    check("Full: built and installed by one tumr run", "is running on" in out, f"{time.time() - t0:.0f} s" if "is running on" in out else out[-300:])
    tumr("run", K, "--stop")
    register()
    adb("shell", "input", "keyevent", "3")
    adb("shell", "am", "start", "-n", f"{PKG}/com.tumr.mate.poc.MainActivity")
    t, ok = until(has("Open Kotlin K (Full)"))
    check("Full: in Mate's list", ok, str([k for k in t if k][:5]))
    tap(t, "Open Kotlin K (Full)")
    t, _ = until(has("Package:"))
    check("Full: opened from Mate, with its own identity", line(t, "Package:") == f"Package: {FULL_PKG}", front())
    check("Full: starts without Preview's data", line(t, "Saved before:") == "Saved before: no", line(t, "Saved before:"))
    adb("shell", "input", "keyevent", "4")
    time.sleep(2)
    check("Back from Full leads to Mate", PKG in front(), front())
    tap(until(has("Open Kotlin K (Full)"))[0], "Open Kotlin K (Full)")
    features("Full", True)


def edit():
    """One saved change reaches both."""
    s = open(MAIN, "rb").read()
    try:
        run = Run(K, say=lambda *_: None)
        run.open()
        until(has("Kotlin edit"))
        open(MAIN, "wb").write(s.replace(b"Kotlin edit 6", b"Kotlin edit 7"))
        t0 = time.time()
        run.changed()
        _, ok = until(has("Kotlin edit 7"), 40)
        check("the change shows in Preview", ok, f"{time.time() - t0:.0f} s")
        run.stop()
        t0 = time.time()
        tumr("run", K, "--profile", "standard")
        _, ok = until(lambda t: has("Kotlin edit 7")(t) and has(f"Package: {FULL_PKG}")(t), 40)
        check("the same change shows in Full", ok, f"{time.time() - t0:.0f} s")
        open(MAIN, "wb").write(s.replace(b"Kotlin edit 6", b"Kotlin edit 8"))
        t0 = time.time()
        _, ok = until(has("Kotlin edit 8"), 60)
        check("the next change reaches Full by itself", ok, f"{time.time() - t0:.0f} s")
    finally:
        open(MAIN, "wb").write(s)
        time.sleep(12)
        tumr("run", K, "--stop")


def packages():
    return sorted(p[8:] for p in adb("shell", "pm", "list", "packages", "-3").split())


def remove():
    other = os.path.abspath(os.path.join(ROOT, "..", "..", "sample-app", "Alba-Java", "app", "build", "outputs", "apk", "debug", "app-debug.apk"))
    print("      installed:", adb("install", "-t", K_APK).split()[-1], adb("install", "-r", "-t", other).split()[-1])
    register()
    adb("shell", "am", "start", "-n", f"{PKG}/com.tumr.mate.poc.MainActivity")
    before = packages()
    for answer, gone in (("Cancel", False), ("OK", True)):
        t, _ = until(has("Remove Kotlin K"))
        tap(t, "Remove Kotlin K")
        t, _ = until(lambda t: answer in t or answer.upper() in t, 10)
        print("      Android asks:", [k for k in t if k and "id/" not in k][:5])
        tap(t, answer if answer in t else answer.upper())
        t, _ = until(has("Kotlin K removed" if gone else "Kotlin K kept"))
        left = packages()
        check(f"{answer}: " + ("only this app is gone" if gone else "nothing is removed"), left == [p for p in before if not (gone and p == FULL_PKG)], line(t, "Kotlin K"))
    check("removed from Mate's list", not has("Open Kotlin K (Full)")(ui()))


NO_ICON = os.path.join(os.path.dirname(os.path.abspath(__file__)), "no-icon.init.gradle")


def in_app_list(name="kotlin-k"):
    """Every page of the home screen's app list; also says how many apps it saw, as a check on itself."""
    adb("shell", "input", "keyevent", "3")
    time.sleep(1.5)
    adb("shell", "input", "swipe", "540", "1900", "540", "500", "200")
    time.sleep(2)
    seen = set()
    for _ in range(5):
        seen |= {k for k in ui() if k and "id" not in k}
        adb("shell", "input", "swipe", "540", "1800", "540", "900", "300")
        time.sleep(1)
    adb("shell", "input", "keyevent", "3")
    return name in seen, sorted(seen)


def icons():
    """What the app list shows for a Full build, with and without its launcher entry."""
    gradle = [os.path.join(K, "gradlew.bat"), ":app:assembleDebug", "--console=plain"]
    build = lambda extra: Run(K, say=lambda *_: None).build(gradle + extra, ENV)
    files = lambda: hashlib.sha256(b"".join(open(p, "rb").read() for p, _ in sources(K))).hexdigest()
    before = files()
    for title, extra, want in (("as the developer wrote it", [], True), ("built by TUMR without a launcher entry", ["--init-script", NO_ICON], False)):
        build(extra)
        adb("uninstall", FULL_PKG)
        print(f"      {title}:", adb("install", "-t", K_APK).split()[-1])
        shown, seen = in_app_list()
        check(f"{title}: {'in' if want else 'not in'} the app list", shown == want and "mate-host" in seen, f"{len(seen)} entries read, mate-host among them: {'mate-host' in seen}")
    check("the project's files are unchanged", files() == before)
    register()
    adb("shell", "am", "start", "-n", f"{PKG}/com.tumr.mate.poc.MainActivity")
    tap(until(has("Open Kotlin K (Full)"))[0], "Open Kotlin K (Full)")
    check("Mate still opens it", until(has("Package:"))[1], front())
    features("Full without icon", True)
    build([])  # leave an ordinary build behind
    adb("uninstall", FULL_PKG)


def icons_others():
    """The same build step in projects of the other frameworks: is the launcher entry gone there too?"""
    for s in ("Orrin-Flutter", "Maison-Vale-React_Native", "Tern-Expo", "Alba-Java"):
        folder = os.path.abspath(os.path.join(ROOT, "..", "..", "sample-app", s))
        folder = os.path.join(folder, "android") if os.path.exists(os.path.join(folder, "android")) else folder
        r = subprocess.run([os.path.join(folder, "gradlew.bat"), "--init-script", NO_ICON, ":app:tumrRemoveLauncherEntryDebug", "--console=plain"], cwd=folder,
                           env=FLUTTER_ENV if s == "Orrin-Flutter" else ENV, capture_output=True, text=True, encoding="utf-8", errors="replace")
        places = [os.path.join(folder, "app", "build", "intermediates"), os.path.join(folder, "..", "build", "app", "intermediates")]
        found = [os.path.join(d, f) for base in places for d, _, files in os.walk(base) for f in files if "tumrRemoveLauncherEntry" in d and f.endswith(".xml")]
        text = open(found[0], encoding="utf-8").read() if found else ""
        check(f"{s}: launcher entry removed", bool(text) and "category.LAUNCHER" not in text and "action.MAIN" in text, "" if found else (r.stdout + r.stderr)[-300:])


def signature():
    """The same app is already there, signed with another key, as Android Studio on this PC would do."""
    tools, work = UMR + r"\android-sdk\build-tools\36.0.0", tempfile.mkdtemp()
    key, other = os.path.join(work, "other.keystore"), os.path.join(work, "other.apk")
    Run(K, say=lambda *_: None).build([os.path.join(K, "gradlew.bat"), ":app:assembleDebug", "--console=plain"], ENV)
    subprocess.run([ENV["JAVA_HOME"] + r"\bin\keytool.exe", "-genkeypair", "-keystore", key, "-storepass", "android", "-keypass", "android", "-alias", "other", "-dname", "CN=Other", "-keyalg", "RSA", "-validity", "30"], capture_output=True)
    subprocess.run(["cmd", "/c", tools + r"\apksigner.bat", "sign", "--ks", key, "--ks-pass", "pass:android", "--out", other, K_APK], capture_output=True, env=ENV)
    adb("uninstall", FULL_PKG)
    print("      installed with another key:", adb("install", "-t", other))
    adb("shell", "run-as", FULL_PKG, "sh", "-c", "'mkdir -p files; echo mine > files/mine.txt'")
    out = tumr("run", K, "--profile", "standard")
    print("      tumr run says:", " ".join(out.split())[-420:])
    check("the app of the other key and its data are still there", "mine" in adb("shell", "run-as", FULL_PKG, "cat", "files/mine.txt"))
    check("the message explains it", "signed with another key" in out)
    tumr("run", K, "--stop")
    adb("uninstall", FULL_PKG)
    for f in (key, other):
        os.remove(f)


if __name__ == "__main__":
    globals()[sys.argv[1]]()
