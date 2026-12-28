//! TMW-02: what of a project will not work in Preview? Reads files; builds and runs nothing.
//!
//! Prototype and measured answers: POC-14 (31 projects) and POC-18 (real ones). "Ready" means
//! that nothing was found, not that nothing can be missing: TMW-09 watches while a project runs.
//! What the check cannot read never counts as "Ready".

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const ANDROID: &str = "http://schemas.android.com/apk/res/android";
/// Preview needs Android 11.
const PREVIEW_API: u32 = 30;
/// Folders that are tools' output, tests, or another platform.
const SKIP: &[&str] = &[
    "node_modules",
    "build",
    "dist",
    ".gradle",
    ".dart_tool",
    ".expo",
    ".git",
    ".cxx",
    ".kotlin",
    "ios",
    "test",
    "androidTest",
    "__tests__",
];
/// Larger source files are bundles, not code somebody wrote.
const LARGEST: u64 = 2 << 20;

#[derive(Debug, Deserialize)]
struct Rules {
    features: BTreeMap<String, Feature>,
    dependencies: BTreeMap<String, String>,
    web: BTreeMap<String, String>,
    parts_of_a_whole_app: BTreeSet<String>,
    /// MATE-069: parts of libraries in a built app that Android starts by itself.
    self_starting: BTreeMap<String, String>,
    /// The beginnings of names that do the same and that nothing depends on in Preview.
    start_themselves_without_harm: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Feature {
    route: Route,
    text: String,
    proven: bool,
    #[serde(default)]
    silent: bool,
}

/// Where a feature leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    /// Opens in Preview; this one thing does not work there.
    Limited,
    /// A custom Mate that contains the project's modules.
    Custom,
    /// Only as its own app.
    Full,
    /// Not on this device at all.
    None,
    /// The files do not say.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    Ready,
    Limited,
    CustomMate,
    FullOnly,
    NotOnThisDevice,
    NotKnownYet,
}

impl Answer {
    /// Whether the project opens in the Mate it was checked against.
    #[must_use]
    pub fn opens(self) -> bool {
        matches!(self, Self::Ready | Self::Limited)
    }
}

/// One thing the check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reason {
    pub feature: String,
    pub route: Route,
    pub what: Vec<String>,
    pub text: String,
    /// Relative to the project, `/`-separated.
    pub file: String,
    /// Whether a test has shown this limit; the others are known from documentation.
    pub proven: bool,
    /// MATE-073: nothing tells when the project meets this limit: it has to be said before.
    pub silent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// `android`, `flutter`, `react-native`, `expo` or `web`.
    pub kind: &'static str,
    pub answer: Answer,
    pub reasons: Vec<Reason>,
}

impl Report {
    /// Built for another React Native, Expo or Flutter than this Mate has.
    #[must_use]
    pub fn other_engine(&self) -> bool {
        self.reasons.iter().any(|r| r.feature == "engine-version")
    }
}

/// What a Mate contains.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Contents {
    /// MATE-139: which of the engines inside one Mate this is: empty for the newest, else the Expo
    /// SDK of the older one (`57`), as Mate is told it.
    #[serde(default)]
    pub engine: String,
    #[serde(rename = "react-native")]
    pub react_native: String,
    pub flutter: String,
    pub modules: BTreeMap<String, String>,
    pub permissions: BTreeSet<String>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/rules.json")).expect("rules.json is tested")
});
#[derive(Debug, Deserialize)]
struct Standards {
    mates: Vec<Standard>,
}

#[derive(Debug, Deserialize)]
struct Standard {
    package: String,
    #[serde(flatten)]
    contents: Contents,
}

static STANDARDS: LazyLock<Standards> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/standard.json")).expect("standard.json is tested")
});

impl Contents {
    /// The standard Mate for the newest Expo SDK.
    #[must_use]
    pub fn standard() -> Self {
        STANDARDS.mates[0].contents.clone()
    }

    /// MATE-139: the engines of the standard Mate this TUMR belongs to, with its package: one per
    /// Expo SDK of the newest two, the newest first.
    #[must_use]
    pub fn standards() -> Vec<(String, Self)> {
        let all = STANDARDS.mates.iter();
        all.map(|m| (m.package.clone(), m.contents.clone()))
            .collect()
    }

    /// An installed Mate: its `assets/native-modules.json`, and the permissions Android lists for
    /// it. What it does not name comes from the standard one.
    #[must_use]
    pub fn installed(modules: &str, permissions: BTreeSet<String>) -> Option<Self> {
        let mut modules: BTreeMap<String, String> = serde_json::from_str(modules).ok()?;
        Some(Self {
            engine: String::new(),
            react_native: modules.remove("react-native")?,
            flutter: modules
                .remove("flutter")
                .unwrap_or_else(|| Self::standard().flutter),
            modules,
            permissions: if permissions.is_empty() {
                Self::standard().permissions
            } else {
                permissions
            },
        })
    }
}

/// AP-05: the Mate a project belongs in: the first of `mates` with the best answer, so the newest
/// one when several can open it (Kotlin, Java, web, Flutter). Returns its place and the report.
/// `None` without any Mate.
#[must_use]
pub fn best(
    folder: &Path,
    mates: &[Contents],
    api: Option<u32>,
    dart: &Dart,
) -> Option<(usize, Report)> {
    let rank = |a: Answer| match a {
        Answer::Ready => 0,
        Answer::Limited => 1,
        Answer::CustomMate => 2,
        Answer::NotKnownYet => 3,
        Answer::FullOnly => 4,
        Answer::NotOnThisDevice => 5,
    };
    mates
        .iter()
        .map(|m| {
            let with = Against {
                mate: m.clone(),
                api,
                dart: dart.clone(),
            };
            check(folder, &with)
        })
        .enumerate()
        // the engine decides first: its version, not a missing module, makes the other Mate the right one
        .min_by_key(|(_, r)| (r.other_engine(), rank(r.answer)))
}

