//! RES-003: reads the version constraints a project declares. Read-only.
//!
//! | File | What is read |
//! |---|---|
//! | `gradle/wrapper/gradle-wrapper.properties` | Gradle version (`distributionUrl`) |
//! | `gradle/libs.versions.toml`, `settings.gradle(.kts)`, `build.gradle(.kts)` | AGP version |
//! | `app/build.gradle(.kts)`, else the module applying `com.android.application` (TB-35) | `compileSdk`, `minSdk`, `targetSdk`, `ndkVersion`, `CMake` use/version |
//! | `pubspec.yaml`, `.fvmrc` | Flutter / Dart constraints |
//! | `package.json` | `react-native`, `expo` versions, `engines.node` |
//! | `.nvmrc`, `.node-version` | Node version |
//! | lockfiles | package manager |
//!
//! Flutter and React Native keep their Android build in `android/`; it is read the same way as a
//! native project. Values that are computed in build scripts (e.g. `flutter.compileSdkVersion`)
//! cannot be read statically and are reported as unknown.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Kind of project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Framework {
    AndroidNative,
    Flutter,
    ReactNative,
    /// Expo project without native folders (runs in Expo Go or needs a dev build).
    Expo,
    /// WEB-MOBILE-01: a web app (plain HTML/JS, Vite, Next.js, ...) shown in the device's Chrome.
    Web,
    Unknown,
}

/// Facts read from the Android (Gradle) part of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidFacts {
    /// Folder holding the Gradle build (`.` for native, `android` for Flutter/RN).
    pub dir: String,
    pub gradle: Option<String>,
    pub agp: Option<String>,
    pub compile_sdk: Option<String>,
    pub min_sdk: Option<String>,
    pub target_sdk: Option<String>,
    pub ndk_version: Option<String>,
    pub uses_cmake: bool,
    pub cmake_version: Option<String>,
    /// `buildToolsVersion` from the app build script or the root `ext` block (React Native
    /// declares it there, RES-009), so the plan knows it before `node_modules` exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_tools: Option<String>,
}

/// Everything the resolver needs from a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFacts {
    pub root: String,
    pub framework: Framework,
    pub android: Option<AndroidFacts>,
    /// pubspec `environment.flutter`.
    pub flutter_constraint: Option<String>,
    /// pubspec `environment.sdk` (Dart).
    pub dart_constraint: Option<String>,
    /// Exact Flutter version pinned by `.fvmrc`.
    pub flutter_pinned: Option<String>,
    pub react_native: Option<String>,
    pub expo: Option<String>,
    /// `engines.node` or `.nvmrc` / `.node-version`.
    pub node_constraint: Option<String>,
    pub package_manager: Option<String>,
    /// Notes about values that could not be read.
    pub notes: Vec<String>,
}

/// CRT-A: the facts of a project that does not exist yet (TUMR Create plans its tools before the
/// folder is made). Versions are unknown, so the resolver uses the Knowledge Pack's defaults.
#[must_use]
pub fn new_project_facts(framework: Framework, root: &str) -> ProjectFacts {
    let android = |dir: &str| AndroidFacts {
        dir: dir.into(),
        gradle: None,
        agp: None,
        compile_sdk: None,
        min_sdk: None,
        target_sdk: None,
        ndk_version: None,
        uses_cmake: false,
        cmake_version: None,
        build_tools: None,
    };
    ProjectFacts {
        root: root.into(),
        framework,
        android: match framework {
            Framework::AndroidNative => Some(android(".")),
            Framework::Flutter | Framework::ReactNative => Some(android("android")),
            Framework::Expo | Framework::Web | Framework::Unknown => None,
        },
        flutter_constraint: None,
        dart_constraint: None,
        flutter_pinned: None,
        react_native: None,
        expo: None,
        node_constraint: None,
        package_manager: None,
        notes: vec!["a new project: versions come from the Knowledge Pack's defaults".into()],
    }
}

/// Web frameworks whose dev server the web adapter knows (WEB-MOBILE-01).
pub const WEB_DEPS: &[&str] = &[
    "vite",
    "next",
    "react-scripts",
    "parcel",
    "webpack-dev-server",
    "@angular/cli",
    "@sveltejs/kit",
    "astro",
    "nuxt",
];

/// WEB-MOBILE-01: a web app: a `package.json` with a `dev` / `start` script or a known web
/// framework, or a plain folder with an `index.html` (no Gradle, Flutter or React Native).
#[must_use]
pub fn is_web(root: &Path, package_json: Option<&serde_json::Value>) -> bool {
    if let Some(pj) = package_json {
        let script = |k: &str| {
            pj["scripts"]
                .get(k)
                .is_some_and(serde_json::Value::is_string)
        };
        let dep = |n: &str| {
            ["dependencies", "devDependencies"]
                .iter()
                .any(|s| pj[*s].get(n).is_some())
        };
        return script("dev") || script("start") || WEB_DEPS.iter().any(|d| dep(d));
    }
    root.join("index.html").is_file()
}

