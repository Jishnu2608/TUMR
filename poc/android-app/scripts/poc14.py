"""POC-14 test driver: is the check right? Emulator only.

usage: python poc/android-app/scripts/poc14.py mate [project ...]   what really happens in Mate
       python poc/android-app/scripts/poc14.py installed            the Android ones as installed apps
       python poc/android-app/scripts/poc14.py compare | rules      the check against both
"""
import sys
from mate_start import *
from mate_check import check as mate_check
from poc14_projects import ALL, ANDROID, EXPO, RN, ROOT, folder

OUT = os.path.join(ROOT, "results", "poc-14")
SAMPLE = os.path.join(ROOT, "..", "..", "sample-app", "Maison-Vale-React_Native")
FACTS = os.path.join(OUT, "facts.json")


def facts():
    return json.load(open(FACTS, encoding="utf-8")) if os.path.exists(FACTS) else {}


def keep(i, way, value):
    f = facts()
    f.setdefault(i, {})[way] = value
    json.dump(f, open(FACTS, "w", encoding="utf-8", newline="\n"), indent=1)
    print(f"{i:12} {way:9} {value}", flush=True)


def heard(i, seconds):
    """The project's own report from the log: {'opened': True, key: 'ok' | 'failed ...'}"""
    end, found = time.time() + seconds, {}
    while time.time() < end and len(found) < 2:
        for m in re.finditer(rf"CHECK {i} ([\w-]+) ?(ok|failed[^\r\n]{{0,110}})?", adb("logcat", "-d", "-v", "raw")):
            found[m.group(1)] = (m.group(2) or True)
        time.sleep(0.7)
    return {k: re.sub(r"\s*\(?http://\S+|',? source.*", "", v) if isinstance(v, str) else v for k, v in found.items()}


class Sample(Run):
    """React Native and Android test projects share one installation, so their tools live elsewhere."""

    def package(self):
        i = os.path.basename(self.folder)
        if i in RN or i == "r-community":
            self.serve(["node", os.path.join(SAMPLE, "node_modules", "react-native", "cli.js"), "start", "--config", os.path.join(self.folder, "metro.config.js"), "--host", "127.0.0.1", "--port", "PORT", "--no-interactive"], ENV)
            return {"framework": "rn", "url": f"localhost:{self.port}", "entry": "index", "component": i, "name": i}, b""
        if i in EXPO:
            self.serve(["node", os.path.join(ROOT, "node_modules", "expo", "bin", "cli"), "start", "--port", "PORT", "--localhost"], ENV)
            return {"framework": "rn", "url": f"localhost:{self.port}", "entry": "index", "component": "main", "name": i}, b""
        if i in ANDROID:
            apk = os.path.join(self.folder, "build", "outputs", "apk", "debug", i + "-debug.apk")
            activity = re.search(r"launchable-activity: name='([^']+)'", subprocess.run([AAPT, "dump", "badging", apk], capture_output=True, text=True, encoding="utf-8").stdout).group(1)
            return {"framework": "apk", "entry": self.id, "component": i, "name": i, "activity": activity}, open(apk, "rb").read()
        if self.kind == "flutter":
            self.build([FLUTTER, "--suppress-analytics", "pub", "get", "--offline"], FLUTTER_ENV)
        return super().package()

    def spawn(self, cmd, env, cwd=None):
        return super().spawn(cmd, env, SAMPLE if os.path.basename(self.folder) in (*RN, "r-community") else cwd)


def mate(which):
    import mate_start
    for i in which or ALL:
        mate_start.detect = (lambda f, real=detect: "android" if os.path.basename(f) in ANDROID else real(f))
        run = Sample(folder(i), say=lambda *_: None)
        adb("logcat", "-c")
        pid = adb("shell", "pidof", PKG)
        try:
            run.open()
            found = heard(i, 60 if run.kind != "android" else 12)
            if not found.get("opened"):
                found["opened"] = False
        except (Failed, Refused) as e:
            found = {"opened": False, "why": " ".join(str(e).split())[:200]}
        now = adb("shell", "pidof", PKG)
        found["mate"] = "runs" if now and (not pid or now == pid) else f"{pid} -> {now}"
        keep(i, "mate", found)
        run.stop()