/// A feature's sentence with its names filled in; `None` for an unknown feature.
#[must_use]
pub fn feature_text(feature: &str, what: &str, folder: &str) -> Option<String> {
    let rule = RULES.features.get(feature)?;
    Some(
        rule.text
            .replace("{what}", what)
            .replace("{folder}", &format!("\"{folder}\"")),
    )
}

/// TMW-05: a native part of a project, for a custom Mate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The npm or Dart package.
    pub name: String,
    pub version: String,
    /// Its folder on this PC.
    pub home: PathBuf,
    /// A Flutter plugin; else a module of React Native or Expo.
    pub flutter: bool,
}

impl Part {
    /// Its name in a Mate's `native-modules.json`.
    #[must_use]
    pub fn key(&self) -> String {
        if self.flutter {
            format!("{FLUTTER_PLUGIN}{}", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// Dart and npm have packages with the same name.
const FLUTTER_PLUGIN: &str = "flutter:";

/// Whether a part opens a project made with another version of it, maybe with a word about it.
fn serves(needed: &str, has: &str) -> bool {
    fits(needed, has) || older_patch(needed, has)
}

/// Whether a part has all that a project made with version `needed` of it can ask for.
#[must_use]
pub fn covers(needed: &str, has: &str) -> bool {
    fits(needed, has)
}

/// The versions of the project's engines, as installed: `react`, `react-native` and `expo`.
#[must_use]
pub fn engines(folder: &Path) -> BTreeMap<&'static str, String> {
    ["react", "react-native", "expo"]
        .into_iter()
        .filter_map(|e| Some((e, package_version(&installed(folder, e)?))))
        .collect()
}

/// The native parts this project uses and the Mate does not have, or has in a version that does
/// not fit.
#[must_use]
pub fn missing_parts(folder: &Path, with: &Against) -> Vec<Part> {
    let c = Check {
        folder,
        with,
        found: Vec::new(),
    };
    let all = if folder.join("pubspec.yaml").is_file() {
        c.flutter_plugins()
    } else {
        let deps = names(&json(&folder.join("package.json"))["dependencies"]);
        let expo = deps.contains_key("expo");
        c.native_modules(&deps, expo)
            .into_iter()
            .filter_map(|(name, version)| {
                Some(Part {
                    home: installed(folder, &name)?,
                    name,
                    version,
                    flutter: false,
                })
            })
            .collect()
    };
    all.into_iter()
        .filter(|p| {
            let has = with.mate.modules.get(&p.key());
            !has.is_some_and(|h| fits(&p.version, h))
        })
        .collect()
}

/// What the check needs besides the project.
#[derive(Debug, Clone)]
pub struct Against {
    pub mate: Contents,
    /// The Android version (API level) of the device, when there is one.
    pub api: Option<u32>,
    pub dart: Dart,
}

/// What this PC has for Flutter projects.
#[derive(Debug, Clone, Default)]
pub struct Dart {
    /// Where Dart keeps downloaded packages.
    pub caches: Vec<PathBuf>,
    /// MATE-127: the version of the Flutter that TUMR builds the project with, when it is known. The
    /// project opens only with exactly Mate's: its code and Mate's engine belong together.
    pub flutter: Option<String>,
}

/// A regular expression that is compiled once.
macro_rules! re {
    ($s:literal) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("a fixed expression"));
        &*R
    }};
}

fn read(path: &Path) -> String {
    std::fs::read(path).map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).replace("\r\n", "\n"),
    )
}

fn json(path: &Path) -> Value {
    serde_json::from_str(read(path).trim_start_matches('\u{feff}')).unwrap_or(Value::Null)
}

type Version = (u32, u32, u32);

/// The first version named in a range such as `~58.1.0` or `>=1.2`.
fn version(v: &str) -> Option<Version> {
    let m = re!(r"(\d+)(?:\.(\d+))?(?:\.(\d+))?").captures(v)?;
    let n = |i| m.get(i).map_or(Some(0), |x| x.as_str().parse().ok());
    Some((n(1)?, n(2)?, n(3)?))
}

/// MATE-019: same main version and Mate's not older; below 1.0 the second number counts as the
/// main one.
fn fits(needed: &str, has: &str) -> bool {
    match (version(needed), version(has)) {
        (Some(n), Some(h)) => n.0 == h.0 && (n.0 != 0 || n.1 == h.1) && h >= n,
        _ => false,
    }
}

/// Only the last number differs, and Mate has the older one: a project with a newer patch of the
/// same version. Expo and React Native publish them every few days; a new project with five of
/// them ran in Mate, with live changes (2026-12-25). Said, not refused.
fn older_patch(needed: &str, has: &str) -> bool {
    match (version(needed), version(has)) {
        (Some(n), Some(h)) => (n.0, n.1) == (h.0, h.1) && h.2 < n.2,
        _ => false,
    }
}

/// A Dart or npm range: `>=3.0.0 <4.0.0`, `^3.1.0`, `~3.1.0`, `3.50.0`, `any`.
fn allows(range: &str, has: &str) -> bool {
    let Some(h) = version(has) else { return true };
    re!(r"(>=|<=|>|<|\^|~)?\s*(\d+(?:\.\d+){0,2})")
        .captures_iter(range)
        .all(|c| {
            let Some(v) = version(&c[2]) else { return true };
            let next = if v.0 > 0 {
                (v.0 + 1, 0, 0)
            } else {
                (0, v.1 + 1, 0)
            };
            match c.get(1).map_or("", |o| o.as_str()) {
                ">=" => h >= v,
                "<=" => h <= v,
                ">" => h > v,
                "<" => h < v,
                "^" => h >= v && h < next,
                "~" => h >= v && (h.0, h.1) == (v.0, v.1),
                _ => h == v,
            }
        })
}

/// Code without its comments: templates carry examples in them.
fn code(text: &str) -> String {
    re!(r"(?s)/\*.*?\*/|//[^\n]*")
        .replace_all(text, "")
        .into_owned()
}