/// Reads a project folder.
#[must_use]
pub fn read(root: &Path) -> ProjectFacts {
    let mut notes = Vec::new();
    let pubspec = std::fs::read_to_string(root.join("pubspec.yaml")).ok();
    let package_json: Option<serde_json::Value> =
        std::fs::read_to_string(root.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());

    let dep = |name: &str| -> Option<String> {
        let pj = package_json.as_ref()?;
        ["dependencies", "devDependencies"]
            .iter()
            .find_map(|s| pj.get(*s)?.get(name)?.as_str().map(String::from))
    };
    let react_native = dep("react-native");
    let expo = dep("expo");

    let android_dir = if root.join("android").join("settings.gradle").is_file()
        || root.join("android").join("settings.gradle.kts").is_file()
    {
        Some(root.join("android"))
    } else if root.join("settings.gradle").is_file() || root.join("settings.gradle.kts").is_file() {
        Some(root.to_path_buf())
    } else {
        None
    };

    let framework = if pubspec.as_deref().is_some_and(|p| p.contains("flutter")) {
        Framework::Flutter
    } else if expo.is_some() && android_dir.is_none() {
        Framework::Expo
    } else if react_native.is_some() {
        Framework::ReactNative
    } else if android_dir.is_some() {
        Framework::AndroidNative
    } else if is_web(root, package_json.as_ref()) {
        Framework::Web
    } else {
        Framework::Unknown
    };

    let android = android_dir.map(|d| read_android(root, &d, &mut notes));
    let (flutter_constraint, dart_constraint) = pubspec
        .as_deref()
        .map(parse_pubspec_environment)
        .unwrap_or_default();
    let flutter_pinned = std::fs::read_to_string(root.join(".fvmrc"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("flutter").and_then(|x| x.as_str()).map(String::from));

    let node_constraint = package_json
        .as_ref()
        .and_then(|pj| pj.get("engines")?.get("node")?.as_str().map(String::from))
        .or_else(|| first_line(&root.join(".nvmrc")))
        .or_else(|| first_line(&root.join(".node-version")));

    let package_manager = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
        ("package-lock.json", "npm"),
    ]
    .iter()
    .find(|(f, _)| root.join(f).is_file())
    .map(|(_, pm)| (*pm).to_string())
    .or_else(|| package_json.as_ref().map(|_| "npm".to_string()));

    ProjectFacts {
        root: root.display().to_string(),
        framework,
        android,
        flutter_constraint,
        dart_constraint,
        flutter_pinned,
        react_native,
        expo,
        node_constraint,
        package_manager,
        notes,
    }
}

fn first_line(p: &Path) -> Option<String> {
    std::fs::read_to_string(p)
        .ok()?
        .lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
}

/// How every note of [`agp_missing_note`] starts.
pub(crate) const AGP_UNKNOWN: &str = "Android Gradle Plugin version ";

/// Why the AGP version is unknown. React Native keeps it in its Gradle plugin inside
/// `node_modules`, which does not exist before `npm install` (RES-009).
fn agp_missing_note(root: &Path) -> String {
    // starts with AGP_UNKNOWN: the resolver drops it when the Knowledge Pack knows the version
    let rn_without_modules = std::fs::read_to_string(root.join("package.json"))
        .is_ok_and(|t| t.contains("\"react-native\""))
        && !root.join("node_modules").is_dir();
    if rn_without_modules {
        "Android Gradle Plugin version comes with React Native's Gradle plugin in node_modules: install the JavaScript dependencies (npm install) and plan again to check it".into()
    } else {
        "Android Gradle Plugin version not found in version catalog or build scripts".into()
    }
}

#[allow(clippy::too_many_lines)]
fn read_android(root: &Path, dir: &Path, notes: &mut Vec<String>) -> AndroidFacts {
    let rel = dir.strip_prefix(root).map_or_else(
        |_| ".".into(),
        |p| {
            if p.as_os_str().is_empty() {
                ".".into()
            } else {
                p.display().to_string()
            }
        },
    );
    let gradle = std::fs::read_to_string(
        dir.join("gradle")
            .join("wrapper")
            .join("gradle-wrapper.properties"),
    )
    .ok()
    .and_then(|t| parse_wrapper_version(&t));
    if gradle.is_none() {
        notes.push(
            "no Gradle wrapper version found (gradle/wrapper/gradle-wrapper.properties)".into(),
        );
    }
    let toml = std::fs::read_to_string(dir.join("gradle").join("libs.versions.toml")).ok();
    let build_files: Vec<String> = [
        "settings.gradle.kts",
        "settings.gradle",
        "build.gradle.kts",
        "build.gradle",
    ]
    .iter()
    .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
    .collect();
    // React Native pins AGP in its Gradle plugin (`node_modules/@react-native/gradle-plugin`)
    let rn_catalog = std::fs::read_to_string(
        root.join("node_modules/@react-native/gradle-plugin/gradle/libs.versions.toml"),
    )
    .ok();
    // TB-35: the app module's build file (`app`, else the module applying the application
    // plugin, e.g. Google's samples' `Application`); old projects declare AGP there too
    let app = app_build_file(dir);
    let agp = toml
        .as_deref()
        .and_then(agp_from_version_catalog)
        .or_else(|| build_files.iter().find_map(|t| agp_from_build_script(t)))
        .or_else(|| agp_from_build_script(&app))
        .or_else(|| rn_catalog.as_deref().and_then(agp_from_version_catalog));
    if agp.is_none() {
        notes.push(agp_missing_note(root));
    }

    let catalog = toml.as_deref().unwrap_or("");
    // `rootProject.ext.<name>` (React Native) → the root build script's `ext { <name> = … }`
    let mut ext = build_files.iter().map(|t| ext_values(t)).fold(
        std::collections::HashMap::new(),
        |mut m, e| {
            m.extend(e);
            m
        },
    );
    add_expo_defaults(root, &build_files, toml.as_deref().unwrap_or(""), &mut ext);
    let from_ext = |key: &str| {
        app.contains(&format!("rootProject.ext.{key}"))
            .then(|| ext.get(key).cloned())
            .flatten()
    };
    let level = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| sdk_level(&app, k, catalog))
            .or_else(|| keys.iter().find_map(|k| from_ext(k)))
    };
    let compile_sdk = level(&["compileSdk", "compileSdkVersion"])
        // computed in the app's script, but named for the libraries beside it
        .or_else(|| {
            let named = ext.get("compileSdkVersion")?;
            named
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| named.clone())
        });
    if compile_sdk.is_none() {
        notes.push("compileSdk is computed in the build script (e.g. flutter.compileSdkVersion); resolved later by the build".into());
    }
    let ndk_version = quoted_assignment(&app, "ndkVersion").or_else(|| from_ext("ndkVersion"));
    let build_tools = quoted_assignment(&app, "buildToolsVersion")
        .or_else(|| from_ext("buildToolsVersion"))
        .or_else(|| ext.get("buildToolsVersion").cloned());
    let uses_cmake = app.contains("cmake") && app.contains("externalNativeBuild")
        || dir
            .join("app")
            .join("src")
            .join("main")
            .join("cpp")
            .join("CMakeLists.txt")
            .is_file();
    let cmake_version = cmake_version(&app);
    AndroidFacts {
        dir: rel,
        gradle,
        agp,
        compile_sdk,
        min_sdk: level(&["minSdk", "minSdkVersion"]),
        target_sdk: level(&["targetSdk", "targetSdkVersion"]),
        ndk_version,
        uses_cmake,
        cmake_version,
        build_tools,
    }
}