def installed(which=()):
    """The control: does each test feature work at all, in an ordinary installed app?"""
    for i in which or ANDROID:
        apk, package = os.path.join(folder(i), "build", "outputs", "apk", "debug", i + "-debug.apk"), "com.example." + i.replace("-", "")
        adb("install", "-r", "-g", "-t", apk)
        adb("logcat", "-c")
        adb("shell", "monkey", "-p", package, "-c", "android.intent.category.LAUNCHER", "1")
        keep(i, "installed", heard(i, 12))
        adb("uninstall", package)


def rules():
    """The parts of the check that need no phone: versions, names in build files, TUMR's own samples."""
    import tempfile
    from mate_check import allows, fits
    from poc01 import check
    check("module versions", [fits(*x) for x in (("1.0.0", "1.2.0"), ("1.3.0", "1.2.0"), ("2.0.0", "1.2.0"), ("0.4.1", "0.5.0"), ("0.5.0", "0.5.2"), ("~58.0.2", "58.0.16"))] == [True, False, False, False, True, True])
    check("Flutter ranges", [allows(x, "3.50.0") for x in ("'>=3.0.0 <4.0.0'", "^3.50.0", "3.44.0", "'>=3.51.0'", ">=3.0.0 <3.50.0")] == [True, True, False, False, False])
    for build, want in (("implementation(libs.play.billing)", "payments"), ('implementation "com.google.android.gms:play-services-maps:19.0.0"', "maps"), ("implementation(libs.androidx.work.runtime.ktx)", "self-starting"), ("implementation(libs.google.auth)", "google-sign-in"), ("// nothing", None)):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "gradle")), os.makedirs(os.path.join(d, "app", "src", "main"))
            open(os.path.join(d, "gradle", "libs.versions.toml"), "w").write('[libraries]\nplay-billing = { group = "com.android.billingclient", name = "billing", version = "8.0.0" }\nandroidx-work-runtime-ktx = { module = "androidx.work:work-runtime-ktx", version = "2.10.0" }\ngoogle-auth = { module = "com.google.android.gms:play-services-auth", version.ref = "x" }\n')
            open(os.path.join(d, "app", "build.gradle.kts"), "w").write(f"dependencies {{ {build} }}")
            open(os.path.join(d, "app", "src", "main", "AndroidManifest.xml"), "w").write("<manifest/>")
            got = [x["key"] for x in mate_check(d)["reasons"]]
            check(f"build file: {build[:48]}", got == ([want] if want else []), str(got))
    for s in ("Tern-Expo", "Maison-Vale-React_Native", "Orrin-Flutter", "Halden-Kotlin", "Alba-Java", "Pois-Web", "Hardware Scan"):
        c = mate_check(os.path.join(ROOT, "..", "..", "sample-app", s))
        check(f"{s} is Ready, as it was in Mate", c["answer"] == "Ready", f"{c['seconds']} s {[x['what'] for x in c['reasons']]}")


def compare():
    right, f = 0, facts()
    print(f"{'project':12} {'the check says':20} {'in Mate':62} verdict")
    tally = {"right": [], "false alarm": [], "MISSED": [], "by rule": []}
    for i in ALL:
        c, m = mate_check(folder(i)), f.get(i, {}).get("mate", {})
        keys = {x["what"][0].split(" ")[0] if x["key"] in ("module-missing", "module-version") else x["key"] for x in c["reasons"]}
        failed = {k for k, v in m.items() if isinstance(v, str) and v.startswith("failed")}
        works = m.get("opened") and not failed and (not i.endswith("splash") or m.get("start") == "ok")
        if i == "r-version":
            verdict = "by rule"
        elif works:
            verdict = "right" if c["answer"] == "Ready" else "false alarm"
        elif not m.get("opened") or i.endswith("splash"):
            verdict = "right" if c["answer"] == "Full only" else "MISSED"
        else:
            verdict = "right" if failed <= keys and c["answer"] != "Ready" else "MISSED"
        tally[verdict].append(i)
        shown = "works" if works else "stops at its start screen" if i.endswith("splash") else "; ".join(f"{k}: {v}" for k, v in m.items() if k not in ("opened", "mate")) or "does not open"
        print(f"{i:12} {c['answer']:20} {shown[:62]:62} {verdict}")
    print("\n" + "\n".join(f"{k}: {len(v)}  {' '.join(v) if k != 'right' else ''}" for k, v in tally.items()))


if __name__ == "__main__":
    globals()[sys.argv[1]](*([sys.argv[2:]] if sys.argv[1] in ("mate", "installed") else []))
