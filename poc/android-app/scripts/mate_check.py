"""POC-14: what will not work in Preview? Reads the project's files; builds and runs nothing.

usage: python poc/android-app/scripts/mate_check.py <project folder> [--json]

Answers: Ready, Limited, Needs a custom Mate, Full only. Rules and texts: mate_rules.json.
"Ready" means that nothing was found, not that nothing can be missing.
"""
import functools, json, os, re, subprocess, sys, time
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RULES = json.load(open(os.path.join(HERE, "mate_rules.json"), encoding="utf-8"))
HOST = os.path.join(ROOT, "host", "app", "src", "main")
A = "{http://schemas.android.com/apk/res/android}"
PUB = os.environ.get("PUB_CACHE", r"D:\UMR\cache\pub")
SKIP = {"node_modules", "build", ".gradle", ".dart_tool", ".expo", ".git", ".cxx", ".kotlin", "ios", "test", "androidTest", "__tests__"}


def read(*path):
    try:
        return open(os.path.join(*path), encoding="utf-8", errors="replace").read()
    except OSError:
        return ""


@functools.cache
def mate():
    """What this Mate build contains. TUMR would keep this next to the Mate it installed."""
    modules = json.loads(read(HOST, "assets", "native-modules.json"))
    permissions = {e.get(A + "name") for e in ET.parse(os.path.join(HOST, "AndroidManifest.xml")).getroot().iter("uses-permission")}
    return {"react-native": modules.pop("react-native"), "modules": modules, "flutter": "3.50.0", "permissions": permissions}


def version(v):
    """The first version named in a range such as ~58.1.0 or >=1.2, as numbers."""
    m = re.search(r"(\d+)(?:\.(\d+))?(?:\.(\d+))?", v or "")
    return tuple(int(x or 0) for x in m.groups()) if m else None


def fits(needed, has):
    """MATE-019: same main version and not older; below 1.0 the second number counts as the main one."""
    n, h = version(needed), version(has)
    if not n or not h:
        return True
    return n[0] == h[0] and (n[:2] == h[:2] and h >= n if n[0] == 0 else h >= n)


def allows(constraint, has):
    """A Dart or npm style range: '>=3.0.0 <4.0.0', '^3.1.0', '3.50.0'."""
    h = version(has)
    for op, v in re.findall(r"(>=|<=|>|<|\^|~)?\s*(\d+(?:\.\d+){0,2})", constraint):
        v = version(v)
        upper = (v[0] + 1, 0, 0) if v[0] else (0, v[1] + 1, 0)
        ok = {">=": h >= v, "<=": h <= v, ">": h > v, "<": h < v, "^": v <= h < upper, "~": v <= h and h[:2] == v[:2], "": h == v}[op]
        if not ok:
            return False
    return True


class Report:
    def __init__(self, folder):
        self.folder, self.found = os.path.abspath(folder), {}

    def add(self, key, what, file):
        f = self.found.setdefault(key, {"what": [], "file": os.path.relpath(file, self.folder).replace("\\", "/")})
        if what not in f["what"]:
            f["what"].append(what)

    def result(self):
        reasons = [{"key": k, "route": RULES["features"][k]["route"], "proven": RULES["features"][k]["proven"], "what": f["what"],
                    "text": RULES["features"][k]["text"].format(what=", ".join(f["what"])), "file": f["file"]} for k, f in self.found.items()]
        routes = {r["route"] for r in reasons}
        answer = "Full only" if routes & {"full", "none"} else "Not known yet" if "unknown" in routes else "Needs a custom Mate" if "custom" in routes else "Limited" if routes else "Ready"
        return {"answer": answer, "reasons": reasons}


def sources(folder, ends):
    for d, dirs, files in os.walk(folder):
        dirs[:] = [x for x in dirs if x not in SKIP]
        for f in files:
            if f.endswith(ends):
                yield os.path.join(d, f)