/// The defaults a Flutter SDK gives `flutter.compileSdkVersion`, `flutter.minSdkVersion`,
/// `flutter.targetSdkVersion` and `flutter.ndkVersion` (read from its `FlutterExtension.kt`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlutterDefaults {
    pub compile_sdk: Option<String>,
    pub min_sdk: Option<String>,
    pub target_sdk: Option<String>,
    pub ndk_version: Option<String>,
}

/// Parses `FlutterExtension.kt` (`val compileSdkVersion: Int = 36`, `val ndkVersion: String = "…"`).
#[must_use]
pub fn parse_flutter_defaults(kotlin: &str) -> FlutterDefaults {
    let val = |name: &str| {
        kotlin.lines().find_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("val ")?.strip_prefix(name)?;
            let v = rest.split_once('=')?.1.trim().trim_matches('"');
            (!v.is_empty()).then(|| v.to_string())
        })
    };
    FlutterDefaults {
        compile_sdk: val("compileSdkVersion"),
        min_sdk: val("minSdkVersion"),
        target_sdk: val("targetSdkVersion"),
        ndk_version: val("ndkVersion"),
    }
}

/// Fills values the app's build script takes from `flutter.*` with the installed Flutter SDK's
/// defaults, so the plan can include them (e.g. the NDK, which the Android build cannot
/// install itself: POC-006 finding 4). Values the project sets itself are kept.
pub fn apply_flutter_defaults(facts: &mut ProjectFacts, root: &Path, flutter_root: &Path) {
    let Some(a) = facts.android.as_mut() else {
        return;
    };
    let ext =
        flutter_root.join("packages/flutter_tools/gradle/src/main/kotlin/FlutterExtension.kt");
    let Ok(kotlin) = std::fs::read_to_string(&ext) else {
        return;
    };
    let d = parse_flutter_defaults(&kotlin);
    let app = ["app/build.gradle.kts", "app/build.gradle"]
        .iter()
        .find_map(|f| std::fs::read_to_string(root.join(&a.dir).join(f)).ok())
        .unwrap_or_default();
    let mut used = Vec::new();
    let mut fill = |slot: &mut Option<String>, value: Option<String>, key: &str| {
        if slot.is_none() && app.contains(&format!("flutter.{key}")) {
            if let Some(v) = value {
                used.push(format!("{key} = {v}"));
                *slot = Some(v);
            }
        }
    };
    fill(&mut a.compile_sdk, d.compile_sdk, "compileSdkVersion");
    fill(&mut a.min_sdk, d.min_sdk, "minSdkVersion");
    fill(&mut a.target_sdk, d.target_sdk, "targetSdkVersion");
    fill(&mut a.ndk_version, d.ndk_version, "ndkVersion");
    if !used.is_empty() {
        facts.notes.push(format!(
            "Flutter SDK defaults used for flutter.* values: {}",
            used.join(", ")
        ));
    }
}

/// `distributionUrl=https\://services.gradle.org/distributions/gradle-9.1.0-bin.zip` → `9.1.0`.
#[must_use]
pub fn parse_wrapper_version(text: &str) -> Option<String> {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("distributionUrl"))?;
    let start = line.find("gradle-")? + "gradle-".len();
    let rest = &line[start..];
    let end = rest.find("-bin.zip").or_else(|| rest.find("-all.zip"))?;
    Some(rest[..end].to_string())
}

/// AGP from a version catalog: the `[plugins]` entry with id `com.android.application`
/// (version or version.ref), or a well-known `[versions]` key.
#[must_use]
pub fn agp_from_version_catalog(toml: &str) -> Option<String> {
    let versions = section(toml, "versions");
    let plugins = section(toml, "plugins");
    for line in plugins.lines() {
        if line.contains("\"com.android.application\"")
            || line.contains("'com.android.application'")
        {
            if let Some(v) = inline_value(line, "version.ref") {
                return key_value(&versions, &v);
            }
            if let Some(v) = inline_value(line, "version") {
                return Some(v);
            }
        }
    }
    [
        "agp",
        "androidGradlePlugin",
        "android-gradle-plugin",
        "androidGradle",
    ]
    .iter()
    .find_map(|k| key_value(&versions, k))
}