/// Files under `dir` for which `wanted` says yes, in a stable order.
fn sources(dir: &Path, wanted: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (name, Ok(kind)) = (e.file_name().to_string_lossy().into_owned(), e.file_type())
            else {
                continue;
            };
            // links are not followed: they could lead out of the project or in a circle
            if kind.is_dir() {
                if !SKIP.contains(&name.as_str()) {
                    open.push(e.path());
                }
            } else if kind.is_file()
                && wanted(&name)
                && e.metadata().is_ok_and(|m| m.len() <= LARGEST)
            {
                found.push(e.path());
            }
        }
    }
    found.sort();
    found
}

struct Check<'a> {
    folder: &'a Path,
    with: &'a Against,
    found: Vec<(String, Vec<String>, PathBuf)>,
}

impl Check<'_> {
    fn add(&mut self, feature: &str, what: impl Into<String>, file: &Path) {
        let what = what.into();
        if let Some(f) = self.found.iter_mut().find(|f| f.0 == feature) {
            if !f.1.contains(&what) {
                f.1.push(what);
            }
        } else {
            self.found
                .push((feature.into(), vec![what], file.to_path_buf()));
        }
    }

    fn has(&self, feature: &str) -> bool {
        self.found.iter().any(|f| f.0 == feature)
    }

    fn report(self, kind: &'static str) -> Report {
        let reasons: Vec<Reason> = self
            .found
            .into_iter()
            .filter_map(|(feature, what, file)| {
                let rule = RULES.features.get(&feature)?;
                let file = file.strip_prefix(self.folder).unwrap_or(&file);
                Some(Reason {
                    route: rule.route,
                    text: feature_text(
                        &feature,
                        &what.join(", "),
                        &self.folder.display().to_string(),
                    )?,
                    proven: rule.proven,
                    silent: rule.silent,
                    file: file.display().to_string().replace('\\', "/"),
                    feature,
                    what,
                })
            })
            .collect();
        let any = |r: Route| reasons.iter().any(|x| x.route == r);
        let answer = if any(Route::None) {
            Answer::NotOnThisDevice
        } else if any(Route::Full) {
            Answer::FullOnly
        } else if any(Route::Unknown) {
            Answer::NotKnownYet
        } else if any(Route::Custom) {
            Answer::CustomMate
        } else if any(Route::Limited) {
            Answer::Limited
        } else {
            Answer::Ready
        };
        Report {
            kind,
            answer,
            reasons,
        }
    }

    // ---- the Android part ---------------------------------------------------------------------

    /// The app's own Android part. `hosted`: Kotlin and Java, whose code runs in Preview. For
    /// React Native and Flutter the Android part stays outside: only what the developer added to
    /// it matters.
    fn android(&mut self, app: &Path, hosted: bool) {
        let main = app.join("src").join("main");
        let path = main.join("AndroidManifest.xml");
        let text = read(&path);
        if let Ok(doc) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) {
            self.manifest(&doc, &path, hosted);
        } else if hosted || path.is_file() {
            self.add("unreadable", "AndroidManifest.xml", &path);
        }
        if !hosted {
            self.own_native(&main);
        }
        self.built(app, &text, hosted);
        for g in ["build.gradle.kts", "build.gradle"] {
            let file = app.join(g);
            let text = with_catalog(app, &code(&read(&file)));
            for (library, feature) in &RULES.dependencies {
                if names_library(&text, library) {
                    self.add(feature, library, &file);
                }
            }
        }
        if hosted {
            self.started_in_mate();
        }
    }

    /// MATE-070: Mate starts the libraries of a hosted app itself. `WorkManager` is tried: what it
    /// has planned waits until the project is open again.
    fn started_in_mate(&mut self) {
        let Some(i) = self.found.iter().position(|f| f.0 == "self-starting") else {
            return;
        };
        let (_, what, file) = self.found.remove(i);
        for w in what {
            if w.starts_with("androidx.work:") {
                self.add("background-work", w, &file);
            } else if !w.starts_with("androidx.lifecycle:") {
                self.add("started-library", w, &file);
            }
        }
    }

    /// MATE-069: the last build's own manifest also has what the libraries added, and the libraries
    /// of the libraries: those that Android starts by itself. `own`: the project's manifest.
    fn built(&mut self, app: &Path, own: &str, hosted: bool) {
        let Some(path) = merged_manifest(app) else {
            return;
        };
        let text = read(&path);
        let Ok(doc) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) else {
            return;
        };
        let starts: Vec<String> = doc
            .descendants()
            .filter(|n| n.has_tag_name("provider"))
            .flat_map(|p| {
                let initializers: Vec<String> = p
                    .children()
                    .filter(|m| m.attribute((ANDROID, "value")) == Some("androidx.startup"))
                    .map(|m| name_of(&m))
                    .collect();
                if name_of(&p) == "androidx.startup.InitializationProvider" {
                    initializers
                } else {
                    vec![name_of(&p)]
                }
            })
            .collect();
        for name in starts {
            if let Some(library) = RULES.self_starting.get(&name) {
                self.add("self-starting", library, &path);
            } else if hosted
                // React Native, Expo and Flutter bring theirs along; Mate has them too
                && !own.contains(&short(&name))
                && !name.contains("FileProvider")
                && !RULES
                    .start_themselves_without_harm
                    .iter()
                    .any(|h| name.starts_with(h.as_str()))
            {
                self.add("self-starting", short(&name), &path);
            }
        }
    }

    /// MATE-071: whether the project's code or resources name this class anywhere but where it is
    /// declared.
    fn is_named(&self, class: &str) -> bool {
        let word = Regex::new(&format!(r"\b{}\b", regex::escape(class))).expect("escaped");
        let own = Regex::new(&format!(
            r"\b(class|object|interface)\s+{}\b",
            regex::escape(class)
        ))
        .expect("escaped");
        let wanted = |n: &str| {
            n != "AndroidManifest.xml" && [".kt", ".java", ".xml"].iter().any(|e| n.ends_with(e))
        };
        sources(self.folder, &wanted).iter().any(|f| {
            let text = code(&read(f));
            word.is_match(&own.replace_all(&text, ""))
        })
    }

    fn manifest(&mut self, doc: &roxmltree::Document, path: &Path, hosted: bool) {
        let all = |tag: &'static str| {
            doc.descendants()
                .filter(move |n| n.has_tag_name(tag))
                .collect::<Vec<_>>()
        };
        let mut launcher = None;
        for e in all("activity").into_iter().chain(all("activity-alias")) {
            let starts = e.descendants().any(|c| {
                c.has_tag_name("category") && name_of(&c) == "android.intent.category.LAUNCHER"
            });
            if starts {
                // an alias only gives another activity a second icon
                let target = e
                    .attribute((ANDROID, "targetActivity"))
                    .map_or_else(|| name_of(&e), str::to_string);
                launcher = Some(short(&target));
            } else if hosted {
                // MATE-023: ordinary ones open; Mate cannot give them a task or a process
                let own = |a: &str| e.attribute((ANDROID, a)).unwrap_or_default().to_string();
                let alone = own("launchMode").starts_with("singleTask")
                    || own("launchMode").starts_with("singleInstance")
                    || !own("process").is_empty();
                let name = short(&name_of(&e));
                let outside = e.children().any(|c| c.has_tag_name("intent-filter"));
                if alone && (outside || self.is_named(&name)) {
                    self.add("activities", name, path);
                }
            }
            for d in e.descendants().filter(|d| d.has_tag_name("data")) {
                if let Some(s) = d.attribute((ANDROID, "scheme")) {
                    self.add("links", format!("{s}://"), path);
                }
            }
        }
        for (tag, feature) in [
            ("service", "services"),
            ("receiver", "receivers"),
            ("provider", "providers"),
        ] {
            for e in all(tag) {
                self.add(feature, short(&name_of(&e)), path);
            }
        }
        for e in all("uses-permission") {
            let p = name_of(&e);
            // a service's own permission says nothing beside the service
            let of_service = p.contains(".FOREGROUND_SERVICE") && self.has("services");
            // meant for older Android versions only; Android leaves it out here, also for Mate
            let old = e
                .attribute((ANDROID, "maxSdkVersion"))
                .and_then(|m| m.parse::<u32>().ok())
                .zip(self.with.api)
                .is_some_and(|(max, api)| max < api);
            if !p.is_empty() && !self.with.mate.permissions.contains(&p) && !of_service && !old {
                self.add("permissions", short(&p), path);
            }
        }
        let own = re!(r"^(flutterEmbedding|io\.flutter|expo\.modules|com\.facebook)");
        for e in all("meta-data") {
            let in_app = e.parent().is_some_and(|p| p.has_tag_name("application"));
            let n = name_of(&e);
            if in_app && !own.is_match(&n) {
                self.add("manifest-values", n, path);
            }
        }
        if let Some(l) = launcher.filter(|_| hosted) {
            // an icon through an alias: the activity behind it is the first screen, not one more
            for f in &mut self.found {
                if f.0 == "activities" {
                    f.1.retain(|w| *w != l);
                }
            }
            self.found.retain(|f| !f.1.is_empty());
        }
    }

    /// Android code the developer added to a React Native or Flutter project.
    fn own_native(&mut self, main: &Path) {
        let native = |n: &str| {
            [".kt", ".java", ".cpp"].iter().any(|e| n.ends_with(e))
                // written by Flutter
                && n != "GeneratedPluginRegistrant.java"
        };
        for f in sources(main, &native) {
            let name = short_file(&f);
            let template = re!(r"^Main(Activity|Application)\.").is_match(&name);
            let adds = re!(r"MethodChannel|EventChannel|addPackage|\badd\(\s*\w+Package\(");
            if !template || adds.is_match(&code(&read(&f))) {
                self.add("own-native", name, &f);
            }
        }
    }

    // ---- React Native and Expo ----------------------------------------------------------------

    fn javascript(&mut self, deps: &BTreeMap<String, String>, expo: bool) {
        let file = self.folder.join("package.json");
        // the installed version runs, unless package.json asks for another one: then the next
        // `npm install` brings that one
        let real = |name: &str| {
            let wanted = deps.get(name).cloned().unwrap_or_default();
            let plain = !wanted.contains(['|', '*', 'x', ' ']) && version(&wanted).is_some();
            installed(self.folder, name)
                .map(|p| package_version(&p))
                .filter(|has| !plain || allows(&wanted, has))
                .unwrap_or(wanted)
        };
        let (rn, sdk) = (real("react-native"), real("expo"));
        let mate = self.with.mate.clone();
        let same_minor =
            version(&rn).map(|v| (v.0, v.1)) == version(&mate.react_native).map(|v| (v.0, v.1));
        let mut unclear = Vec::new();
        if version(&rn).is_none() {
            unclear.push("react-native");
        } else if !same_minor || !fits(&rn, &mate.react_native) {
            let what = format!("React Native {rn}, Mate has {}", mate.react_native);
            let how = if older_patch(&rn, &mate.react_native) {
                "older-patch"
            } else {
                "engine-version"
            };
            self.add(how, what, &file);
        }
        if expo {
            let has = mate.modules.get("expo").map_or("none", String::as_str);
            if version(&sdk).is_none() {
                unclear.push("expo");
            } else if version(&sdk).map(|v| v.0) != version(has).map(|v| v.0) {
                self.add(
                    "engine-version",
                    format!("Expo {sdk}, Mate has {has}"),
                    &file,
                );
            }
        }
        let missing: Vec<&String> = deps
            .keys()
            .filter(|d| installed(self.folder, d).is_none())
            .collect();
        if let Some(first) = missing.first() {
            let what = format!("{} of {}, for example {first}", missing.len(), deps.len());
            self.add("packages-missing", what, &file);
            return;
        }
        for u in unclear {
            self.add("unreadable", format!("the version of {u}"), &file);
        }
        self.modules(deps, expo, &file);
        for d in deps.keys() {
            if let Some(feature) = RULES.dependencies.get(d) {
                self.add(feature, d, &file);
            }
        }
        // Mate's camera has no code scanner: it would be Google's ML Kit
        if deps.contains_key("expo-camera") {
            let code = Imports::of(self.folder).code.unwrap_or_default();
            let scans = ["onBarcodeScanned", "launchScanner", "scanFromURLAsync"];
            if let Some(s) = scans.iter().find(|s| code.contains(**s)) {
                self.add("barcode-scanner", *s, &file);
            }
        }
        let app = self.folder.join("app.json");
        let config = &json(&app)["expo"];
        if let Some(s) = first_text(&config["scheme"]) {
            self.add("links", format!("{s}://"), &app);
        }
        for p in config["android"]["permissions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let p = p.as_str().unwrap_or_default();
            let full = if p.contains('.') {
                p.to_string()
            } else {
                format!("android.permission.{p}")
            };
            if !p.is_empty() && !mate.permissions.contains(&full) {
                self.add("permissions", short(p), &app);
            }
        }
        // Expo writes app.json into the Android folder itself: do not report that twice
        if !expo {
            self.android(&self.folder.join("android").join("app"), false);
        }
    }

    /// The native modules the project's code uses, with their versions.
    fn native_modules(
        &self,
        deps: &BTreeMap<String, String>,
        expo: bool,
    ) -> BTreeMap<String, String> {
        let mut native = if expo {
            expo_modules(self.folder, deps)
        } else {
            configured_libraries(self.folder)
        };
        for d in deps.keys() {
            let Some(home) = installed(self.folder, d) else {
                continue;
            };
            let gradle = |g: &str| home.join("android").join(g).is_file();
            if !matches!(d.as_str(), "react-native" | "expo")
                && (gradle("build.gradle") || gradle("build.gradle.kts"))
            {
                native
                    .entry(d.clone())
                    .or_insert_with(|| package_version(&home));
            }
        }
        let imports = Imports::of(self.folder);
        native.retain(|name, _| {
            !RULES.parts_of_a_whole_app.contains(name)
                // MATE-071: only in package.json: Preview runs the code, and the code never asks for it
                && (!deps.contains_key(name) || imports.reach(self.folder, deps, name))
        });
        native
    }

    /// The project's native modules against Mate's.
    fn modules(&mut self, deps: &BTreeMap<String, String>, expo: bool, file: &Path) {
        for (name, has) in self.native_modules(deps, expo) {
            match self.with.mate.modules.get(&name).cloned() {
                None => {
                    // MATE-093: a missing function fails when it is called; a missing view leaves a
                    // hole in the screen or ends the project
                    let views = installed(self.folder, &name).is_some_and(|h| has_views(&h));
                    if views {
                        self.add("views-missing", format!("{name} {has}"), file);
                    } else {
                        self.add("module-missing", format!("{name} {has}"), file);
                    }
                }
                Some(m) if !fits(&has, &m) => {
                    self.add(
                        if older_patch(&has, &m) {
                            "older-patch"
                        } else {
                            "module-version"
                        },
                        format!("{name} {has}, Mate has {m}"),
                        file,
                    );
                }
                Some(_) => {}
            }
        }
    }

    // ---- Flutter ------------------------------------------------------------------------------

    /// The packages of a Flutter project with code for Android.
    fn flutter_plugins(&self) -> Vec<Part> {
        let text = read(&self.folder.join("pubspec.yaml"));
        let (root, lock, used) = dart_lock(self.folder, &text);
        dart_packages(&root, &text, &lock, &self.with.dart.caches)
            .into_iter()
            .filter(|(name, _)| used.as_ref().is_none_or(|u| u.contains(name)))
            .filter_map(|(name, home)| {
                let home = home?;
                let spec = read(&home.join("pubspec.yaml"));
                has_android_code(&spec).then(|| Part {
                    version: re!(r"(?m)^version:\s*([\d.]+)")
                        .captures(&spec)
                        .map_or_else(|| "0.0.0".into(), |v| v[1].to_string()),
                    name,
                    home,
                    flutter: true,
                })
            })
            .collect()
    }

    fn flutter(&mut self) {
        let file = self.folder.join("pubspec.yaml");
        let text = read(&file);
        let has = self.with.mate.flutter.clone();
        let fvm = self.folder.join(".fvmrc");
        let pinned = re!(r#""flutter(?:SdkVersion)?"\s*:\s*"([\d.]+)""#)
            .captures(&read(&fvm))
            .map(|c| c[1].to_string());
        let wanted = re!(r"(?m)^environment:[^\n]*\n((?:[ \t]+[^\n]*\n|\n)*)")
            .captures(&format!("{text}\n"))
            .and_then(|c| {
                re!(r"(?m)^\s+flutter:\s*([^\n#]+)")
                    .captures(&c[1])
                    .map(|f| f[1].trim().trim_matches(['"', '\'']).to_string())
            });
        // what builds the project decides, also where the project names another one
        let here = self.with.dart.flutter.clone();
        let here = here.filter(|h| version(h) != version(&has));
        match (pinned, wanted) {
            (Some(p), _) if version(&p) != version(&has) => {
                self.add(
                    "engine-version",
                    format!("Flutter {p}, Mate has {has}"),
                    &fvm,
                );
            }
            (None, Some(w)) if !allows(&w, &has) => {
                self.add(
                    "engine-version",
                    format!("Flutter {w}, Mate has {has}"),
                    &file,
                );
            }
            _ => {
                if let Some(here) = here {
                    self.add(
                        "engine-version",
                        format!("Flutter {here}, which is on this PC; Mate has {has}"),
                        &file,
                    );
                }
            }
        }
        let (root, lock, used) = dart_lock(self.folder, &text);
        if lock.is_empty() {
            self.add("packages-missing", "no pubspec.lock", &file);
        }
        for p in self.flutter_plugins() {
            match self.with.mate.modules.get(&p.key()) {
                Some(m) if version(m) == version(&p.version) => {}
                // a plugin's Dart and Android sides belong together, also between two patches
                Some(m) if serves(&p.version, m) => {
                    let what = format!("{} {}, Mate has {m}", p.name, p.version);
                    self.add("plugin-version", what, &file);
                }
                Some(m) => {
                    let what = format!("{} {}, Mate has {m}", p.name, p.version);
                    self.add("module-version", what, &file);
                }
                None => self.add("module-missing", &p.name, &file),
            }
        }
        let mut gone = Vec::new();
        let all = dart_packages(&root, &text, &lock, &self.with.dart.caches);
        for (name, home) in all
            .into_iter()
            .filter(|(name, _)| used.as_ref().is_none_or(|u| u.contains(name)))
        {
            if home.is_none() {
                gone.push(name);
                continue;
            }
            if let Some(feature) = RULES.dependencies.get(&name) {
                self.add(feature, &name, &file);
            }
        }
        if let Some(first) = gone.first() {
            let what = format!("{} not downloaded, for example {first}", gone.len());
            self.add("packages-missing", what, &file);
        }
        self.android(&self.folder.join("android").join("app"), false);
    }

    // ---- web ----------------------------------------------------------------------------------

    fn web(&mut self) {
        let rules: Vec<(Regex, &String)> = RULES
            .web
            .iter()
            .filter_map(|(p, f)| Some((Regex::new(p).ok()?, f)))
            .collect();
        let page = |n: &str| {
            [
                ".js", ".mjs", ".ts", ".tsx", ".jsx", ".html", ".vue", ".svelte",
            ]
            .iter()
            .any(|e| n.ends_with(e))
        };
        for f in sources(self.folder, &page) {
            let text = read(&f);
            for (pattern, feature) in &rules {
                if let Some(m) = pattern.find(&text) {
                    self.add(feature, m.as_str(), &f);
                }
            }
        }
    }
}

