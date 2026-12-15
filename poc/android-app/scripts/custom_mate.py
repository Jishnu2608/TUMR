"""POC-17: a custom Mate with the native parts of projects added (plan §14.6, TMW-05).

usage: python poc/android-app/scripts/custom_mate.py <project folder> [...]

Lists what the projects need with the tools of the frameworks themselves (Expo's linker for React
Native, Flutter's own plugin list), then writes what React Native's and Flutter's Gradle plugins
would write in an app of their own: the list of packages and plugins, and the C++ registration of
React Native modules. The host is then built with `-PmateCustom=<this folder>/host/build/mate-custom`
and becomes a second app, `com.tumr.mate.poc.custom`, next to the standard one.
"""
import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(ROOT, "host", "build", "mate-custom")
LINKER = os.path.join(ROOT, "node_modules", "expo-modules-autolinking", "bin", "expo-modules-autolinking.js")


def react_native(folder):
    out = subprocess.run(["node", LINKER, "react-native-config", "--platform", "android", "--json"], cwd=folder, capture_output=True, text=True, encoding="utf-8")
    deps = json.loads(out.stdout)["dependencies"]
    return [{"name": n, "root": d["root"], **d["platforms"]["android"]} for n, d in deps.items() if d["platforms"].get("android")]


def flutter(folder):
    """Flutter writes its own plugin list only into projects with an Android folder; so read the
    packages the project resolved (pubspec.lock), as the check of POC-14 does."""
    if not os.path.exists(os.path.join(folder, "pubspec.lock")):
        return []
    import re
    from mate_check import packages
    found = []
    for name, home in packages(folder, ""):
        pub = open(os.path.join(home, "pubspec.yaml"), encoding="utf-8").read() if os.path.exists(os.path.join(home, "pubspec.yaml")) else ""
        android = re.search(r"(?ms)^flutter:.*?^\s+plugin:.*?^\s+android:\s*\n((?:\s{8,}.*\n)+)", pub)
        if not android or not os.path.isdir(os.path.join(home, "android")):
            continue
        package, cls = re.search(r"package:\s*(\S+)", android.group(1)), re.search(r"pluginClass:\s*(\S+)", android.group(1))
        found.append({"name": name, "dir": os.path.join(home, "android"), "cls": f"{package.group(1)}.{cls.group(1)}" if package and cls else None})
    return found


SHORT = os.environ.get("MATE_SHORT", r"D:\UMR\tmp\mc")


def short(path, n):
    """Windows allows 260 characters per path by default, and the C++ build of a module deep in a
    project goes over it. A link with a short name in TUMR's temporary folder points to the module."""
    link = os.path.join(SHORT, str(n))
    if os.path.lexists(link):
        os.rmdir(link)  # a junction: removes the link only, never the files it points to
    os.makedirs(SHORT, exist_ok=True)
    subprocess.run(["cmd", "/c", "mklink", "/J", link, path], check=True, capture_output=True)
    return link