/// AGP from a build script: `id("com.android.application") version "9.0.1"` or the
/// TB-35: the build file of the app module: `app/`, else the first sub-folder (by name) whose
/// build file applies the application plugin; empty when there is none.
fn app_build_file(dir: &Path) -> String {
    let read = |d: &Path| {
        ["build.gradle.kts", "build.gradle"]
            .iter()
            .find_map(|f| std::fs::read_to_string(d.join(f)).ok())
    };
    if let Some(t) = read(&dir.join("app")) {
        return t;
    }
    // `project(":app").projectDir = new File(rootDir, "../../android/app")`
    let elsewhere = ["settings.gradle.kts", "settings.gradle"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
        .find_map(|t| {
            let line = t.lines().find(|l| {
                l.contains("project(\":app\").projectDir")
                    || l.contains("project(':app').projectDir")
            })?;
            let place = line.split_once('=')?.1;
            let quote = place.find(['"', '\''])?;
            let rest = &place[quote + 1..];
            Some(rest[..rest.find(['"', '\''])?].to_string())
        });
    if let Some(t) = elsewhere.and_then(|p| read(&dir.join(p))) {
        return t;
    }
    let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    dirs.iter()
        .filter_map(|d| read(d))
        .find(|t| t.contains("com.android.application") || t.contains("android.application"))
        .unwrap_or_default()
}

/// `com.android.tools.build:gradle:8.1.0` classpath.
#[must_use]
pub fn agp_from_build_script(text: &str) -> Option<String> {
    for line in text.lines() {
        if line.contains("com.android.application") && line.contains("version") {
            if let Some(v) = quoted_after(line, "version") {
                return Some(v);
            }
        }
        if let Some(i) = line.find("com.android.tools.build:gradle:") {
            let rest = &line[i + "com.android.tools.build:gradle:".len()..];
            let v: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
                .collect();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// `compileSdk = 37`, `compileSdkVersion 34`, `compileSdk = libs.versions.compileSdk.get().toInt()`.
fn sdk_level(app: &str, key: &str, catalog: &str) -> Option<String> {
    // The key may follow other code on the line: `defaultConfig { minSdk = 24 }`.
    let starts = |line: &str| -> Option<String> {
        let t = line.trim_start();
        if t.starts_with("//") {
            return None;
        }
        let mut from = 0;
        while let Some(i) = t[from..].find(key) {
            let at = from + i;
            let before_ok = at == 0
                || !t.as_bytes()[at - 1].is_ascii_alphanumeric() && t.as_bytes()[at - 1] != b'.';
            if before_ok {
                return Some(t[at + key.len()..].to_string());
            }
            from = at + key.len();
        }
        None
    };
    for line in app.lines() {
        if let Some(rest) = starts(line) {
            let rest = rest.as_str();
            if !rest.starts_with([' ', '=', '(']) {
                continue; // e.g. compileSdkPreview when looking for compileSdk
            }
            let rest = rest.trim_start_matches([' ', '=', '(']).trim();
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !num.is_empty() {
                // TB-34: only a plain number counts; `33 + 1` or `33 * x` is computed, and half
                // of it would plan the wrong SDK part
                let after = rest[num.len()..].trim_start();
                let plain = after.is_empty()
                    || after.starts_with([')', '}', ';'])
                    || after.starts_with("//");
                return plain.then_some(num);
            }
            if let Some(name) = rest.strip_prefix("libs.versions.") {
                let name: String = name
                    .chars()
                    .take_while(|c| {
                        c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_'
                    })
                    .collect();
                let name = name.trim_end_matches(".get").replace('.', "-");
                let versions = section(catalog, "versions");
                return key_value(&versions, &name)
                    .or_else(|| key_value(&versions, &name.replace('-', "")));
            }
            return None;
        }
    }
    None
}

/// `ext { name = value … }` assignments of a root build script (quotes removed).
/// EXPO-005: an Expo prebuild project gets its SDK levels from Expo's `expo-root-project` Gradle
/// plugin: adds the `ext` values it sets, unless the project already set them.
fn add_expo_defaults(
    root: &Path,
    build_files: &[String],
    catalog: &str,
    ext: &mut std::collections::HashMap<String, String>,
) {
    if !build_files.iter().any(|t| t.contains("expo-root-project")) {
        return;
    }
    if let Ok(src) = std::fs::read_to_string(root.join(EXPO_ROOT_PLUGIN)) {
        for (k, v) in expo_root_defaults(&src, catalog) {
            ext.entry(k).or_insert(v);
        }
    }
}

/// EXPO-005: where Expo's root-project Gradle plugin sets the default SDK levels.
pub const EXPO_ROOT_PLUGIN: &str = "node_modules/expo-modules-autolinking/android/expo-gradle-plugin/expo-autolinking-plugin/src/main/kotlin/expo/modules/plugin/ExpoRootProjectPlugin.kt";

/// EXPO-005: the `ext` values Expo's plugin sets, from lines such as
/// `extra.setIfNotExist("compileSdkVersion") { … getVersionOrDefault("compileSdk", "37") … }`.
/// A version in the project's own catalog (`compileSdk = "36"` in `libs.versions.toml`) wins,
/// as it does in the plugin.
#[must_use]
pub fn expo_root_defaults(
    plugin_src: &str,
    catalog: &str,
) -> std::collections::HashMap<String, String> {
    let quoted_after = |text: &str, marker: &str| -> Option<String> {
        let at = text.find(marker)? + marker.len();
        let rest = &text[at..];
        let open = rest.find('"')? + 1;
        let close = rest[open..].find('"')? + open;
        Some(rest[open..close].to_string())
    };
    let catalog_value = |key: &str| {
        catalog.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
        })
    };
    let mut out = std::collections::HashMap::new();
    for line in plugin_src.lines() {
        let Some(ext_key) = quoted_after(line, "setIfNotExist(") else {
            continue;
        };
        let Some(after) = line.find("getVersionOrDefault(") else {
            continue;
        };
        let args = &line[after + "getVersionOrDefault(".len()..];
        let mut quoted = args.split('"').skip(1).step_by(2);
        let (Some(cat_key), Some(default)) = (quoted.next(), quoted.next()) else {
            continue;
        };
        let value = catalog_value(cat_key).unwrap_or_else(|| default.to_string());
        if value.chars().all(|c| c.is_ascii_digit() || c == '.') && !value.is_empty() {
            out.insert(ext_key, value);
        }
    }
    out
}

#[must_use]
pub fn ext_values(text: &str) -> std::collections::HashMap<String, String> {
    // Kotlin scripts: `extra["compileSdkVersion"] = 36`
    let mut out: std::collections::HashMap<String, String> = text
        .lines()
        .filter_map(|l| {
            let (key, value) = l.trim().strip_prefix("extra[\"")?.split_once("\"]")?;
            let value = value.trim().strip_prefix('=')?.trim().trim_matches('"');
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
            (!value.is_empty() && value.chars().all(plain))
                .then(|| (key.to_string(), value.to_string()))
        })
        .collect();
    let Some(start) = text.find("ext {").or_else(|| text.find("ext{")) else {
        return out;
    };
    let body = &text[start..];
    let Some(open) = body.find('{') else {
        return out;
    };
    let mut depth = 0usize;
    for (i, c) in body[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    for line in body[open + 1..open + i].lines() {
                        if let Some((k, v)) = line.split_once('=') {
                            let k = k.trim().trim_start_matches("set(").trim();
                            let v = v
                                .trim()
                                .trim_end_matches(')')
                                .trim()
                                .trim_matches(['"', '\'']);
                            if !k.is_empty()
                                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                            {
                                out.insert(k.to_string(), v.to_string());
                            }
                        }
                    }
                    break;
                }
            }
            _ => {}
        }
    }
    out
}