fn name_of(n: &roxmltree::Node) -> String {
    n.attribute((ANDROID, "name"))
        .unwrap_or_default()
        .to_string()
}

/// `com.x.MainActivity$Notes` → `Notes`.
fn short(name: &str) -> String {
    name.rsplit(['.', '$']).next().unwrap_or(name).to_string()
}

fn short_file(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn first_text(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v.as_array()?.first()?.as_str())
}

/// The build file, with the names from the version catalog (`libs.androidx.work.runtime`)
/// written out.
fn with_catalog(app: &Path, text: &str) -> String {
    let mut out = text.to_string();
    for up in [Some(app), app.parent()].into_iter().flatten() {
        let toml = read(&up.join("gradle").join("libs.versions.toml"));
        let one = re!(r#"(?m)^([\w.-]+)\s*=\s*\{[^}\n]*?module\s*=\s*"([^"]+)""#);
        let two = re!(
            r#"(?m)^([\w.-]+)\s*=\s*\{[^}\n]*?group\s*=\s*"([^"]+)"[^}\n]*?name\s*=\s*"([^"]+)""#
        );
        let named = one
            .captures_iter(&toml)
            .map(|c| (c[1].to_string(), c[2].to_string()))
            .chain(
                two.captures_iter(&toml)
                    .map(|c| (c[1].to_string(), format!("{}:{}", &c[2], &c[3]))),
            );
        for (alias, module) in named {
            let used = format!("libs.{}", alias.replace(['-', '_'], "."));
            // `libs.a.b` is not `libs.a.b.c`
            let whole = text.match_indices(&used).any(|(i, _)| {
                !text[i + used.len()..]
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
            });
            if whole {
                out.push('\n');
                out.push_str(&module);
            }
        }
    }
    out
}

/// Whether a build file names this library: `play-services-auth` is not `play-services-auth-api-phone`.
/// A rule that ends in `-` stands for every library that begins so.
fn names_library(text: &str, library: &str) -> bool {
    text.match_indices(library).any(|(i, _)| {
        library.ends_with('-')
            || !text[i + library.len()..]
                .starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    })
}

/// Where Node.js would find a package: `node_modules` here or in a folder above.
fn installed(from: &Path, name: &str) -> Option<PathBuf> {
    from.ancestors()
        .map(|d| d.join("node_modules").join(name))
        .find(|p| p.join("package.json").is_file())
}

fn package_version(home: &Path) -> String {
    json(&home.join("package.json"))["version"]
        .as_str()
        .unwrap_or("?")
        .to_string()
}

fn names(v: &Value) -> BTreeMap<String, String> {
    v.as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// Expo links its modules also when only another package needs them: every package that can be
/// reached and has an `expo-module.config.json` for Android.
fn expo_modules(folder: &Path, deps: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut open: VecDeque<(PathBuf, String)> = deps
        .keys()
        .map(|d| (folder.to_path_buf(), d.clone()))
        .collect();
    while let Some((from, name)) = open.pop_front() {
        let Some(home) = installed(&from, &name) else {
            continue;
        };
        let real = std::fs::canonicalize(&home).unwrap_or(home);
        if !seen.insert(real.clone()) {
            continue;
        }
        let config = json(&real.join("expo-module.config.json"));
        let android = config["platforms"]
            .as_array()
            .is_some_and(|p| p.iter().any(|x| x == "android"));
        if android {
            // the package nearest to the project wins, as in Expo
            found
                .entry(name.clone())
                .or_insert_with(|| package_version(&real));
        }
        let package = json(&real.join("package.json"));
        for list in ["dependencies", "peerDependencies"] {
            for d in names(&package[list]).into_keys() {
                open.push_back((real.clone(), d));
            }
        }
    }
    found
}

/// The packages the project's own JavaScript names.
struct Imports {
    /// `None`: no code was found, so nothing can be said about it.
    code: Option<String>,
}

impl Imports {
    fn of(folder: &Path) -> Self {
        let script = |n: &str| {
            [".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs"]
                .iter()
                .any(|e| n.ends_with(e))
        };
        let files = sources(folder, &script);
        let text = files.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n");
        Self {
            code: (!files.is_empty()).then_some(text),
        }
    }

    fn names(&self, package: &str) -> bool {
        self.code.as_ref().is_none_or(|t| {
            t.match_indices(package).any(|(i, _)| {
                t[..i].ends_with(['"', '\'', '`'])
                    && t[i + package.len()..].starts_with(['"', '\'', '`', '/'])
            })
        })
    }

    /// Whether the code names the package, or another package of the project that needs it.
    fn reach(&self, folder: &Path, deps: &BTreeMap<String, String>, package: &str) -> bool {
        self.names(package)
            || deps.keys().filter(|d| *d != package).any(|d| {
                let Some(home) = installed(folder, d) else {
                    return false;
                };
                let p = json(&home.join("package.json"));
                ["dependencies", "peerDependencies"]
                    .iter()
                    .any(|l| p[*l].get(package).is_some())
                    && self.names(d)
            })
    }
}

/// Whether a library brings views of its own: named so in its description for React Native's code
/// generator, or in its Android code.
fn has_views(home: &Path) -> bool {
    if json(&home.join("package.json"))["codegenConfig"]["type"] == "components" {
        return true;
    }
    let native = |n: &str| [".kt", ".java"].iter().any(|e| n.ends_with(e));
    sources(&home.join("android"), &native).iter().any(|f| {
        let text = code(&read(f));
        re!(r"\b(Simple)?View(Group)?Manager\b|\bBaseViewManager\b|\bView\(\s*\w+::class")
            .is_match(&text)
    })
}

/// The merged manifest of the module's last debug build, unless its build script is newer. Flutter
/// builds into the project's own `build` folder.
fn merged_manifest(app: &Path) -> Option<PathBuf> {
    let time = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    let name = app.file_name()?;
    let flutter = app.parent()?.parent().map(|p| p.join("build").join(name));
    let mut found: Vec<PathBuf> = Vec::new();
    for build in [Some(app.join("build")), flutter].into_iter().flatten() {
        for kind in ["merged_manifests", "merged_manifest"] {
            let mut open = vec![build.join("intermediates").join(kind)];
            while let Some(d) = open.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let p = e.path();
                    let n = short_file(&p).to_lowercase();
                    if p.is_dir() && !n.contains("release") {
                        open.push(p);
                    } else if n == "androidmanifest.xml" {
                        found.push(p);
                    }
                }
            }
        }
    }
    let newest = found.into_iter().max_by_key(|p| time(p))?;
    let script = ["build.gradle.kts", "build.gradle"]
        .iter()
        .filter_map(|g| time(&app.join(g)))
        .max();
    (time(&newest) >= script).then_some(newest)
}