def android(r, app, hosted):
    """The app's own Android part. `hosted`: Kotlin and Java, whose code runs in Preview. For React Native, Expo and
    Flutter the Android part stays outside: only what the developer added to it matters."""
    path = os.path.join(app, "src", "main", "AndroidManifest.xml")
    if os.path.exists(path):
        root = ET.parse(path).getroot()
        name = lambda e: (e.get(A + "name") or "").rsplit(".", 1)[-1].rsplit("$", 1)[-1]
        launcher = None
        for e in [*root.iter("activity"), *root.iter("activity-alias")]:
            if any(c.get(A + "name") == "android.intent.category.LAUNCHER" for c in e.iter("category")):
                launcher = name(e)
            elif hosted:
                r.add("activities", name(e), path)
            for d in e.iter("data"):
                if d.get(A + "scheme"):
                    r.add("links", d.get(A + "scheme") + "://", path)
        for tag, key in (("service", "services"), ("receiver", "receivers"), ("provider", "providers")):
            for e in root.iter(tag):
                r.add(key, name(e), path)
        for e in root.iter("uses-permission"):
            p = e.get(A + "name")
            if p and p not in mate()["permissions"] and not (key_for_service(p) and "services" in r.found):
                r.add("permissions", p.rsplit(".", 1)[-1], path)
        application = root.find("application")
        for e in application.findall("meta-data") if application is not None else []:
            if not re.match(r"(flutterEmbedding|io\.flutter|expo\.modules|com\.facebook)", e.get(A + "name") or ""):
                r.add("manifest-values", e.get(A + "name"), path)
        if hosted and launcher:
            for f in sources(os.path.join(app, "src", "main"), (launcher + ".kt", launcher + ".java")):
                # opens another activity and ends itself: a start screen, not a feature
                if re.search(r"startActivity\(", read(f)) and re.search(r"\bfinish\(\)", read(f)):
                    r.found.pop("activities", None)
                    r.add("start", launcher, f)
    if not hosted:
        for f in sources(os.path.join(app, "src", "main"), (".kt", ".java", ".cpp")):
            base = os.path.basename(f)
            if base == "GeneratedPluginRegistrant.java":  # written by Flutter, not by the developer
                continue
            code = re.sub(r"(?s)/\*.*?\*/|//[^\n]*", "", read(f))  # templates carry examples in comments
            if not re.match(r"Main(Activity|Application)\.", base) or re.search(r"MethodChannel|EventChannel|addPackage|\badd\(\s*(?!PackageList)\w+Package\(", code):
                r.add("own-native", base, f)
    for g in ("build.gradle.kts", "build.gradle"):
        text = libraries(app, read(app, g))
        for dep, key in RULES["dependencies"].items():
            if dep in text:
                r.add(key, dep, os.path.join(app, g))


def libraries(app, text):
    """The build file, with names from the version catalog (`libs.androidx.work.runtime`) written out."""
    for up in (app, os.path.dirname(app)):
        for alias, module in re.findall(r'(?m)^([\w.-]+)\s*=\s*\{[^}]*?module\s*=\s*"([^"]+)"', read(up, "gradle", "libs.versions.toml")) + [
                (a, f"{g}:{n}") for a, g, n in re.findall(r'(?m)^([\w.-]+)\s*=\s*\{[^}]*?group\s*=\s*"([^"]+)"[^}]*?name\s*=\s*"([^"]+)"', read(up, "gradle", "libs.versions.toml"))]:
            if re.search(r"libs\." + re.sub(r"[-_.]", r"[.]", alias) + r"(?![\w.])", text):
                text += f"\n{module}"
    return text


def installed(folder, name):
    """Where Node.js would find the package: node_modules here or in a folder above."""
    here = os.path.abspath(folder)
    while True:
        if os.path.exists(os.path.join(here, "node_modules", name, "package.json")):
            return os.path.join(here, "node_modules", name)
        up = os.path.dirname(here)
        if up == here:
            return None
        here = up