fn quoted_assignment(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with(key))
        .find_map(|l| quoted_after(l, key))
}

fn cmake_version(app: &str) -> Option<String> {
    let i = app.find("cmake")?;
    let block = &app[i..app.len().min(i + 400)];
    block
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("version"))
        .and_then(|l| quoted_after(l, "version"))
}

/// First quoted string after `after` on the line.
fn quoted_after(line: &str, after: &str) -> Option<String> {
    let rest = &line[line.find(after)? + after.len()..];
    let start = rest.find(['"', '\''])?;
    let quote = rest.as_bytes()[start] as char;
    let rest = &rest[start + 1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

/// Text of a TOML `[name]` section.
fn section(toml: &str, name: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == format!("[{name}]");
            continue;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// `key = "value"` inside a section.
fn key_value(section: &str, key: &str) -> Option<String> {
    section.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').trim_matches('\'').to_string())
    })
}

/// `version.ref = "agp"` or `version = "9.0.1"` inside an inline table.
fn inline_value(line: &str, key: &str) -> Option<String> {
    let mut search = line;
    while let Some(i) = search.find(key) {
        let after = &search[i + key.len()..];
        let before_ok = i == 0
            || !search.as_bytes()[i - 1].is_ascii_alphanumeric()
                && search.as_bytes()[i - 1] != b'.';
        if before_ok && after.trim_start().starts_with('=') {
            return quoted_after(after, "=");
        }
        search = after;
    }
    None
}

/// `environment:` block of pubspec.yaml → (flutter constraint, dart sdk constraint).
#[must_use]
pub fn parse_pubspec_environment(text: &str) -> (Option<String>, Option<String>) {
    let mut inside = false;
    let (mut flutter, mut sdk) = (None, None);
    for line in text.lines() {
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            inside = line.trim_end() == "environment:";
            continue;
        }
        if inside {
            if let Some((k, v)) = line.trim().split_once(':') {
                let v = v.trim().trim_matches('"').trim_matches('\'').to_string();
                match k.trim() {
                    "sdk" => sdk = Some(v),
                    "flutter" => flutter = Some(v),
                    _ => {}
                }
            }
        }
    }
    (flutter, sdk)
}

/// Project root as a path.
#[must_use]
pub fn root_path(f: &ProjectFacts) -> PathBuf {
    PathBuf::from(&f.root)
}

#[cfg(test)]
mod react_native_ext_tests {
    use super::*;