/// Libraries named in `react-native.config.js`: the example app inside a library's repository
/// links the library itself that way (POC-18). The file is code, so only its usual form is read:
/// `root: path.join(__dirname, '..')`.
fn configured_libraries(folder: &Path) -> BTreeMap<String, String> {
    let text = code(&read(&folder.join("react-native.config.js")));
    re!(r"root:\s*(?:path\.)?(?:join|resolve)\(\s*__dirname\s*((?:,\s*['\x22][^'\x22]*['\x22]\s*)*),?\s*\)")
        .captures_iter(&text)
        .filter_map(|c| {
            let mut root = folder.to_path_buf();
            for p in re!(r"['\x22]([^'\x22]*)['\x22]").captures_iter(&c[1]) {
                root.push(&p[1]);
            }
            root.join("android").is_dir().then_some(())?;
            let name = json(&root.join("package.json"))["name"].as_str()?.to_string();
            Some((name, package_version(&root)))
        })
        .collect()
}

/// Whether a Dart package has code for Android: some plugins have only a Dart class there.
fn has_android_code(pubspec: &str) -> bool {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut lines = pubspec
        .lines()
        .skip_while(|l| !l.starts_with("flutter:"))
        .skip_while(|l| l.trim() != "android:");
    let Some(head) = lines.next() else {
        return false;
    };
    lines
        .take_while(|l| l.trim().is_empty() || indent(l) > indent(head))
        .any(|l| {
            let l = l.trim();
            l.starts_with("ffiPlugin: true")
                || (l.starts_with("pluginClass:") && l != "pluginClass: none")
        })
}