def app_modules(folder):
    """POC-18: the app modules of a Gradle project, from its settings (Google's Java samples call theirs
    `Application`, not `app`). A module counts if its build file applies the Android app plugin."""
    if os.path.exists(os.path.join(folder, "src", "main")):
        return [folder]
    settings = read(folder, "settings.gradle") + read(folder, "settings.gradle.kts")
    names = [n.strip(":").replace(":", os.sep) for n in re.findall(r"""['"](:[\w:.-]+)['"]""", settings)] or ["app"]
    apps = [os.path.join(folder, n) for n in names
            if re.search(r"com\.android\.application|android\.application|alias\(libs\.plugins\.android\.app", read(folder, n, "build.gradle") + read(folder, n, "build.gradle.kts"))]
    return apps or [os.path.join(folder, "app")]


def key_for_service(permission):
    return ".FOREGROUND_SERVICE" in permission


def javascript(r, package, expo):
    file, deps = os.path.join(r.folder, "package.json"), package.get("dependencies", {})
    if not fits(deps["react-native"], mate()["react-native"]) or version(deps["react-native"])[:2] != version(mate()["react-native"])[:2]:
        r.add("engine-version", f"React Native {deps['react-native']}, Mate has {mate()['react-native']}", file)
    if expo and version(deps["expo"])[0] != version(mate()["modules"]["expo"])[0]:
        r.add("engine-version", f"Expo {deps['expo']}, Mate has {mate()['modules']['expo']}", file)
    missing = [d for d in deps if not installed(r.folder, d)]
    if missing:
        r.add("packages-missing", f"{len(missing)} of {len(deps)}, for example {missing[0]}", file)
        return
    native = {}
    if not expo:  # POC-18: React Native's own linker list also has libraries named in react-native.config.js
        tool = os.path.join(ROOT, "node_modules", "expo-modules-autolinking", "bin", "expo-modules-autolinking.js")
        out = subprocess.run(["node", tool, "react-native-config", "--platform", "android", "--json"], cwd=r.folder, capture_output=True, text=True, encoding="utf-8").stdout
        for n, d in (json.loads(out or "{}").get("dependencies") or {}).items():
            if d.get("platforms", {}).get("android"):
                native[n] = json.loads(read(d["root"], "package.json") or "{}").get("version", "?")
    if expo:
        tool = os.path.join(ROOT, "node_modules", "expo-modules-autolinking", "bin", "expo-modules-autolinking.js")
        out = subprocess.run(["node", tool, "resolve", "--platform", "android", "--json"], cwd=r.folder, capture_output=True, text=True, encoding="utf-8").stdout
        native = {m["packageName"]: m["packageVersion"] for m in json.loads(out)["modules"]}
    for d in deps:  # React Native links only what package.json names
        home = installed(r.folder, d)
        if d not in native and d not in ("react-native", "expo") and home and any(os.path.exists(os.path.join(home, "android", g)) for g in ("build.gradle", "build.gradle.kts")):
            native[d] = json.loads(read(home, "package.json"))["version"]
    for d, v in native.items():
        if d in RULES["parts_of_a_whole_app"]:
            continue
        if d not in mate()["modules"]:
            r.add("module-missing", f"{d} {v}", file)
        elif not fits(v, mate()["modules"][d]):
            r.add("module-version", f"{d} {v}, Mate has {mate()['modules'][d]}", file)
    for d in deps:
        if d in RULES["dependencies"]:
            r.add(RULES["dependencies"][d], d, file)
    config = json.loads(read(r.folder, "app.json") or "{}").get("expo", {})
    if config.get("scheme"):
        r.add("links", f"{config['scheme']}://", os.path.join(r.folder, "app.json"))
    for p in config.get("android", {}).get("permissions", []):
        if (p if "." in p else "android.permission." + p) not in mate()["permissions"]:
            r.add("permissions", p, os.path.join(r.folder, "app.json"))
    # Expo writes the scheme of app.json into the Android folder itself; do not report that folder twice
    if not expo:
        android(r, os.path.join(r.folder, "android", "app"), hosted=False)


