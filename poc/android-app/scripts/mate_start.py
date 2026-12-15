"""POC-13: plays the role of `tumr mate start`: one command from a project folder to Mate.

usage: python poc/android-app/scripts/mate_start.py <project folder>     (Ctrl+C ends it)

Detects the framework, starts the dev server or builds the package, hands it to Mate through
`adb forward`, and passes on saved changes. The steps TUMR cannot do yet (TB-11, TB-13, TB-18) are
done here with the project's own tools, in the environment TUMR gives them.
"""
import hashlib, io, json, os, re, socket, subprocess, sys, tempfile, threading, time, zipfile

UMR = "D:\\UMR"
ADB = UMR + r"\android-sdk\platform-tools\adb.exe"
FLUTTER = UMR + r"\flutter\3.50.0\bin\flutter.bat"
SERIAL = os.environ.get("MATE_SERIAL", "emulator-5554")
PKG = os.environ.get("MATE_PKG", "com.tumr.mate.poc")  # POC-17: or the custom Mate
ENV = {**os.environ, "JAVA_HOME": UMR + r"\jdks\temurin-17.0.21_9", "ANDROID_HOME": UMR + r"\android-sdk", "ANDROID_USER_HOME": UMR + r"\android-user-home",
       "ANDROID_ADB_SERVER_PORT": "5137", "PUB_CACHE": UMR + r"\cache\pub", "npm_config_cache": UMR + r"\cache\npm",
       "__UNSAFE_EXPO_HOME_DIRECTORY": UMR + r"\expo-home", "EXPO_NO_TELEMETRY": "1", "TEMP": UMR + r"\tmp", "TMP": UMR + r"\tmp"}
FLUTTER_ENV = {**ENV, "APPDATA": UMR + r"\appdata", "LOCALAPPDATA": UMR + r"\localappdata"}


def adb(*args):
    return subprocess.run([ADB, "-s", SERIAL, *args], capture_output=True, text=True, encoding="utf-8", errors="replace", env=ENV).stdout.strip()


def free_port(seed):
    """The same port for the same project: for a web page another port is another address with empty storage."""
    n = 20000 + int(hashlib.sha256(seed.encode()).hexdigest(), 16) % 20000
    with socket.socket() as s:
        try:
            s.bind(("127.0.0.1", n))
            return n
        except OSError:
            pass
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Refused(Exception):
    pass


def ask(request, body=b""):
    """One request to Mate: a line of JSON, then the file."""
    port = int(adb("forward", "tcp:0", f"localabstract:{PKG}.link"))
    try:
        with socket.create_connection(("127.0.0.1", port), 10) as s:
            s.settimeout(60 if body else 8)
            s.sendall((json.dumps(request) + "\n").encode())
            try:
                s.sendall(body)
            except OSError:
                pass  # Mate answered and closed before reading the file
            data = b""
            while not data.endswith(b"\n") and (chunk := s.recv(65536)):
                data += chunk
        if not data:
            raise ConnectionError("Mate does not answer")
        answer = json.loads(data)
        if "error" in answer:
            raise Refused(answer["error"])
        return answer
    finally:
        adb("forward", "--remove", f"tcp:{port}")


def hello():
    """Brings Mate to the front (Android lets only the app in front open a screen), then asks for a one-time token."""
    # without a process, a screen of another app can still sit on Mate's old task (Google's sign-in did): start clean
    fresh = [] if adb("shell", "pidof", PKG) else ["-S", "--activity-clear-task"]
    adb("shell", "am", "start", *fresh, "-n", f"{PKG}/com.tumr.mate.poc.MainActivity")
    end = time.time() + 20
    while True:
        try:
            return ask({"cmd": "hello"})
        except (OSError, ValueError):
            if time.time() > end:
                raise
            time.sleep(0.2)


def detect(folder):
    has = lambda *p: os.path.exists(os.path.join(folder, *p))
    if has("pubspec.yaml"):
        return "flutter"
    if has("package.json"):
        deps = json.load(open(os.path.join(folder, "package.json"), encoding="utf-8")).get("dependencies", {})
        return "expo" if "expo" in deps else "react-native" if "react-native" in deps else "web"
    if has("gradlew.bat"):
        return "android"
    raise SystemExit("no supported project in " + folder)