/// The lock file of a Flutter project and its folder. The members of a Dart workspace share one, in
/// a folder above; then also the packages this member needs, from the graph `pub get` writes.
fn dart_lock(folder: &Path, pubspec: &str) -> (PathBuf, String, Option<BTreeSet<String>>) {
    let own = read(&folder.join("pubspec.lock"));
    if !own.is_empty() || !re!(r"(?m)^resolution:\s*workspace").is_match(pubspec) {
        return (folder.to_path_buf(), own, None);
    }
    let Some(root) = folder
        .ancestors()
        .skip(1)
        .find(|d| d.join("pubspec.lock").is_file())
    else {
        return (folder.to_path_buf(), own, None);
    };
    let graph = json(&root.join(".dart_tool").join("package_graph.json"));
    let needs: BTreeMap<&str, Vec<&str>> = graph["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let all = p["dependencies"].as_array().into_iter().flatten();
            Some((p["name"].as_str()?, all.filter_map(Value::as_str).collect()))
        })
        .collect();
    let name = re!(r"(?m)^name:\s*(\w+)")
        .captures(pubspec)
        .map_or("", |c| c.get(1).map_or("", |m| m.as_str()));
    let mut used = BTreeSet::new();
    let mut open = vec![name];
    while let Some(p) = open.pop() {
        if used.insert(p.to_string()) {
            open.extend(needs.get(p).into_iter().flatten());
        }
    }
    let used = needs.contains_key(name).then_some(used);
    (root.to_path_buf(), read(&root.join("pubspec.lock")), used)
}