def flutter(r):
    file = os.path.join(r.folder, "pubspec.yaml")
    text = read(file)
    environment = re.search(r"(?ms)^environment:\n(.*?)^\S", text + "\nx")
    wanted = re.search(r"^\s+flutter:\s*(.+)$", environment.group(1), re.M) if environment else None
    pinned = re.search(r'"flutter(?:SdkVersion)?"\s*:\s*"([\d.]+)"', read(r.folder, ".fvmrc"))
    if pinned and pinned.group(1) != mate()["flutter"]:
        r.add("engine-version", f"Flutter {pinned.group(1)}, Mate has {mate()['flutter']}", os.path.join(r.folder, ".fvmrc"))
    elif wanted and not allows(wanted.group(1), mate()["flutter"]):
        r.add("engine-version", f"Flutter {wanted.group(1).strip()}, Mate has {mate()['flutter']}", file)
    if not os.path.exists(os.path.join(r.folder, "pubspec.lock")):
        r.add("packages-missing", "no pubspec.lock", file)
    for name, body in packages(r.folder, text):
        plugin = read(body, "pubspec.yaml")
        if re.search(r"(?ms)^flutter:.*?^\s+plugin:.*?^\s+android:.*?(pluginClass|ffiPlugin|dartPluginClass)", plugin):
            r.add("module-missing", name, file)
        if name in RULES["dependencies"]:
            r.add(RULES["dependencies"][name], name, file)
    android(r, os.path.join(r.folder, "android", "app"), hosted=False)


def packages(folder, pubspec):
    """(name, folder) of every package: from pubspec.lock if there is one, else the direct ones with a path."""
    lock = read(folder, "pubspec.lock")
    if lock:
        for name, body in re.findall(r"(?m)^  (\w+):\n((?:    .*\n)+)", lock):
            p, v = re.search(r'path: "?([^"\n]+)"?', body), re.search(r'version: "([^"]+)"', body)
            if "source: hosted" in body:
                yield name, os.path.join(PUB, "hosted", "pub.dev", f"{name}-{v.group(1)}")
            elif "source: path" in body:
                yield name, p.group(1) if os.path.isabs(p.group(1)) else os.path.join(folder, p.group(1))
    else:
        for name, p in re.findall(r"(?m)^  (\w+):\n\s+path:\s*(\S+)", pubspec):
            yield name, os.path.join(folder, p)


def web(r):
    for f in sources(r.folder, (".js", ".ts", ".tsx", ".jsx", ".html", ".vue", ".svelte")):
        for pattern, key in RULES["web"].items():
            if m := re.search(pattern, read(f)):
                r.add(key, m.group(0), f)


def check(folder):
    r, t0 = Report(folder), time.time()
    package = json.loads(read(folder, "package.json") or "{}")
    deps = package.get("dependencies", {})
    if os.path.exists(os.path.join(folder, "pubspec.yaml")):
        kind = "flutter"
        flutter(r)
    elif "react-native" in deps or ("react-native" in package.get("devDependencies", {}) and os.path.isdir(os.path.join(folder, "android"))):
        # POC-18: a library with its example app names React Native only among its development tools
        kind = "expo" if "expo" in deps else "react-native"
        javascript(r, {**package, "dependencies": {**package.get("devDependencies", {}), **deps}}, kind == "expo")
    elif package:
        kind = "web"
        web(r)
    else:
        kind = "android"
        for module in app_modules(folder):
            android(r, module, hosted=True)
    return {"project": os.path.basename(r.folder), "kind": kind, **r.result(), "seconds": round(time.time() - t0, 2)}


if __name__ == "__main__":
    out = check(sys.argv[1])
    if "--json" in sys.argv:
        print(json.dumps(out, indent=1))
    else:
        print(f"{out['project']} ({out['kind']}): {out['answer']}")
        for x in out["reasons"]:
            print(f"  - {x['text']}{'' if x['proven'] else ' (not tested yet)'}  [{x['file']}]")