class Limits:
    """Watches Android's log while a project is open. The system itself says which screen, service or
    provider it did not find, also when the app hides the error. Each limit is told once."""

    def __init__(self, mine=lambda line: False):
        rules = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mate_rules.json"), encoding="utf-8"))
        self.texts = {k: v["text"] for k, v in rules["features"].items()}
        self.signs = [(re.compile(p.replace("MATE", re.escape(PKG))), k) for p, k in rules["signs"]]
        self.found, self.times, self.mine, self.pids = {}, {}, mine, {}
        self.p = subprocess.Popen([ADB, "-s", SERIAL, "logcat", "-v", "brief", "-T", "1"], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8", errors="replace")
        self.choice = None
        threading.Thread(target=self.watch, daemon=True).start()

    def watch(self):
        for line in self.p.stdout:
            if m := re.search(r"MateLink.*: choice (full|stay)", line):
                self.choice = m.group(1)
            if self.mine(line) or not self.about_mate(line):
                continue
            for pattern, key in self.signs:
                if (m := pattern.search(line)) and key not in self.found:
                    what = (m.group(1) if m.groups() else "WorkManager or Firebase").rstrip("}").rsplit(".", 1)[-1]
                    self.found[key] = what
                    threading.Thread(target=self.tell, args=(key, what), daemon=True).start()

    def about_mate(self, line):
        """Other apps have the same troubles: Play services looks for providers too."""
        if PKG in line or "GrantPermissionsViewModel" in line:
            return True
        m = re.match(r"\w/.*?\(\s*(\d+)\)", line)
        if not m:
            return False
        if m.group(1) not in self.pids:
            self.pids[m.group(1)] = adb("shell", f"cat /proc/{m.group(1)}/cmdline").startswith(PKG)
        return self.pids[m.group(1)]

    def tell(self, key, what):
        text = self.texts[key].format(what=what) + ". The development build (Full) can do it."
        time.sleep(1.5)  # a limit in the first screen ends the project: let that happen first
        try:
            if not any(":" in p for p in adb("shell", "ps", "-A", "-o", "NAME").split() if p.startswith(PKG)):
                adb("shell", "am", "start", "-n", f"{PKG}/com.tumr.mate.poc.MainActivity")  # the project is gone: Mate shows the card
                time.sleep(1)
            ask({"cmd": "limit", "text": text})
            self.times[key] = time.time()
        except (OSError, ValueError, Refused):
            pass

    def stop(self):
        self.p.kill()


def app_name(folder):
    """The name a React Native project registers: from app.json, else from index.js."""
    if os.path.exists(os.path.join(folder, "app.json")):
        return json.load(open(os.path.join(folder, "app.json"), encoding="utf-8"))["name"]
    for f in ("index.js", "index.ts", "index.tsx"):
        if os.path.exists(os.path.join(folder, f)):
            m = re.search(r"registerComponent\(\s*['\"]([^'\"]+)", open(os.path.join(folder, f), encoding="utf-8").read())
            if m:
                return m.group(1)
            m = re.search(r"from ['\"]\./package\.json['\"]|require\(['\"]\./package\.json", open(os.path.join(folder, f), encoding="utf-8").read())
            if m:
                return json.load(open(os.path.join(folder, "package.json"), encoding="utf-8"))["name"]
    return "main"


class Failed(Exception):
    """A build of the project failed; carries its first error lines."""


class Run:
    def __init__(self, folder, say=print):
        self.folder, self.say, self.t0 = os.path.abspath(folder), say, time.time()
        self.kind = detect(self.folder)
        self.id = re.sub(r"[^a-z0-9]+", "-", os.path.basename(self.folder).lower())[:40] + "-" + hashlib.sha256(self.folder.lower().encode()).hexdigest()[:6]
        self.children, self.port, self.attached, self.log = [], None, None, []
        self.steps = {}

    def step(self, name):
        self.steps[name] = round(time.time() - self.t0, 1)
        self.say(f"  {self.steps[name]:6.1f} s  {name}")

    def spawn(self, cmd, env, cwd=None):
        p = subprocess.Popen(cmd, cwd=cwd or self.folder, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        self.children.append(p)
        threading.Thread(target=lambda: [self.log.append(l.rstrip()) for l in p.stdout], daemon=True).start()
        return p

    def serve(self, cmd, env):
        """The project's dev server, linked to the phone's localhost."""
        self.port = free_port(self.id)
        self.spawn([c.replace("PORT", str(self.port)) for c in cmd], {**env, "PORT": str(self.port)})
        end = time.time() + 90
        while time.time() < end:
            # some servers ignore PORT and say which one they took (Vite: "Local: http://localhost:5173/"), as TUMR's web adapter reads it
            said = [int(m.group(1)) for l in self.log for m in [re.search(r"Local:.*?https?://(?:localhost|127\.0\.0\.1):(\d+)", re.sub(r"\x1b\[[0-9;]*m", "", l))] if m]
            if said:
                self.port = said[-1]
            try:
                socket.create_connection(("127.0.0.1", self.port), 0.5).close()
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise Failed("the dev server did not start: " + " | ".join(self.log[-5:]))
        adb("reverse", f"tcp:{self.port}", f"tcp:{self.port}")
        self.step("dev server ready")

    def build(self, cmd, env):
        r = subprocess.run(cmd, cwd=self.folder, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
        if r.returncode:
            out = (r.stdout + r.stderr).splitlines()
            raise Failed("\n".join([l for l in out if re.search(r"(^e: |error:|Error:|\.java:\d+)", l)][:3] or out[-5:]))

    def package(self):
        """(what Mate has to know, the file to send)"""
        k, name = self.kind, os.path.basename(self.folder)
        if k in ("expo", "react-native"):
            if not self.port:
                cli = ["node_modules/expo/bin/cli", "start", "--port", "PORT", "--localhost"] if k == "expo" else ["node_modules/react-native/cli.js", "start", "--host", "127.0.0.1", "--port", "PORT", "--no-interactive"]
                self.serve(["node", *cli], ENV)
            component = "main" if k == "expo" else app_name(self.folder)
            return {"framework": "rn", "url": f"localhost:{self.port}", "entry": "index", "component": component, "name": name}, b""
        if k == "web":
            if not self.port:
                dev = json.load(open(os.path.join(self.folder, "package.json"), encoding="utf-8")).get("scripts", {}).get("dev", "")
                # as TUMR's web adapter does: Vite chooses its own port and, on Windows, often only IPv6 (::1)
                extra = ["--", "--port", "PORT", "--strictPort", "--host", "127.0.0.1"] if dev.split(" ")[0] == "vite" else []
                self.serve(["cmd", "/c", "npm", "run", "dev", *extra], ENV)
            return {"framework": "web", "url": f"http://localhost:{self.port}/", "name": name}, b""
        if k == "flutter":
            abi = "android-x64" if "x86_64" in adb("shell", "getprop", "ro.product.cpu.abi") else "android-arm64"
            self.build([FLUTTER, "--suppress-analytics", "build", "bundle", "--debug", "--target-platform", abi], FLUTTER_ENV)
            self.step("Dart built")
            root, buf = os.path.join(self.folder, "build", "flutter_assets"), io.BytesIO()
            with zipfile.ZipFile(buf, "w", zipfile.ZIP_STORED) as z:
                for d, _, files in os.walk(root):
                    for f in files:
                        if f not in ("vm_snapshot_data", "isolate_snapshot_data"):
                            z.write(os.path.join(d, f), os.path.relpath(os.path.join(d, f), root).replace("\\", "/"))
            self.kernel = os.path.join(root, "kernel_blob.bin")
            return {"framework": "dart", "entry": self.id, "component": name, "name": name}, buf.getvalue()
        self.build([os.path.join(self.folder, "gradlew.bat"), ":app:assembleDebug", "--console=plain"], ENV)
        self.step("app built")
        return {"framework": "apk", "entry": self.id, "component": name, "name": name}, open(os.path.join(self.folder, "app", "build", "outputs", "apk", "debug", "app-debug.apk"), "rb").read()

    def open(self):
        project, data = self.package()
        mate = hello()
        if self.kind == "flutter" and open(self.kernel, "rb").read(18)[8:].decode() != mate["flutter"]:
            raise Refused("Full only: built with another Flutter version than Mate has")
        ask({"cmd": "open", "token": mate["token"], "project": {"id": self.id, **project}, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}, data)
        self.step(f"opened in Mate ({len(data) / 1e6:.1f} MB sent)")

    def attach(self):
        """Flutter's own hot reload, on the project inside Mate."""
        p = self.spawn([FLUTTER, "--suppress-analytics", "attach", "--machine", "-d", SERIAL, "--app-id", PKG], FLUTTER_ENV)
        m = self.event(lambda m: m.get("event") == "app.started", 120)
        if not m:
            raise Failed("flutter attach: " + " | ".join(self.log[-5:]))
        self.attached = (p, m["params"]["appId"], 0)
        self.step("live changes ready")

    def event(self, test, seconds):
        end = time.time() + seconds
        while time.time() < end:
            for l in list(self.log):
                if l.startswith("[{") and test(m := json.loads(l)[0]):
                    return m
            time.sleep(0.1)

    def changed(self):
        """Called after a saved file. React Native and Expo need nothing: their dev server tells the app."""
        if self.kind == "web":
            ask({"cmd": "reload"})
        elif self.kind == "flutter":
            p, app, n = self.attached
            self.attached = (p, app, n + 1)
            p.stdin.write(json.dumps([{"id": n, "method": "app.restart", "params": {"appId": app, "fullRestart": False}}]) + "\n")
            p.stdin.flush()
            m = self.event(lambda m: m.get("id") == n, 60) or {}
            if m.get("error") or (m.get("result") or {}).get("code"):
                raise Failed(str(m.get("error") or m["result"])[:300] + " " + " | ".join(l for l in self.log if "rror" in l and ".dart" in l)[-400:])
        elif self.kind == "android":
            self.open()

    def stop(self):
        try:
            ask({"cmd": "close"})
        except (OSError, ValueError, Refused):
            pass
        for p in self.children:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
        if self.port:
            adb("reverse", "--remove", f"tcp:{self.port}")


AAPT = UMR + r"\android-sdk\build-tools\36.0.0\aapt2.exe"
MATE_APK = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "host", "app", "build", "outputs", "apk", "debug", "app-debug.apk")


def manifest(apk):
    """Parts and permissions of a built app, as Android will see them."""
    out = subprocess.run([AAPT, "dump", "xmltree", "--file", "AndroidManifest.xml", apk], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    found, tag = {}, None
    for line in out.splitlines():
        if m := re.match(r"\s*E: ([\w-]+)", line):
            tag = m.group(1)
        elif tag and (m := re.search(r'android:name\(.*?\)="([^"]+)"', line)):
            found.setdefault(tag, []).append(m.group(1))
            tag = None
    package = re.search(r'package="([^"]+)"', out).group(1)
    return package, found


def limits(apk):
    """What Preview cannot give this app (a first, small version of the check of POC-14).
    Parts that libraries add by themselves (androidx, tooling) are not the developer's features."""
    package, m = manifest(apk)
    own = lambda tag: [n.rsplit(".", 1)[-1] for n in m.get(tag, []) if not n.startswith(("androidx.", "com.google.android.", "com.facebook."))]
    text = []
    if len(a := own("activity")) > 1:
        text.append("more screens as Android activities: " + ", ".join(a[1:]))
    for tag, what in (("service", "background services"), ("receiver", "events and reminders"), ("provider", "content providers")):
        if n := own(tag):
            text.append(f"{what}: {', '.join(n)}")
    mate = set(manifest(MATE_APK)[1].get("uses-permission", []))
    if p := [x.rsplit(".", 1)[-1] for x in m.get("uses-permission", []) if x not in mate and not x.startswith(package)]:
        text.append("permissions Mate does not have: " + ", ".join(p))
    return text


def sources(folder):
    skip = {"node_modules", "build", ".gradle", ".dart_tool", ".expo", ".cxx", ".git", ".kotlin"}
    for d, dirs, files in os.walk(folder):
        dirs[:] = [x for x in dirs if x not in skip]
        for f in files:
            if f.endswith((".kt", ".java", ".xml", ".kts", ".dart", ".js", ".ts", ".tsx", ".css", ".html")):
                p = os.path.join(d, f)
                yield p, os.stat(p).st_mtime_ns


if __name__ == "__main__":
    run = Run(sys.argv[1])
    print(run.kind, run.folder)
    try:
        run.open()
        if run.kind == "flutter":
            run.attach()
        before = dict(sources(run.folder))
        while True:
            time.sleep(0.4)
            now = dict(sources(run.folder))
            if now != before:
                before = now
                try:
                    run.changed()
                    print("  change passed on")
                except Failed as e:
                    print("  not built:", e)
    except (Failed, Refused) as e:
        print("STOPPED:", e)
    except KeyboardInterrupt:
        pass
    finally:
        run.stop()
