//! TMW-02: the test set of POC-14. Every project was opened in Mate on the emulator on
//! 2026-12-13 and tried its feature by itself; `answer` is what the check has to say, and
//! `finds` the features it has to name. Two answers are known false alarms (`k-unused`,
//! `r-unused`): a feature that is there but never used. Nothing may be missed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tumr_mate::check::{best, check, Against, Answer, Contents, Dart, Report};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("tumr-check-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn file(&self, path: &str, text: &str) -> &Self {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
        self
    }
    fn package(&self, name: &str, version: &str) -> &Self {
        self.file(
            &format!("node_modules/{name}/package.json"),
            &format!(r#"{{"name":"{name}","version":"{version}"}}"#),
        )
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The Mate of the test: the standard one and the modules the POC host carried.
fn with() -> Against {
    let mut mate = Contents::standard();
    for (m, v) in [("battery-lite", "1.0.0"), ("stepper", "2.0.0")] {
        mate.modules.insert(m.into(), v.into());
    }
    Against {
        mate,
        api: Some(36),
        dart: Dart {
            caches: Vec::new(),
            flutter: None,
        },
    }
}

fn expect(name: &str, r: &Report, kind: &str, answer: Answer, finds: &[&str]) {
    let found: BTreeSet<&str> = r.reasons.iter().map(|x| x.feature.as_str()).collect();
    assert_eq!(r.kind, kind, "{name}");
    assert_eq!(r.answer, answer, "{name}: {:?}", r.reasons);
    assert_eq!(found, finds.iter().copied().collect(), "{name}");
}

const LAUNCHER: &str = r#"<intent-filter><action android:name="android.intent.action.MAIN" /><category android:name="android.intent.category.LAUNCHER" /></intent-filter>"#;

fn manifest(launcher: &str, permissions: &str, more: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
{permissions}<application>
<activity android:name=".{launcher}" android:exported="true">{LAUNCHER}</activity>{more}
</application></manifest>"#
    )
}

#[test]
#[allow(clippy::type_complexity)] // one table, read by eye
fn kotlin_and_java() {
    let no = "";
    let use_ = |p: &str| format!(r#"<uses-permission android:name="android.permission.{p}" />"#);
    let sync = use_("FOREGROUND_SERVICE") + &use_("FOREGROUND_SERVICE_DATA_SYNC");
    let contacts = use_("READ_CONTACTS");
    let camera = use_("CAMERA");
    let old = use_("BLUETOOTH_X").replace(" />", r#" android:maxSdkVersion="30" />"#);
    let link = r#"<activity android:name=".MainActivity$LinkActivity"><intent-filter><action android:name="android.intent.action.VIEW" /><data android:scheme="jlink" /></intent-filter></activity>"#;
    let main = "class MainActivity : Activity()";
    let detail = "class MainActivity : Activity() { fun x() { startActivity(Intent(this, DetailActivity::class.java)) } }\nclass DetailActivity : Activity()";
    let old_one = "class MainActivity : Activity() // OldActivity::class was here\nclass OldActivity : Activity()";
    let splash = "class SplashActivity : Activity() { fun onCreate() { startActivity(Intent(this, MainActivity::class.java)); finish() } }";
    let library = "dependencies { implementation(libs.androidx.lifecycle.process) }";
    // name, launcher, permissions, more of the manifest, code, build file, answer, features
    #[rustfmt::skip]
    let projects: [(&str, &str, &str, &str, &str, &str, Answer, &[&str]); 17] = [
        ("k-clean", "MainActivity", no, no, main, no, Answer::Ready, &[]),
        ("k-screens", "MainActivity", no, r#"<activity android:name=".DetailActivity" />"#, detail, no, Answer::Ready, &[]),
        ("k-alone", "MainActivity", no, r#"<activity android:name=".DetailActivity" android:launchMode="singleInstance" />"#, detail, no, Answer::Limited, &["activities"]),
        ("k-service", "MainActivity", &sync, r#"<service android:name=".Sync" />"#, main, no, Answer::Limited, &["services"]),
        ("k-splash", "SplashActivity", no, r#"<activity android:name=".MainActivity" />"#, splash, no, Answer::Ready, &[]),
        ("k-key", "MainActivity", no, r#"<meta-data android:name="com.example.API_KEY" android:value="abc" />"#, main, no, Answer::Limited, &["manifest-values"]),
        ("k-library", "MainActivity", no, no, main, library, Answer::Ready, &[]),
        ("k-unused", "MainActivity", no, r#"<activity android:name=".OldActivity" />"#, old_one, no, Answer::Ready, &[]),
        ("j-clean", "MainActivity", no, no, main, no, Answer::Ready, &[]),
        ("j-provider", "MainActivity", no, r#"<provider android:name=".MainActivity$Notes" android:authorities="x" />"#, main, no, Answer::Limited, &["providers"]),
        ("j-reminder", "MainActivity", no, r#"<receiver android:name=".MainActivity$Remind" />"#, main, no, Answer::Limited, &["receivers"]),
        ("j-permission", "MainActivity", &contacts, no, main, no, Answer::Limited, &["permissions"]),
        ("j-link", "MainActivity", no, link, main, no, Answer::Limited, &["links"]),
        ("j-splash", "SplashActivity", no, r#"<activity android:name=".SplashActivity$Home" />"#, splash, no, Answer::Ready, &[]),
        ("camera, which Mate has", "MainActivity", &camera, no, main, no, Answer::Ready, &[]),
        ("a permission for older Android versions", "MainActivity", &old, no, main, no, Answer::Ready, &[]),
        ("a start screen only in a comment", "MainActivity", no, no, "class MainActivity { /* startActivity(x); finish() */ }", no, Answer::Ready, &[]),
    ];
    for (name, launcher, permissions, more, source, build, answer, finds) in projects {
        let f = Folder::new("android");
        // the module is not called `app` (POC-18)
        f.file("settings.gradle.kts", r#"include(":calculator")"#)
            .file("gradle/libs.versions.toml", "[libraries]\nandroidx-lifecycle-process = { module = \"androidx.lifecycle:lifecycle-process\", version = \"2.10.0\" }\n")
            .file("calculator/build.gradle.kts", &format!("plugins {{ alias(libs.plugins.android.application) }}\n{build}"))
            .file("calculator/src/main/AndroidManifest.xml", &manifest(launcher, permissions, more))
            .file(&format!("calculator/src/main/kotlin/x/{launcher}.kt"), source);
        expect(name, &check(&f.0, &with()), "android", answer, finds);
    }
}

#[test]
fn libraries_are_found_in_every_form_of_a_build_file() {
    let toml = "[libraries]\nplay-billing = { group = \"com.android.billingclient\", name = \"billing\", version = \"8.0.0\" }\nandroidx-work-runtime-ktx = { module = \"androidx.work:work-runtime-ktx\", version = \"2.10.0\" }\ngoogle-auth = { module = \"com.google.android.gms:play-services-auth\", version.ref = \"x\" }\n";
    let cases: [(&str, &[&str]); 12] = [
        ("implementation(libs.play.billing)", &["payments"]),
        (
            r#"implementation "com.google.android.gms:play-services-maps:19.0.0""#,
            &["maps"],
        ),
        (
            "implementation(libs.androidx.work.runtime.ktx)",
            &["background-work"],
        ),
        ("implementation(libs.google.auth)", &["google-sign-in"]),
        // MATE-074: whole names only, and every kind of library tied to the app's identity
        (
            "implementation('com.google.android.gms:play-services-auth-api-phone:18.3.1')",
            &[],
        ),
        (
            "implementation(\"androidx.credentials:credentials-play-services-auth:1.6.0\")\nimplementation(\"com.google.android.libraries.identity.googleid:googleid:1.2.1\")",
            &["google-sign-in", "sign-in"],
        ),
        (
            "implementation(\"com.google.android.play:app-update-ktx:2.1.0\")",
            &["play-store"],
        ),
        (
            "implementation(\"com.google.android.play:integrity:1.7.0\")",
            &["app-integrity"],
        ),
        (
            "implementation(\"com.google.android.gms:play-services-ads:25.6.0\")",
            &["ads"],
        ),
        (
            "implementation(\"com.google.android.gms:play-services-ads-identifier:18.3.0\")",
            &[],
        ),
        ("// implementation(libs.play.billing)", &[]),
        ("implementation(libs.play.billing.other)", &[]),
    ];
    for (build, finds) in cases {
        let f = Folder::new("build-file");
        f.file("gradle/libs.versions.toml", toml)
            .file("app/build.gradle.kts", build)
            .file(
                "app/src/main/AndroidManifest.xml",
                &manifest("Main", "", ""),
            );
        let answer = if finds.is_empty() {
            Answer::Ready
        } else {
            Answer::Limited
        };
        expect(build, &check(&f.0, &with()), "android", answer, finds);
    }
}

fn react_native(f: &Folder, version: &str, more: &str) {
    f.file(
        "package.json",
        &format!(r#"{{"dependencies":{{"react-native":"{version}"{more}}}}}"#),
    )
    .package("react-native", version)
    .file(
        "android/app/src/main/AndroidManifest.xml",
        &manifest("MainActivity", "", ""),
    )
    .file(
        "android/app/src/main/java/x/MainActivity.kt",
        "class MainActivity",
    )
    .file(
        "android/app/src/main/java/x/MainApplication.kt",
        "val x = PackageList(this).packages.apply { // add(MyPackage())\n }",
    );
}

#[test]
fn react_native_projects() {
    let f = Folder::new("rn");
    react_native(&f, "0.88.1", "");
    expect(
        "r-clean",
        &check(&f.0, &with()),
        "react-native",
        Answer::Ready,
        &[],
    );
    f.file(
        "android/app/src/main/java/x/OwnThingModule.kt",
        "class OwnThingModule",
    );
    expect(
        "r-own",
        &check(&f.0, &with()),
        "react-native",
        Answer::Limited,
        &["own-native"],
    );

    let f = Folder::new("rn-missing");
    react_native(&f, "0.88.1", r#","tap-lite":"1.0.0""#);
    let r = check(&f.0, &with());
    expect(
        "packages not installed",
        &r,
        "react-native",
        Answer::NotKnownYet,
        &["packages-missing"],
    );
    f.package("tap-lite", "1.0.0")
        .file("node_modules/tap-lite/android/build.gradle", "");
    f.file("App.js", "import { Text } from 'react-native';");
    expect(
        "r-unused",
        &check(&f.0, &with()),
        "react-native",
        Answer::Ready,
        &[],
    );
    f.file("App.js", "import { tap } from 'tap-lite';");
    let r = check(&f.0, &with());
    expect(
        "r-missing",
        &r,
        "react-native",
        Answer::CustomMate,
        &["module-missing"],
    );
    assert_eq!(r.reasons[0].what, ["tap-lite 1.0.0"]);

    let f = Folder::new("rn-version");
    react_native(&f, "0.85.2", "");
    expect(
        "r-version",
        &check(&f.0, &with()),
        "react-native",
        Answer::FullOnly,
        &["engine-version"],
    );
    // a patch newer than Mate's opens, and is said
    react_native(&f, "0.88.3", "");
    expect(
        "r-patch",
        &check(&f.0, &with()),
        "react-native",
        Answer::Limited,
        &["older-patch"],
    );
    // the installed version counts, as long as package.json allows it
    react_native(&f, "0.88.1", "");
    for (range, answer, finds) in [
        (">=0.85.0", Answer::Ready, None),
        ("^0.85.0", Answer::FullOnly, Some("engine-version")),
    ] {
        f.file(
            "package.json",
            &format!(r#"{{"dependencies":{{"react-native":"{range}"}}}}"#),
        );
        let r = check(&f.0, &with());
        expect(range, &r, "react-native", answer, finds.as_slice());
    }
}

/// POC-18: the example app inside a library's repository.
#[test]
fn a_library_with_its_example() {
    let f = Folder::new("library");
    f.file("package.json", r#"{"name":"pager","version":"10.0.3"}"#)
        .file("android/build.gradle", "")
        .file(
            "example/package.json",
            r#"{"devDependencies":{"react-native":"0.88.1"}}"#,
        )
        .file(
            "example/android/app/src/main/AndroidManifest.xml",
            &manifest("MainActivity", "", ""),
        )
        .file("example/react-native.config.js", "const path = require('path');\nmodule.exports = { dependencies: { [pkg.name]: { root: path.join(__dirname, '..') } } };")
        .package("react-native", "0.88.1");
    let r = check(&f.0.join("example"), &with());
    expect(
        "example",
        &r,
        "react-native",
        Answer::CustomMate,
        &["module-missing"],
    );
    assert_eq!(r.reasons[0].what, ["pager 10.0.3"]);
}

fn expo(f: &Folder, more: &str, app: &str) {
    f.file("package.json", &format!(r#"{{"dependencies":{{"expo":"~58.1.0","react-native":"0.88.1"{more}}}}}"#))
        .file("app.json", app)
        .package("react-native", "0.88.1")
        .file("node_modules/expo/package.json", r#"{"version":"58.1.0","dependencies":{"expo-asset":"~58.0.21","expo-dev-client":"1.0.0"}}"#)
        .file("node_modules/expo/node_modules/expo-asset/package.json", r#"{"version":"58.0.21","dependencies":{"expo":"*"}}"#)
        .file("node_modules/expo/node_modules/expo-asset/expo-module.config.json", r#"{"platforms":["android"]}"#)
        // part of a whole app: Mate is that app
        .package("expo-dev-client", "1.0.0")
        .file("node_modules/expo-dev-client/expo-module.config.json", r#"{"platforms":["android"]}"#);
}

#[test]
fn expo_projects() {
    let plain = r#"{"expo":{"name":"x"}}"#;
    let module = |f: &Folder, name: &str, version: &str, platforms: &str| {
        f.package(name, version).file(
            &format!("node_modules/{name}/expo-module.config.json"),
            &format!(r#"{{"platforms":[{platforms}]}}"#),
        );
    };
    let f = Folder::new("expo");
    expo(&f, "", plain);
    expect("e-clean", &check(&f.0, &with()), "expo", Answer::Ready, &[]);
    expo(&f, "", r#"{"expo":{"scheme":"elink"}}"#);
    expect(
        "e-link",
        &check(&f.0, &with()),
        "expo",
        Answer::Limited,
        &["links"],
    );

    for (name, version, platforms, answer, finds) in [
        ("battery-lite", "1.0.0", r#""android""#, Answer::Ready, None),
        (
            "pulse-lite",
            "1.0.0",
            r#""ios","android""#,
            Answer::CustomMate,
            Some("module-missing"),
        ),
        ("apple-only", "1.0.0", r#""ios""#, Answer::Ready, None),
        (
            "stepper",
            "1.0.0",
            r#""android""#,
            Answer::CustomMate,
            Some("module-version"),
        ),
    ] {
        let f = Folder::new("expo-module");
        expo(&f, &format!(r#","{name}":"{version}""#), plain);
        module(&f, name, version, platforms);
        expect(
            name,
            &check(&f.0, &with()),
            "expo",
            answer,
            finds.as_slice(),
        );
    }

    // a module that only another package needs is linked too
    let f = Folder::new("expo-deep");
    expo(&f, r#","router":"1.0.0""#, plain);
    f.file(
        "node_modules/router/package.json",
        r#"{"version":"1.0.0","dependencies":{"deep-native":"3.0.0"}}"#,
    );
    module(&f, "deep-native", "3.0.0", r#""android""#);
    expect(
        "deep",
        &check(&f.0, &with()),
        "expo",
        Answer::CustomMate,
        &["module-missing"],
    );
}

fn dart(f: &Folder, flutter: &str, lock: &str) {
    f.file("app/pubspec.yaml", &format!("name: x\r\nenvironment:\r\n  sdk: ^3.14.0\r\n{flutter}dependencies:\r\n  flutter:\r\n    sdk: flutter\r\n"))
        .file("app/pubspec.lock", &format!("packages:\n  flutter:\n    dependency: \"direct main\"\n    source: sdk\n    version: \"0.0.0\"\n{lock}sdks:\n"))
        .file("app/android/app/src/main/AndroidManifest.xml", &manifest("MainActivity", "", r#"<meta-data android:name="flutterEmbedding" android:value="2" />"#))
        .file("app/android/app/src/main/kotlin/x/MainActivity.kt", "class MainActivity : FlutterActivity()")
        .file("app/android/app/src/main/java/io/GeneratedPluginRegistrant.java", "class GeneratedPluginRegistrant {}");
}

/// The members of a Dart workspace share the lock file above them; only what a member needs counts.
#[test]
fn a_workspace_member_has_its_own_plugins() {
    let f = Folder::new("workspace");
    let hosted = |n: &str| {
        format!("  {n}:\n    dependency: transitive\n    description:\n      name: {n}\n    source: hosted\n    version: \"1.0.0\"\n")
    };
    let plugin = "name: p\nversion: 1.0.0\nflutter:\n  plugin:\n    platforms:\n      android:\n        package: x\n        pluginClass: P\n";
    f.file("pubspec.lock", &format!("packages:\n{}{}sdks:\n", hosted("mine"), hosted("theirs") + &hosted("dart_only")))
        .file(".dart_tool/package_graph.json", r#"{"packages":[{"name":"app","dependencies":["mine","dart_only"]},{"name":"dart_only","dependencies":[]},{"name":"mine","dependencies":[]},{"name":"theirs","dependencies":[]}]}"#)
        .file("app/pubspec.yaml", "name: app\nresolution: workspace\ndependencies:\n  mine: any\n")
        .file("cache/hosted/pub.dev/mine-1.0.0/pubspec.yaml", plugin)
        .file("cache/hosted/pub.dev/dart_only-1.0.0/pubspec.yaml", "name: d\nversion: 1.0.0\nflutter:\n  plugin:\n    platforms:\n      android:\n        dartPluginClass: D\n      ios:\n        pluginClass: I\n")
        .file("cache/hosted/pub.dev/theirs-1.0.0/pubspec.yaml", plugin);
    let mut w = with();
    w.dart.caches = vec![f.0.join("cache")];
    let r = check(&f.0.join("app"), &w);
    let missing: Vec<_> = r
        .reasons
        .iter()
        .filter(|r| r.feature == "module-missing")
        .collect();
    assert_eq!(missing.len(), 1, "{r:?}");
    assert_eq!(missing[0].what, ["mine"]);
}

#[test]
fn flutter_projects() {
    let run = |f: &Folder| {
        let mut w = with();
        w.dart.caches = vec![f.0.join("cache")];
        check(&f.0.join("app"), &w)
    };
    let f = Folder::new("flutter");
    dart(&f, "", "");
    expect("f-clean", &run(&f), "flutter", Answer::Ready, &[]);
    // MATE-127: any version is fine for the project, but not for Mate
    let mut w = with();
    w.dart = Dart {
        caches: vec![f.0.join("cache")],
        flutter: Some("3.999.0".into()),
    };
    let r = check(&f.0.join("app"), &w);
    expect(
        "f-newer",
        &r,
        "flutter",
        Answer::FullOnly,
        &["engine-version"],
    );
    assert!(r.reasons[0].text.contains("3.999.0"), "{r:?}");
    w.dart.flutter = Some(w.mate.flutter.clone());
    assert_eq!(check(&f.0.join("app"), &w).answer, Answer::Ready);
    dart(&f, "  flutter: '>=3.51.0'\r\n", "");
    expect(
        "f-version",
        &run(&f),
        "flutter",
        Answer::FullOnly,
        &["engine-version"],
    );
    dart(&f, "", "");
    f.file(
        "app/android/app/src/main/kotlin/x/MainActivity.kt",
        "class MainActivity { fun x() { MethodChannel(m, \"own\") } }",
    );
    expect(
        "f-own",
        &run(&f),
        "flutter",
        Answer::Limited,
        &["own-native"],
    );

    let plugin = "name: beep_lite\nflutter:\n  plugin:\n    platforms:\n      android:\n        package: x\n        pluginClass: BeepPlugin\n";
    let f = Folder::new("flutter-path");
    dart(&f, "", "  beep_lite:\n    dependency: \"direct main\"\n    description:\n      path: \"../beep_lite\"\n      relative: true\n    source: path\n    version: \"1.0.0\"\n");
    f.file("beep_lite/pubspec.yaml", plugin);
    expect(
        "f-plugin",
        &run(&f),
        "flutter",
        Answer::CustomMate,
        &["module-missing"],
    );

    // the prototype said "Ready" here: a downloaded plugin whose folder is not there
    let f = Folder::new("flutter-hosted");
    dart(&f, "", "  beep_lite:\n    dependency: \"direct main\"\n    source: hosted\n    version: \"1.0.0\"\n");
    expect(
        "not downloaded",
        &run(&f),
        "flutter",
        Answer::NotKnownYet,
        &["packages-missing"],
    );
    f.file("cache/hosted/pub.dev/beep_lite-1.0.0/pubspec.yaml", plugin);
    expect(
        "downloaded",
        &run(&f),
        "flutter",
        Answer::CustomMate,
        &["module-missing"],
    );
}

#[test]
fn web_projects() {
    for (name, js, finds) in [
        ("w-clean", "localStorage.setItem('a', '1')", None),
        (
            "w-camera",
            "navigator.mediaDevices.getUserMedia({ audio: true })",
            None, // Mate asks the person (MATE-067)
        ),
        (
            "w-push",
            "need(window.PushManager)",
            Some("web-notifications"),
        ),
        (
            "w-bluetooth",
            "need(navigator.bluetooth)",
            Some("web-bluetooth"),
        ),
    ] {
        let f = Folder::new("web");
        f.file("package.json", r#"{"name":"w"}"#)
            .file("app.js", js)
            // other people's code does not count
            .file("node_modules/x/index.js", "navigator.bluetooth");
        let answer = finds.map_or(Answer::Ready, |_| Answer::Limited);
        expect(name, &check(&f.0, &with()), "web", answer, finds.as_slice());
    }
}

#[test]
fn what_cannot_be_read_is_never_ready() {
    let f = Folder::new("broken");
    f.file(
        "app/src/main/AndroidManifest.xml",
        "<manifest><application>",
    );
    expect(
        "broken manifest",
        &check(&f.0, &with()),
        "android",
        Answer::NotKnownYet,
        &["unreadable"],
    );
    let f = Folder::new("empty");
    expect(
        "empty folder",
        &check(&f.0, &with()),
        "android",
        Answer::NotKnownYet,
        &["unreadable"],
    );
}

#[test]
fn the_device_decides_too() {
    let f = Folder::new("device");
    f.file(
        "app/build.gradle.kts",
        "plugins { id(\"com.android.application\") }\nandroid {\n  defaultConfig {\n    minSdk = 33\n  }\n}\n",
    )
    .file("settings.gradle.kts", "include(\":app\")")
    .file(
        "app/src/main/AndroidManifest.xml",
        &manifest("MainActivity", "", ""),
    );
    let on = |api| {
        let mut w = with();
        w.api = api;
        check(&f.0, &w).answer
    };
    assert_eq!(on(None), Answer::Ready);
    assert_eq!(on(Some(33)), Answer::Ready);
    assert_eq!(on(Some(31)), Answer::NotOnThisDevice);
    f.file("app/build.gradle.kts", "");
    assert_eq!(on(Some(29)), Answer::FullOnly, "Preview needs Android 11");
}

/// TUMR's own samples worked in Mate; these need no installed packages.
#[test]
fn the_samples_are_ready() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample-app");
    for s in [
        "sample-kotlin",
        "sample-java",
        "sample-web",
        "sample-hardware",
    ] {
        let r = check(&samples.join(s), &with());
        assert_eq!(r.answer, Answer::Ready, "{s}: {:?}", r.reasons);
    }
}

/// MATE-139: one Mate with two engines; the project's own versions choose.
#[test]
fn the_engine_with_the_projects_version_is_chosen() {
    let mates: Vec<Contents> = Contents::standards().into_iter().map(|m| m.1).collect();
    assert_eq!(mates.len(), 2);
    assert_eq!([&mates[0].engine, &mates[1].engine], ["", "57"]);
    let pick = |files: &dyn Fn(&Folder)| {
        let f = Folder::new("two-engines");
        files(&f);
        let (i, r) = best(&f.0, &mates, Some(36), &Dart::default()).unwrap();
        (i, r.answer)
    };
    let expo = |sdk: &'static str, rn: &'static str| {
        move |f: &Folder| {
            f.file(
                "package.json",
                &format!(r#"{{"dependencies":{{"expo":"~{sdk}","react-native":"{rn}"}}}}"#),
            )
            .package("expo", sdk)
            .package("react-native", rn);
        }
    };
    assert_eq!(pick(&expo("58.1.0", "0.88.1")), (0, Answer::Ready));
    assert_eq!(pick(&expo("57.0.30", "0.86.3")), (1, Answer::Ready));
    // no Mate has it: the newest one says why
    assert_eq!(pick(&expo("56.0.0", "0.85.3")), (0, Answer::FullOnly));
    let plain = |f: &Folder| {
        f.file(
            "package.json",
            r#"{"dependencies":{"react-native":"0.86.0"}}"#,
        )
        .package("react-native", "0.86.0");
    };
    assert_eq!(pick(&plain), (1, Answer::Ready));
    // a web project opens in both: the newest
    let web = |f: &Folder| {
        f.file("index.html", "<p>hi</p>");
    };
    assert_eq!(pick(&web), (0, Answer::Ready));
}

/// MATE-093: a missing view is said more strongly than a missing function; MATE-071: a package that
/// only another used package needs counts as used.
#[test]
fn missing_views_are_named_with_the_way_out() {
    let f = Folder::new("rn-views");
    react_native(&f, "0.88.1", r#","chart-lite":"2.0.0","charts":"1.0.0""#);
    f.package("chart-lite", "2.0.0")
        .file("node_modules/chart-lite/android/build.gradle", "")
        .file(
            "node_modules/chart-lite/android/src/main/java/ChartManager.kt",
            "class ChartManager : SimpleViewManager<ChartView>()",
        )
        .file(
            "node_modules/charts/package.json",
            r#"{"name":"charts","version":"1.0.0","peerDependencies":{"chart-lite":"*"}}"#,
        )
        .file("App.tsx", "import { Pie } from 'charts/pie';");
    let r = check(&f.0, &with());
    expect(
        "views",
        &r,
        "react-native",
        Answer::CustomMate,
        &["views-missing"],
    );
    let t = &r.reasons[0].text;
    assert!(
        t.starts_with("This project uses parts that TUMR Mate does not have: chart-lite 2.0.0. Where they belong, the screen stays empty or the project stops. Run it as its own app instead: tumr run \""),
        "{t}"
    );
}

/// MATE-069: what the libraries bring along is in the manifest of the last build.
#[test]
fn libraries_that_start_themselves_are_found_after_a_build() {
    let merged = |entries: &str| {
        format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application>
<provider android:name="androidx.startup.InitializationProvider"><meta-data android:name="androidx.emoji2.text.EmojiCompatInitializer" android:value="androidx.startup" />{entries}</provider>
<provider android:name="androidx.core.content.FileProvider" />
</application></manifest>"#
        )
    };
    let work = r#"<meta-data android:name="androidx.work.WorkManagerInitializer" android:value="androidx.startup" />"#;
    let other =
        r#"<meta-data android:name="com.other.sdk.Starter" android:value="androidx.startup" />"#;
    let place =
        "app/build/intermediates/merged_manifests/debug/processDebugManifest/AndroidManifest.xml";
    for (name, entries, finds) in [
        ("nothing that matters", "", None),
        ("WorkManager", work, Some("androidx.work:work-runtime")),
        ("unknown", other, Some("Starter")),
    ] {
        let f = Folder::new("merged");
        f.file("settings.gradle.kts", "include(\":app\")")
            .file(
                "app/build.gradle.kts",
                "plugins { id(\"com.android.application\") }",
            )
            .file(
                "app/src/main/AndroidManifest.xml",
                &manifest("MainActivity", "", ""),
            );
        assert_eq!(check(&f.0, &with()).answer, Answer::Ready, "not built yet");
        f.file(place, &merged(entries));
        let r = check(&f.0, &with());
        let what: Vec<&str> = r
            .reasons
            .iter()
            .flat_map(|r| r.what.iter().map(String::as_str))
            .collect();
        assert_eq!(what, finds.as_slice(), "{name}");
        // MATE-073: nothing would tell while the project runs
        assert!(r.reasons.iter().all(|r| r.silent), "{name}");
        // React Native and Flutter projects: only the known ones
        let f = Folder::new("merged-rn");
        react_native(&f, "0.88.1", "");
        f.file(
            &format!("android/{place}"),
            &merged(&format!("{work}{other}")),
        );
        let r = check(&f.0, &with());
        assert_eq!(r.reasons[0].what, ["androidx.work:work-runtime"]);
    }
}