    #[test]
    fn root_ext_values_resolve_root_project_references() {
        let root_build = "buildscript {\n    ext {\n        buildToolsVersion = \"37.0.0\"\n        minSdkVersion = 24\n        compileSdkVersion = 37\n        targetSdkVersion = 36\n        ndkVersion = \"27.1.12297006\"\n    }\n}\n";
        let e = ext_values(root_build);
        assert_eq!(e["ndkVersion"], "27.1.12297006");
        assert_eq!(e["compileSdkVersion"], "37");

        let base = std::env::temp_dir().join(format!("tumr-rn-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("android/app")).unwrap();
        std::fs::write(
            base.join("package.json"),
            r#"{"dependencies":{"react-native":"0.88.1"}}"#,
        )
        .unwrap();
        std::fs::write(base.join("android/settings.gradle"), "include ':app'").unwrap();
        std::fs::write(base.join("android/build.gradle"), root_build).unwrap();
        std::fs::write(
            base.join("android/app/build.gradle"),
            "android {\n    ndkVersion rootProject.ext.ndkVersion\n    compileSdk rootProject.ext.compileSdkVersion\n    defaultConfig {\n        minSdkVersion rootProject.ext.minSdkVersion\n        targetSdkVersion rootProject.ext.targetSdkVersion\n    }\n}\n",
        )
        .unwrap();
        let rn = base.join("node_modules/@react-native/gradle-plugin/gradle");
        std::fs::create_dir_all(&rn).unwrap();
        std::fs::write(
            rn.join("libs.versions.toml"),
            "[versions]\nagp = \"8.12.0\"\n",
        )
        .unwrap();
        let f = read(&base);
        let a = f.android.unwrap();
        assert_eq!(a.compile_sdk.as_deref(), Some("37"));
        assert_eq!(a.target_sdk.as_deref(), Some("36"));
        assert_eq!(a.min_sdk.as_deref(), Some("24"));
        assert_eq!(a.ndk_version.as_deref(), Some("27.1.12297006"));
        assert_eq!(a.agp.as_deref(), Some("8.12.0"));
        assert_eq!(a.build_tools.as_deref(), Some("37.0.0"), "RES-009");
        // before `npm install`: no AGP, but build-tools still known
        std::fs::remove_dir_all(base.join("node_modules")).unwrap();
        let a = read(&base).android.unwrap();
        assert_eq!(a.agp, None);
        assert_eq!(a.build_tools.as_deref(), Some("37.0.0"));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod flutter_default_tests {
    use super::*;

    #[test]
    fn flutter_defaults_fill_symbolic_values_only() {
        let kt = "open class FlutterExtension {\n    val compileSdkVersion: Int = 36\n    val minSdkVersion: Int = 24\n    val targetSdkVersion: Int = 36\n    val ndkVersion: String = \"28.2.13676358\"\n}\n";
        let d = parse_flutter_defaults(kt);
        assert_eq!(d.ndk_version.as_deref(), Some("28.2.13676358"));
        assert_eq!(d.compile_sdk.as_deref(), Some("36"));

        let base =
            std::env::temp_dir().join(format!("tumr-flutter-defaults-{}", std::process::id()));
        let (proj, sdk) = (base.join("p"), base.join("flutter"));
        let ext = sdk.join("packages/flutter_tools/gradle/src/main/kotlin");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("FlutterExtension.kt"), kt).unwrap();
        std::fs::create_dir_all(proj.join("android/app")).unwrap();
        std::fs::write(proj.join("android/settings.gradle.kts"), "").unwrap();
        std::fs::write(
            proj.join("pubspec.yaml"),
            "name: x\ndependencies:\n  flutter:\n    sdk: flutter\n",
        )
        .unwrap();
        std::fs::write(
            proj.join("android/app/build.gradle.kts"),
            "android {\n    compileSdk = flutter.compileSdkVersion\n    ndkVersion = flutter.ndkVersion\n    defaultConfig { minSdk = 26; targetSdk = flutter.targetSdkVersion }\n}\n",
        )
        .unwrap();
        let mut facts = read(&proj);
        apply_flutter_defaults(&mut facts, &proj, &sdk);
        let a = facts.android.as_ref().unwrap();
        assert_eq!(a.ndk_version.as_deref(), Some("28.2.13676358"));
        assert_eq!(a.compile_sdk.as_deref(), Some("36"));
        assert_eq!(
            a.min_sdk.as_deref(),
            Some("26"),
            "the project's own value is kept"
        );
        assert!(facts
            .notes
            .iter()
            .any(|n| n.contains("Flutter SDK defaults")));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod tests {

    /// TB-34: a computed compileSdk is "not known", never half read.
    #[test]
    fn only_plain_sdk_numbers_count() {
        assert_eq!(
            sdk_level("android {\n  compileSdk = 34\n}", "compileSdk", "").as_deref(),
            Some("34")
        );
        assert_eq!(
            sdk_level("compileSdk 34 // target", "compileSdk", "").as_deref(),
            Some("34")
        );
        assert_eq!(
            sdk_level("defaultConfig { minSdk = 24 }", "minSdk", "").as_deref(),
            Some("24")
        );
        assert_eq!(sdk_level("compileSdk = 33 + 1", "compileSdk", ""), None);
        assert_eq!(
            sdk_level("compileSdkVersion(33 * 1)", "compileSdkVersion", ""),
            None
        );
    }

    use super::*;

    const EXPO_PLUGIN: &str = r#"
  val minSdk = extra.setIfNotExist("minSdkVersion") { Integer.parseInt(versionCatalogs.getVersionOrDefault("minSdk", "24")) }
  val compileSdk = extra.setIfNotExist("compileSdkVersion") { Integer.parseInt(versionCatalogs.getVersionOrDefault("compileSdk", "37")) }
  val targetSdk = extra.setIfNotExist("targetSdkVersion") { Integer.parseInt(versionCatalogs.getVersionOrDefault("targetSdk", "36")) }
"#;

    #[test]
    fn expo_root_plugin_defaults_and_catalog_overrides() {
        // EXPO-005: the values Expo SDK 58's plugin sets
        let d = expo_root_defaults(EXPO_PLUGIN, "");
        assert_eq!(d.get("minSdkVersion").map(String::as_str), Some("24"));
        assert_eq!(d.get("compileSdkVersion").map(String::as_str), Some("37"));
        assert_eq!(d.get("targetSdkVersion").map(String::as_str), Some("36"));
        // the project's own version catalog wins
        let d = expo_root_defaults(EXPO_PLUGIN, "[versions]\ntargetSdk = \"35\"\n");
        assert_eq!(d.get("targetSdkVersion").map(String::as_str), Some("35"));
        assert_eq!(d.get("compileSdkVersion").map(String::as_str), Some("37"));
    }

    #[test]
    fn expo_prebuild_project_gets_its_sdk_levels() {
        let d = std::env::temp_dir().join(format!("tumr-expo-sdk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let plugin = d.join(EXPO_ROOT_PLUGIN);
        std::fs::create_dir_all(plugin.parent().unwrap()).unwrap();
        std::fs::write(&plugin, EXPO_PLUGIN).unwrap();
        std::fs::create_dir_all(d.join("android/app")).unwrap();
        std::fs::write(
            d.join("android/build.gradle"),
            "apply plugin: \"expo-root-project\"\n",
        )
        .unwrap();
        std::fs::write(
            d.join("android/app/build.gradle"),
            "android {\n    compileSdk rootProject.ext.compileSdkVersion\n    defaultConfig {\n        minSdkVersion rootProject.ext.minSdkVersion\n        targetSdkVersion rootProject.ext.targetSdkVersion\n    }\n}\n",
        )
        .unwrap();
        let mut notes = Vec::new();
        let f = read_android(&d, &d.join("android"), &mut notes);
        assert_eq!(f.compile_sdk.as_deref(), Some("37"));
        assert_eq!(f.target_sdk.as_deref(), Some("36"));
        assert_eq!(f.min_sdk.as_deref(), Some("24"));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-proj-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn wrapper_and_catalog_parsing() {
        assert_eq!(
            parse_wrapper_version(
                "distributionUrl=https\\://services.gradle.org/distributions/gradle-9.1.0-bin.zip"
            ),
            Some("9.1.0".into())
        );
        assert_eq!(
            parse_wrapper_version("distributionUrl=https\\://x/gradle-8.10.2-all.zip"),
            Some("8.10.2".into())
        );
        let toml = "[versions]\nandroidGradlePlugin = \"9.0.1\"\nkotlin = \"2.3.20\"\n[plugins]\nandroid-application = { id = \"com.android.application\", version.ref = \"androidGradlePlugin\" }\n";
        assert_eq!(agp_from_version_catalog(toml), Some("9.0.1".into()));
        let toml2 = "[plugins]\nandroid-application = { id = \"com.android.application\", version = \"8.7.3\" }\n";
        assert_eq!(agp_from_version_catalog(toml2), Some("8.7.3".into()));
        assert_eq!(
            agp_from_build_script(
                "    id(\"com.android.application\") version \"8.9.1\" apply false"
            ),
            Some("8.9.1".into())
        );
        assert_eq!(
            agp_from_build_script("id \"com.android.application\" version \"8.11.1\" apply false"),
            Some("8.11.1".into())
        );
        assert_eq!(
            agp_from_build_script("classpath 'com.android.tools.build:gradle:7.4.2'"),
            Some("7.4.2".into())
        );
    }

    #[test]
    fn pubspec_environment() {
        let p = "name: app\nenvironment:\n  sdk: ^3.9.0\n  flutter: \">=3.35.0\"\ndependencies:\n  flutter:\n    sdk: flutter\n";
        assert_eq!(
            parse_pubspec_environment(p),
            (Some(">=3.35.0".into()), Some("^3.9.0".into()))
        );
    }

    #[test]
    fn native_kotlin_project_like_android_cli_template() {
        let r = tmp("native");
        write(&r, "settings.gradle.kts", "rootProject.name = \"x\"\n");
        write(
            &r,
            "gradle/wrapper/gradle-wrapper.properties",
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-9.1.0-bin.zip\n",
        );
        write(&r, "gradle/libs.versions.toml", "[versions]\nandroidGradlePlugin = \"9.0.1\"\n[plugins]\nandroid-application = { id = \"com.android.application\", version.ref = \"androidGradlePlugin\" }\n");
        write(&r, "app/build.gradle.kts", "android {\n  compileSdk = 37\n  defaultConfig {\n    minSdk = 24\n    targetSdk = 37\n  }\n}\n");
        let f = read(&r);
        assert_eq!(f.framework, Framework::AndroidNative);
        let a = f.android.unwrap();
        assert_eq!(
            (a.gradle.as_deref(), a.agp.as_deref()),
            (Some("9.1.0"), Some("9.0.1"))
        );
        assert_eq!(
            (
                a.compile_sdk.as_deref(),
                a.min_sdk.as_deref(),
                a.target_sdk.as_deref()
            ),
            (Some("37"), Some("24"), Some("37"))
        );
        assert!(!a.uses_cmake);
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn an_app_module_with_another_name_is_read() {
        // TB-35: Google's connectivity samples: module `Application`, AGP in its own build file
        let r = tmp("appmodule");
        write(&r, "settings.gradle", "include 'Application'\n");
        write(&r, "build.gradle", "\n");
        write(
            &r,
            "gradle/wrapper/gradle-wrapper.properties",
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-6.7.1-all.zip\n",
        );
        write(
            &r,
            "Shared/build.gradle",
            "apply plugin: 'com.android.library'\n",
        );
        write(
            &r,
            "Application/build.gradle",
            "buildscript { dependencies { classpath 'com.android.tools.build:gradle:4.2.2' } }\n\
             apply plugin: 'com.android.application'\n\
             android {\n    compileSdkVersion 28\n    defaultConfig {\n        minSdkVersion 14\n        targetSdkVersion 28\n    }\n}\n",
        );
        let a = read(&r).android.unwrap();
        assert_eq!(
            (
                a.gradle.as_deref(),
                a.agp.as_deref(),
                a.compile_sdk.as_deref(),
                a.min_sdk.as_deref()
            ),
            (Some("6.7.1"), Some("4.2.2"), Some("28"), Some("14"))
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn the_app_module_can_lie_elsewhere() {
        let r = tmp("elsewhere");
        write(
            &r,
            "mate/package.json",
            r#"{"dependencies":{"react-native":"0.86.3"}}"#,
        );
        write(&r, "mate/android/settings.gradle", "include(\":app\")\nproject(\":app\").projectDir = new File(rootDir, \"../../code/app\")\n");
        write(&r, "mate/android/build.gradle.kts", "extra[\"compileSdkVersion\"] = 36\nextra[\"buildToolsVersion\"] = \"36.0.0\"\nextra[\"kotlinVersion\"] = libs.versions.kotlin.get()\n");
        write(
            &r,
            "code/app/build.gradle.kts",
            "android {\n    compileSdk = androidApi\n    ndkVersion = \"27.1.12297006\"\n}\n",
        );
        let a = read(&r.join("mate")).android.unwrap();
        assert_eq!(a.ndk_version.as_deref(), Some("27.1.12297006"));
        assert_eq!(a.build_tools.as_deref(), Some("36.0.0"));
        assert_eq!(a.compile_sdk.as_deref(), Some("36"));
    }

    #[test]
    fn flutter_project_with_computed_sdk_and_ndk() {
        let r = tmp("flutter");
        write(
            &r,
            "pubspec.yaml",
            "name: app\nenvironment:\n  sdk: ^3.9.0\ndependencies:\n  flutter:\n    sdk: flutter\n",
        );
        write(
            &r,
            "android/settings.gradle.kts",
            "plugins {\n    id(\"com.android.application\") version \"8.11.1\" apply false\n}\n",
        );
        write(
            &r,
            "android/gradle/wrapper/gradle-wrapper.properties",
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.14-all.zip\n",
        );
        write(&r, "android/app/build.gradle.kts", "android {\n    compileSdk = flutter.compileSdkVersion\n    ndkVersion = \"28.2.13676358\"\n}\n");
        let f = read(&r);
        assert_eq!(f.framework, Framework::Flutter);
        assert_eq!(f.dart_constraint.as_deref(), Some("^3.9.0"));
        let a = f.android.unwrap();
        assert_eq!(a.dir, "android");
        assert_eq!(a.agp.as_deref(), Some("8.11.1"));
        assert_eq!(a.compile_sdk, None, "computed value is not guessed");
        assert_eq!(a.ndk_version.as_deref(), Some("28.2.13676358"));
        assert!(f.notes.iter().any(|n| n.contains("computed")));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn expo_and_react_native_projects() {
        let r = tmp("expo");
        write(
            &r,
            "package.json",
            "{\"dependencies\":{\"expo\":\"~58.0.24\",\"react-native\":\"0.88.1\"}}",
        );
        write(&r, "package-lock.json", "{}");
        let f = read(&r);
        assert_eq!(f.framework, Framework::Expo);
        assert_eq!(f.expo.as_deref(), Some("~58.0.24"));
        assert_eq!(f.package_manager.as_deref(), Some("npm"));
        assert!(f.android.is_none());
        // after prebuild / bare RN: android folder exists
        write(&r, "android/settings.gradle", "include ':app'\n");
        write(
            &r,
            "android/app/build.gradle",
            "android {\n    compileSdkVersion 36\n}\n",
        );
        write(&r, ".nvmrc", "22.13.0\n");
        write(&r, "yarn.lock", "");
        let f = read(&r);
        assert_eq!(f.framework, Framework::ReactNative);
        assert_eq!(f.android.unwrap().compile_sdk.as_deref(), Some("36"));
        assert_eq!(f.node_constraint.as_deref(), Some("22.13.0"));
        assert_eq!(f.package_manager.as_deref(), Some("yarn"));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn cmake_use_and_version() {
        let app = "android {\n  externalNativeBuild {\n    cmake {\n      path \"src/main/cpp/CMakeLists.txt\"\n      version \"3.31.6\"\n    }\n  }\n}\n";
        assert_eq!(cmake_version(app), Some("3.31.6".into()));
        assert_eq!(
            sdk_level("    defaultConfig { minSdk = 24 }", "minSdk", ""),
            Some("24".into())
        );
        assert_eq!(
            sdk_level(
                "// compileSdk = 30
compileSdkPreview = \"X\"
compileSdk 34",
                "compileSdk",
                ""
            ),
            Some("34".into())
        );
        assert_eq!(
            sdk_level(
                "compileSdk = libs.versions.compileSdk.get().toInt()",
                "compileSdk",
                "[versions]\ncompileSdk = \"36\"\n"
            ),
            Some("36".into())
        );
    }
}