/// Every package of a Flutter project and its folder; `None`: not downloaded.
fn dart_packages(
    folder: &Path,
    pubspec: &str,
    lock: &str,
    caches: &[PathBuf],
) -> Vec<(String, Option<PathBuf>)> {
    if lock.is_empty() {
        // only what the project keeps beside itself
        return re!(r"(?m)^  (\w+):\n\s+path:\s*(\S+)")
            .captures_iter(pubspec)
            .map(|c| {
                let p = folder.join(c[2].trim_matches(['"', '\'']));
                (c[1].to_string(), p.is_dir().then_some(p))
            })
            .collect();
    }
    let field = |body: &str, r: &Regex| r.captures(body).map(|c| c[1].to_string());
    re!(r"(?m)^  (\w+):\n((?:    [^\n]*\n)+)")
        .captures_iter(lock)
        .filter_map(|c| {
            let (name, body) = (c[1].to_string(), &c[2]);
            if body.contains("source: hosted") {
                let v = field(body, re!(r#"version: "([^"]+)""#))?;
                let leaf = format!("{name}-{v}");
                // `hosted/pub.dev/…`; a mirror has a folder of its own
                let home = caches.iter().find_map(|cache| {
                    std::fs::read_dir(cache.join("hosted"))
                        .ok()?
                        .flatten()
                        .map(|host| host.path().join(&leaf))
                        .find(|p| p.is_dir())
                });
                Some((name, home))
            } else if body.contains("source: path") {
                let p = field(body, re!(r#"path: "?([^"\n]+)"?"#))?;
                let p = folder.join(p.replace("\\\\", "\\"));
                Some((name, p.is_dir().then_some(p)))
            } else {
                // the SDK's own packages; one from git cannot be looked into
                body.contains("source: git").then_some((name, None))
            }
        })
        .collect()
}

/// The app modules of a Gradle project, from its settings: they need not be called `app`.
fn app_modules(folder: &Path) -> Vec<PathBuf> {
    if folder.join("src").join("main").is_dir() {
        return vec![folder.to_path_buf()];
    }
    let settings = code(&read(&folder.join("settings.gradle")))
        + &code(&read(&folder.join("settings.gradle.kts")));
    let apps: Vec<PathBuf> = re!(r"['\x22](:[\w:.-]+)['\x22]")
        .captures_iter(&settings)
        .map(|c| folder.join(c[1].trim_matches(':').replace(':', "/")))
        .filter(|m| {
            let build = read(&m.join("build.gradle")) + &read(&m.join("build.gradle.kts"));
            re!(r"com\.android\.application|libs\.plugins\.android\.app").is_match(&build)
        })
        .collect();
    if apps.is_empty() {
        vec![folder.join("app")]
    } else {
        apps
    }
}

/// Checks a project folder.
#[must_use]
pub fn check(folder: &Path, with: &Against) -> Report {
    let mut c = Check {
        folder,
        with,
        found: Vec::new(),
    };
    let package = json(&folder.join("package.json"));
    let (deps, dev) = (
        names(&package["dependencies"]),
        names(&package["devDependencies"]),
    );
    let kind = if folder.join("pubspec.yaml").is_file() {
        c.flutter();
        "flutter"
    } else if deps.contains_key("react-native")
        // a library with its example app names React Native only among its development tools
        || (dev.contains_key("react-native") && folder.join("android").is_dir())
    {
        let expo = deps.contains_key("expo");
        let mut all = dev;
        all.extend(deps);
        c.javascript(&all, expo);
        if expo {
            "expo"
        } else {
            "react-native"
        }
    } else if package.is_object() || folder.join("index.html").is_file() {
        c.web();
        "web"
    } else {
        for m in app_modules(folder) {
            c.android(&m, true);
        }
        "android"
    };
    if let Some(api) = with.api {
        let facts = tumr_resolver::project::read(folder);
        let min = facts
            .android
            .and_then(|a| a.min_sdk)
            .and_then(|m| m.trim().parse::<u32>().ok());
        if min.is_some_and(|m| m > api) {
            c.add("android-version", min.unwrap_or(0).to_string(), folder);
        } else if api < PREVIEW_API {
            c.add("preview-android", api.to_string(), folder);
        }
    }
    c.report(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_versions_follow_the_rule() {
        let f = |a, b| fits(a, b);
        assert!(f("1.0.0", "1.2.0") && f("0.5.0", "0.5.2") && f("~58.0.2", "58.0.16"));
        assert!(!f("1.3.0", "1.2.0") && !f("2.0.0", "1.2.0") && !f("0.4.1", "0.5.0"));
        assert!(!f("workspace:*", "1.0.0"), "unknown is not a fit");
        assert!(older_patch("58.2.4", "58.2.0") && older_patch("0.88.2", "0.88.1"));
        assert!(!older_patch("58.3.0", "58.2.0") && !older_patch("58.2.0", "58.2.0"));
    }

    #[test]
    fn flutter_ranges() {
        let a = |r| allows(r, "3.50.0");
        assert!(a(">=3.0.0 <4.0.0") && a("^3.50.0") && a("any"));
        assert!(!a("3.44.0") && !a(">=3.51.0") && !a(">=3.0.0 <3.50.0"));
    }

    #[test]
    fn an_installed_mate_names_its_own_contents() {
        let c = Contents::installed(
            r#"{"react-native":"0.89.0","expo":"59.0.0","flutter":"3.60.0"}"#,
            BTreeSet::from(["android.permission.CAMERA".to_string()]),
        )
        .unwrap();
        assert_eq!(
            (c.react_native.as_str(), c.flutter.as_str()),
            ("0.89.0", "3.60.0")
        );
        assert_eq!(c.modules.len(), 1, "engines are no modules");
        assert_eq!(c.permissions.len(), 1);
        assert_eq!(Contents::installed("no json", BTreeSet::new()), None);
    }

    #[test]
    fn every_feature_the_code_names_has_a_rule() {
        for f in RULES.dependencies.values().chain(RULES.web.values()) {
            assert!(RULES.features.contains_key(f), "{f}");
        }
        for p in RULES.web.keys() {
            assert!(Regex::new(p).is_ok(), "{p}");
        }
        for (k, f) in &RULES.features {
            assert!(f.text.contains("{what}"), "{k}");
        }
    }
}