def main(folders):
    rn = [m for f in folders for m in react_native(f) if not os.path.exists(os.path.join(f, "pubspec.yaml"))]
    fl = [p for f in folders for p in flutter(f)]
    for n, m in enumerate(rn):
        link = short(m["root"], f"r{n}")
        for k in ("sourceDir", "cmakeListsPath"):
            if m.get(k):
                m[k] = m[k].replace("\\", "/").replace(m["root"].replace("\\", "/"), link.replace("\\", "/"))
    for n, p in enumerate(fl):
        p["dir"] = os.path.join(short(os.path.dirname(p["dir"]), f"f{n}"), "android")
    os.makedirs(os.path.join(OUT, "jni"), exist_ok=True)
    kt = os.path.join(OUT, "kotlin", "com", "tumr", "mate", "poc")
    os.makedirs(kt, exist_ok=True)
    json.dump({"react_native": [{"name": m["name"], "dir": m["sourceDir"]} for m in rn], "flutter": [{"name": p["name"], "dir": p["dir"]} for p in fl]},
              open(os.path.join(OUT, "projects.json"), "w", encoding="utf-8"), indent=1)

    # what React Native's Gradle plugin writes: C++ registration of modules and their components
    with_lib = [m for m in rn if m.get("libraryName")]
    cmake = ["set(AUTOLINKED_LIBRARIES)"]
    for m in with_lib:
        path = (m.get("cmakeListsPath") or "").replace("CMakeLists.txt", "")
        # short build folder: the same 260 characters
        cmake += [f'add_subdirectory("{path}" m{len(cmake)})', f'list(APPEND AUTOLINKED_LIBRARIES react_codegen_{m["libraryName"]})']
    open(os.path.join(OUT, "jni", "Android-autolinking.cmake"), "w", encoding="utf-8", newline="\n").write("\n".join(cmake) + "\n")
    inc = "\n".join(f'#include <{m["libraryName"]}.h>' + "".join(f'\n#include <react/renderer/components/{m["libraryName"]}/ComponentDescriptors.h>' for _ in m["componentDescriptors"][:1]) for m in with_lib)
    providers = "\n".join(f'  if (auto module = {m["libraryName"]}_ModuleProvider(moduleName, params)) return module;' for m in with_lib)
    components = "\n".join(f"  providerRegistry->add(concreteComponentDescriptorProvider<{c}>());" for m in with_lib for c in m["componentDescriptors"])
    open(os.path.join(OUT, "jni", "autolinking.h"), "w", encoding="utf-8", newline="\n").write("""#pragma once
#include <ReactCommon/CallInvoker.h>
#include <ReactCommon/JavaTurboModule.h>
#include <ReactCommon/TurboModule.h>
#include <jsi/jsi.h>
#include <react/renderer/componentregistry/ComponentDescriptorProviderRegistry.h>

namespace facebook::react {
std::shared_ptr<TurboModule> autolinking_ModuleProvider(const std::string moduleName, const JavaTurboModule::InitParams &params);
void autolinking_registerProviders(std::shared_ptr<ComponentDescriptorProviderRegistry const> providerRegistry);
}
""")
    open(os.path.join(OUT, "jni", "autolinking.cpp"), "w", encoding="utf-8", newline="\n").write(f"""// written by custom_mate.py, as React Native's Gradle plugin would
#include "autolinking.h"
{inc}

namespace facebook::react {{
std::shared_ptr<TurboModule> autolinking_ModuleProvider(const std::string moduleName, const JavaTurboModule::InitParams &params) {{
{providers}
  return nullptr;
}}

void autolinking_registerProviders(std::shared_ptr<ComponentDescriptorProviderRegistry const> providerRegistry) {{
{components}
}}
}}
""")
    imports = "\n".join(m["packageImportPath"].rstrip(";") for m in rn)
    packages = ", ".join(m["packageInstance"].removeprefix("new ") for m in rn)
    plugins = ", ".join(f'{p["cls"]}()' for p in fl if p["cls"])
    open(os.path.join(kt, "CustomParts.kt"), "w", encoding="utf-8", newline="\n").write(f"""package com.tumr.mate.poc

{imports}
import com.facebook.react.ReactPackage
import io.flutter.embedding.engine.plugins.FlutterPlugin

/** Written by custom_mate.py: the native parts this custom Mate contains on top of the standard ones. */
object CustomParts {{
  val reactPackages: List<ReactPackage> get() = listOf({packages})

  fun flutterPlugins(): List<FlutterPlugin> = listOf({plugins})

  val names = listOf({", ".join(json.dumps(x["name"]) for x in rn + fl)})
}}
""")
    print("React Native modules:", [m["name"] for m in rn] or "none")
    print("Flutter plugins:", [p["name"] for p in fl] or "none")
    print("written to", OUT)


if __name__ == "__main__":
    main([os.path.abspath(f) for f in sys.argv[1:]])
