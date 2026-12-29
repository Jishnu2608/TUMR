//! RES-004 / RES-005: turns project facts + Knowledge Pack rules into requirements.
//!
//! The resolver never changes the project. When the project's own pins cannot work together
//! (e.g. the Gradle wrapper is too old for the AGP version), it reports a conflict with an
//! explanation and the source of the rule.
//!
//! Version choice:
//! 1. Hard pins from the project (wrapper, AGP, `compileSdk`, `ndkVersion`, `CMake`, `.fvmrc`,
//!    `engines.node`, Expo SDK).
//! 2. Ranges derived through pack rules (AGP → min JDK, Gradle → max JDK, Expo/RN → min Node).
//! 3. Pack defaults inside that range (JDK 17, Node 24, `google_apis` `x86_64` image, `CMake` 3.22.1).

use std::cmp::Ordering;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::pack::{Agp, Pack};
use crate::project::{Framework, ProjectFacts};
use crate::version::{Range, Version};

/// One thing the project needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    /// Knowledge Pack component id (`jdk`, `android-platform`, `node`, …).
    pub component: String,
    /// Android SDK package path, for SDK components (`platforms/android-36`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Version to install when nothing reusable is found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Lowest acceptable version (for reuse of an existing install).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    /// Highest acceptable major/version (for reuse of an existing install).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
    /// Why it is needed, in plain words.
    pub reason: String,
    /// Source URLs of the rules used.
    pub sources: Vec<String>,
}

/// The project's own pins cannot work together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveConflict {
    pub id: String,
    pub message: String,
    pub hint: String,
    pub sources: Vec<String>,
}

/// Resolver output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub framework: Framework,
    /// Environment profile used for readiness (`android-native`, `flutter-android`, …).
    pub profile: String,
    pub pack_version: String,
    pub requirements: Vec<Requirement>,
    pub conflicts: Vec<ResolveConflict>,
    /// Best-effort choices and values that could not be read.
    pub notes: Vec<String>,
}

struct Ctx<'a> {
    pack: &'a Pack,
    reqs: Vec<Requirement>,
    conflicts: Vec<ResolveConflict>,
    notes: Vec<String>,
}

impl Ctx<'_> {
    fn url(&self, source: &str) -> Vec<String> {
        self.pack
            .sources
            .get(source)
            .map(|s| s.url.clone())
            .into_iter()
            .collect()
    }

    fn need(
        &mut self,
        component: &str,
        package: Option<String>,
        version: Option<String>,
        reason: String,
        sources: Vec<String>,
    ) {
        self.reqs.push(Requirement {
            component: component.into(),
            package,
            version,
            min: None,
            max: None,
            reason,
            sources,
        });
    }

    fn conflict(&mut self, id: &str, message: String, hint: String, sources: Vec<String>) {
        self.conflicts.push(ResolveConflict {
            id: id.into(),
            message,
            hint,
            sources,
        });
    }
}

fn eq(a: &Version, b: &Version) -> bool {
    a.cmp(b) == Ordering::Equal
}

/// AGP rule for a version: same major.minor line, else the newest older line (best effort).
fn agp_rule<'p>(pack: &'p Pack, agp: &Version) -> (Option<&'p Agp>, bool) {
    let line = Version(agp.0.iter().take(2).copied().collect());
    let mut rules: Vec<(&Agp, Version)> = pack
        .agp
        .iter()
        .filter_map(|r| Some((r, Version::parse(&r.agp)?)))
        .collect();
    rules.sort_by(|a, b| a.1.cmp(&b.1));
    if let Some((r, _)) = rules.iter().find(|(_, v)| eq(v, &line)) {
        return (Some(r), true);
    }
    (
        rules.iter().rev().find(|(_, v)| *v < line).map(|(r, _)| *r),
        false,
    )
}

/// Newest rule at or below `agp` that names a default (build-tools / NDK).
fn agp_default<'p>(
    pack: &'p Pack,
    agp: &Version,
    field: impl Fn(&Agp) -> Option<&String>,
) -> Option<(&'p Agp, String)> {
    let line = Version(agp.0.iter().take(2).copied().collect());
    pack.agp
        .iter()
        .filter_map(|r| Some((r, Version::parse(&r.agp)?, field(r)?.clone())))
        .filter(|(_, v, _)| *v <= line)
        .max_by(|a, b| a.1.cmp(&b.1))
        .map(|(r, _, d)| (r, d))
}

/// Why the build-tools version is needed (AUD-P3-33): the project's AGP, and the AGP line the
/// default was recorded for when that is an older one.
fn build_tools_reason(project_agp: &str, rule_agp: &str) -> String {
    let line = |v: &str| v.split('.').take(2).collect::<Vec<_>>().join(".");
    if line(project_agp) == line(rule_agp) {
        format!("default build-tools of AGP {project_agp} (AGP downloads it if missing)")
    } else {
        format!(
            "default build-tools of AGP {project_agp} (the same as AGP {rule_agp}, the newest line recorded; AGP downloads it if missing)"
        )
    }
}

/// TB-35: lowest JDK of the Android Gradle plugin before 7.0 (3.x and 4.x run on Java 8;
/// <https://developer.android.com/build/releases/past-releases/agp-7-0-0-release-notes>).
const OLD_AGP_MIN_JDK: u32 = 8;

/// TB-35: the default build-tools of AGP lines before 7.0 (AGP release notes), for old projects
/// the Knowledge Pack has no rule for.
fn old_agp_build_tools(agp: &Version) -> Option<&'static str> {
    let line = (agp.0.first().copied()?, agp.0.get(1).copied().unwrap_or(0));
    Some(match line {
        (4, 2) => "30.0.2",
        (4, 0 | 1) => "29.0.2",
        (3, 2..=6) => "28.0.3",
        (3, 1) => "27.0.3",
        _ => return None,
    })
}

/// Highest Java version a Gradle version can run on.
fn max_java_for_gradle(pack: &Pack, gradle: &Version) -> Option<u32> {
    pack.gradle_java
        .iter()
        .filter(|r| Version::parse(&r.min_gradle).is_some_and(|m| m <= *gradle))
        .map(|r| r.java)
        .max()
}

/// SDK package for a platform API level (`36` → `platforms/android-36`; overrides from the pack).
#[must_use]
pub fn platform_package(pack: &Pack, api: &str) -> String {
    pack.defaults
        .platform_package_overrides
        .get(api)
        .cloned()
        .unwrap_or_else(|| format!("platforms/android-{api}"))
}

/// OPT-103: the oldest Android whose image is good enough for a web project: Chrome 113 of the
/// API 34 image knows today's CSS and JavaScript (Vite's default target is Chrome 107).
const WEB_LOWEST_API: &str = "34";

/// System image package for an API level, using the same `android-<n>` name as the platform.
#[must_use]
pub fn system_image_package(pack: &Pack, api: &str) -> String {
    let platform = platform_package(pack, api);
    let name = platform.trim_start_matches("platforms/");
    format!(
        "system-images/{name}/{}/{}",
        pack.defaults.system_image_tag, pack.defaults.system_image_abi
    )
}

fn profile(framework: Framework) -> &'static str {
    match framework {
        Framework::Flutter => "flutter-android",
        Framework::ReactNative => "react-native-android",
        Framework::Expo => "expo-go",
        Framework::Web => "web-mobile",
        Framework::AndroidNative | Framework::Unknown => "android-native",
    }
}

/// C-22: the reason text of packages planned from the Knowledge Pack's Expo table.
const EXPO_FROM_PACK: &str =
    "from the Knowledge Pack: the app's npm packages are not installed yet";

/// Resolves what a project needs.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn resolve(facts: &ProjectFacts, pack: &Pack) -> Resolution {
    let mut c = Ctx {
        pack,
        reqs: Vec::new(),
        conflicts: Vec::new(),
        notes: facts.notes.clone(),
    };
    let mut preview_api: Option<String> = None;

    if let Some(a) = &facts.android {
        preview_api = match react_native_agp(&mut c, facts, a) {
            Some(known) => resolve_android(&mut c, facts, &known, true),
            None => resolve_android(&mut c, facts, a, false),
        };
    } else if facts.framework == Framework::Unknown {
        // UX-AUDIT-01 C-08: no install plan for a folder that is not a project (it proposed
        // ~5.6 GB of Android downloads that nothing would use)
        c.notes.push(
            "not a supported project: no Android (Gradle), Flutter, React Native, Expo or web app found here, so nothing needs installing. Point TUMR at the app's own folder, or create one with `tumr create`"
                .into(),
        );
        return Resolution {
            framework: facts.framework,
            profile: profile(facts.framework).into(),
            pack_version: pack.pack_version.clone(),
            requirements: c.reqs,
            conflicts: c.conflicts,
            notes: c.notes,
        };
    }

    match facts.framework {
        Framework::Flutter => resolve_flutter(&mut c, facts),
        Framework::ReactNative | Framework::Expo => {
            resolve_node(&mut c, facts);
            // TMW-05: TUMR Mate carries Flutter's engine beside React Native
            if facts.flutter_pinned.is_some() {
                resolve_flutter(&mut c, facts);
            }
        }
        // WEB-MOBILE-01: Node for the dev server; a plain HTML folder needs nothing
        Framework::Web
            if std::path::Path::new(&facts.root)
                .join("package.json")
                .is_file() =>
        {
            resolve_node(&mut c, facts);
        }
        Framework::Web | Framework::AndroidNative | Framework::Unknown => {}
    }

    if facts.android.is_none() && !matches!(facts.framework, Framework::Expo | Framework::Web) {
        // No Gradle build to read: base toolchain with defaults.
        let jdk = pack.defaults.jdk_major;
        c.reqs.push(Requirement {
            component: "jdk".into(),
            package: None,
            version: Some(jdk.to_string()),
            min: Some(jdk.to_string()),
            max: None,
            reason: format!(
                "JDK {jdk} (Knowledge Pack default) runs Gradle and the Android SDK tools"
            ),
            sources: c.url(&pack.defaults.source),
        });
    }

    // Preview: platform-tools, emulator, system image (RES-005: image for the target API).
    // UX-AUDIT-01 C-09: one image for every framework on this PC (the pack's newest stable API),
    // so trying a second framework does not download a second 4 GB image; a project that needs
    // a newer API than the pack knows still gets its own.
    // TB-06: any installed image the app runs on is good enough, so the lowest one comes from
    // minSdk (an app with minSdk 24 and targetSdk 37 runs on the API 36 emulator); targetSdk
    // only decides which image a PC without one downloads
    let project_api = facts
        .android
        .as_ref()
        .and_then(|a| a.min_sdk.clone())
        .or_else(|| preview_api.clone());
    let api = match (preview_api, newest_api(pack)) {
        (Some(p), Some(n)) => {
            if Version::parse(&p) > Version::parse(&n) {
                p
            } else {
                n
            }
        }
        (p, n) => p.or(n).unwrap_or_else(|| "36".into()),
    };
    let src = c.url(&pack.defaults.source);
    // Always: Android CLI (inside cmdline-tools) installs every other SDK package, Expo Go too.
    c.need(
        "android-cmdline-tools",
        Some("cmdline-tools/latest".into()),
        None,
        "Android SDK command-line tools (Android CLI) install and manage the SDK packages".into(),
        src.clone(),
    );
    c.need(
        "android-platform-tools",
        Some("platform-tools".into()),
        None,
        "adb installs and starts the app on the emulator or your phone".into(),
        src.clone(),
    );
    c.need(
        "android-emulator",
        Some("emulator".into()),
        None,
        "runs the Android emulator for the live preview".into(),
        src.clone(),
    );
    c.need(
        "android-system-image",
        Some(system_image_package(pack, &api)),
        Some(api.clone()),
        // the plan may reuse an installed image at or above the project's API (C-09), so the note
        // names the lowest API that works, never the newest one the pack would download
        format!(
            "emulator system image for API {} or newer ({}, {})",
            project_api
                .as_deref()
                .or((facts.framework == Framework::Web).then_some(WEB_LOWEST_API))
                .unwrap_or(&api),
            pack.defaults.system_image_tag,
            pack.defaults.system_image_abi
        ),
        src,
    );
    // C-09: an installed image at or above the project's own API is good enough (plan.rs)
    if let Some(r) = c
        .reqs
        .iter_mut()
        .find(|r| r.component == "android-system-image")
    {
        // OPT-103: a web project names no Android version, so any image with a Chrome of today does;
        // without a lowest version the plan asked for a second image of 2 GB
        r.min = project_api
            .or_else(|| (facts.framework == Framework::Web).then(|| WEB_LOWEST_API.to_string()));
    }
    // UX-AUDIT-01 C-10, measured on clean Windows VMs (Clean Machine, 2026-12-10): the first
    // Gradle build downloads the project's libraries (Gradle cache 3.5 GB for the Flutter sample,
    // 3.7 GB for the Expo one), and a React Native / Expo app whose node_modules are not
    // installed yet hides its Android versions from this plan (Gradle added 2.7 GB of SDK
    // packages for the Expo sample)
    if facts.android.is_some() || facts.framework == Framework::Flutter {
        c.notes.push(
            "the first build also downloads the project's own libraries through Gradle (about 3.5 GB on a PC that has none yet); they are not in this plan's size"
                .into(),
        );
    }
    let no_node_modules = !std::path::Path::new(&facts.root)
        .join("node_modules")
        .is_dir();
    // RES-010: nor when the project names the rest itself, as React Native's template does
    let from_pack = c.reqs.iter().any(|r| r.reason.contains(EXPO_FROM_PACK))
        || facts.android.as_ref().is_some_and(|a| {
            a.compile_sdk.is_some()
                && a.build_tools.is_some()
                && a.ndk_version.is_some()
                && agp_from_pack(facts, pack).is_some()
        });
    if matches!(facts.framework, Framework::ReactNative | Framework::Expo)
        && facts.android.is_some()
        && no_node_modules
        && !from_pack
    {
        c.notes.push(
            "until its npm packages are installed, this app's Android versions cannot be read: the first build may add Android packages through Gradle (SDK platform, build tools, CMake, NDK; about 2.7 GB on disk for an Expo app), under the Android SDK licence accepted here"
                .into(),
        );
    } else if facts.framework == Framework::Flutter
        && !c.reqs.iter().any(|r| r.component == "android-platform")
    {
        c.notes.push(
            "Flutter's own Android versions are read once Flutter is installed: the install adds them in the same run"
                .into(),
        );
    }

    Resolution {
        framework: facts.framework,
        profile: profile(facts.framework).into(),
        pack_version: pack.pack_version.clone(),
        requirements: c.reqs,
        conflicts: c.conflicts,
        notes: c.notes,
    }
}

fn newest_api(pack: &Pack) -> Option<String> {
    pack.api_min_agp
        .iter()
        .filter_map(|r| Some((Version::parse(&r.api)?, r.api.clone())))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, s)| s)
}

/// The `major.minor` line of a version or the lowest one of a range (`^0.88.1` → 0.88).
fn line_of(text: &str) -> Option<Version> {
    Range::parse(text)
        .and_then(|r| r.minimum())
        .or_else(|| Version::parse(text))
        .map(|v| Version(v.0.iter().take(2).copied().collect()))
}

/// RES-010: a React Native or Expo project whose npm packages are not there yet does not name its
/// AGP; the Knowledge Pack knows it per React Native line. `None` when the project names one.
#[must_use]
pub fn agp_from_pack<'p>(
    facts: &ProjectFacts,
    pack: &'p Pack,
) -> Option<&'p crate::pack::ReactNativeAgp> {
    if !matches!(facts.framework, Framework::ReactNative | Framework::Expo)
        || facts.android.as_ref()?.agp.is_some()
    {
        return None;
    }
    let line = line_of(facts.react_native.as_deref()?)?;
    pack.react_native_agp
        .iter()
        .find(|r| Version::parse(&r.react_native).is_some_and(|x| eq(&x, &line)))
}

/// TB-107: the app and React Native name their build-tools, Expo's own Android libraries do not:
/// they take the default of the Android Gradle Plugin, which Gradle would add in the first build.
fn expo_library_build_tools(c: &mut Ctx<'_>, facts: &ProjectFacts) {
    let Some(android) = &facts.android else {
        return;
    };
    let agp = android
        .agp
        .clone()
        .or_else(|| agp_from_pack(facts, c.pack).map(|r| r.agp.clone()));
    let Some(agp) = agp else { return };
    let Some((rule, tools)) = Version::parse(&agp)
        .and_then(|v| agp_default(c.pack, &v, |r| r.default_build_tools.as_ref()))
    else {
        return;
    };
    let package = format!("build-tools/{tools}");
    if c.reqs.iter().any(|r| r.package.as_ref() == Some(&package)) {
        return;
    }
    let sources = c.url(&rule.source);
    c.need(
        "android-build-tools",
        Some(package),
        Some(tools),
        format!("Expo's own Android libraries use the default build-tools of AGP {agp}"),
        sources,
    );
}

/// The Android facts with the AGP of [`agp_from_pack`], and the note that says so.
fn react_native_agp(
    c: &mut Ctx<'_>,
    facts: &ProjectFacts,
    a: &crate::project::AndroidFacts,
) -> Option<crate::project::AndroidFacts> {
    let rule = agp_from_pack(facts, c.pack)?;
    c.notes
        .retain(|n| !n.starts_with(crate::project::AGP_UNKNOWN));
    c.notes.push(format!(
        "Android Gradle Plugin {} comes with React Native {} (Knowledge Pack); once the npm packages are installed, the project's own version is read",
        rule.agp, rule.react_native
    ));
    Some(crate::project::AndroidFacts {
        agp: Some(rule.agp.clone()),
        ..a.clone()
    })
}

/// Returns the API level the preview image should use. `agp_from_pack`: the AGP is React Native's
/// own (RES-010); it names its build-tools and NDK itself, so AGP's defaults do not apply.
#[allow(clippy::too_many_lines)]
fn resolve_android(
    c: &mut Ctx<'_>,
    facts: &ProjectFacts,
    a: &crate::project::AndroidFacts,
    agp_from_pack: bool,
) -> Option<String> {
    let pack = c.pack;
    let agp = a.agp.as_deref().and_then(Version::parse);
    let gradle = a.gradle.as_deref().and_then(Version::parse);
    let rule = agp.as_ref().map(|v| agp_rule(pack, v));

    // JDK range: AGP min JDK .. highest Java the wrapper's Gradle runs on.
    let mut min_jdk = pack.defaults.jdk_major.min(17);
    let mut jdk_src = c.url(&pack.defaults.source);
    if let (Some(v), Some((r, exact))) = (&agp, rule) {
        if let Some(r) = r {
            min_jdk = r.min_jdk;
            jdk_src = c.url(&r.source);
            if !exact {
                c.notes.push(format!(
                    "AGP {v} is newer than this Knowledge Pack ({}); using the AGP {} rules",
                    pack.pack_version, r.agp
                ));
            }
            if let Some(g) = &gradle {
                if let Some(min_g) = Version::parse(&r.min_gradle) {
                    if *g < min_g {
                        c.conflict(
                                "gradle-too-old-for-agp",
                                format!("Gradle {g} (wrapper) is older than AGP {v} needs (Gradle {min_g} or newer)"),
                                format!("Update distributionUrl in {}/gradle/wrapper/gradle-wrapper.properties to Gradle {min_g} or newer, or use an older AGP", a.dir),
                                c.url(&r.source),
                            );
                    }
                }
            }
        } else {
            // TB-35: AGP before 7.0 runs on Java 8 and newer (7.0 was the first to need 11),
            // so an old project's JDK is limited only by its Gradle version
            min_jdk = OLD_AGP_MIN_JDK;
            c.notes.push(format!("AGP {v} is older than every rule in this Knowledge Pack; requirements are best effort"));
        }
    }
    let max_jdk = gradle.as_ref().and_then(|g| max_java_for_gradle(pack, g));
    if gradle.is_some() && max_jdk.is_none() {
        c.notes.push(
            "Gradle wrapper is older than every Gradle/Java rule in this Knowledge Pack".into(),
        );
    }
    if let Some(max) = max_jdk {
        if max < min_jdk {
            c.conflict(
                "no-jdk-fits",
                format!("AGP needs JDK {min_jdk} or newer, but Gradle {} runs only up to Java {max}", a.gradle.as_deref().unwrap_or("?")),
                "Update the Gradle wrapper to a version that supports the JDK the Android Gradle Plugin needs".into(),
                [jdk_src.clone(), c.url("gradle-compat")].concat(),
            );
        }
    }
    let preferred = pack
        .defaults
        .jdk_major
        .max(min_jdk)
        .min(max_jdk.unwrap_or(u32::MAX))
        .max(min_jdk);
    let mut sources = jdk_src;
    if max_jdk.is_some() {
        sources.extend(c.url("gradle-compat"));
    }
    sources.dedup();
    c.reqs.push(Requirement {
        component: "jdk".into(),
        package: None,
        version: Some(preferred.to_string()),
        min: Some(min_jdk.to_string()),
        max: max_jdk.map(|m| m.to_string()),
        reason: match (a.agp.as_deref(), a.gradle.as_deref()) {
            (Some(p), Some(g)) => format!(
                "AGP {p} needs JDK {min_jdk}+; Gradle {g} runs on Java up to {}",
                max_jdk.map_or("?".into(), |m| m.to_string())
            ),
            (Some(p), None) => format!("AGP {p} needs JDK {min_jdk}+"),
            _ => {
                format!("JDK {preferred} runs Gradle (AGP version unknown; Knowledge Pack default)")
            }
        },
        sources,
    });

    // compileSdk platform (RES-005), checked against AGP.
    if let Some(api) = &a.compile_sdk {
        if let (Some(v), Some(api_v)) = (&agp, Version::parse(api)) {
            if let Some(r) = pack
                .api_min_agp
                .iter()
                .find(|r| Version::parse(&r.api).is_some_and(|x| eq(&x, &api_v)))
            {
                if let Some(min) = Version::parse(&r.min_agp) {
                    if *v < min {
                        // RES-007 (checked against Google's table 2026-11-14): a minimum Google
                        // recommends; older AGP may still build (Android CLI's template does)
                        c.conflict(
                            "agp-too-old-for-compile-sdk",
                            format!("Google lists AGP {min} as the minimum for compileSdk {api}; the project uses AGP {v}, which can cause build problems"),
                            "Update the Android Gradle Plugin, or lower compileSdk".into(),
                            c.url(&r.source),
                        );
                    }
                }
            } else if newest_api(pack)
                .and_then(|n| Version::parse(&n))
                .is_some_and(|n| api_v > n)
            {
                c.notes.push(format!(
                    "compileSdk {api} is newer than this Knowledge Pack knows"
                ));
            }
        }
        c.need(
            "android-platform",
            Some(platform_package(pack, api)),
            Some(api.clone()),
            format!(
                "compileSdk = {api} in the app module's build file (in {})",
                a.dir
            ),
            c.url(&pack.defaults.source),
        );
    }

    // Build-tools: the project's own `buildToolsVersion` (RES-009), else AGP's default.
    if let Some(bt) = &a.build_tools {
        c.need(
            "android-build-tools",
            Some(format!("build-tools/{bt}")),
            Some(bt.clone()),
            format!(
                "buildToolsVersion = \"{bt}\" in {}/build.gradle(.kts)",
                a.dir
            ),
            Vec::new(),
        );
    } else if let Some((r, bt)) = agp
        .as_ref()
        .filter(|_| !agp_from_pack)
        .and_then(|v| agp_default(pack, v, |r| r.default_build_tools.as_ref()))
    {
        c.need(
            "android-build-tools",
            Some(format!("build-tools/{bt}")),
            Some(bt.clone()),
            // AUD-P3-33: name the project's own AGP; say where the default comes from when the
            // knowledge pack's newest entry is an older line (it read "AGP 9.0" for AGP 9.2)
            build_tools_reason(a.agp.as_deref().unwrap_or(&r.agp), &r.agp),
            c.url(&r.source),
        );
    } else if let Some(bt) = agp.as_ref().and_then(old_agp_build_tools) {
        // TB-35: AGP before 7.0 is older than every rule of the pack
        c.need(
            "android-build-tools",
            Some(format!("build-tools/{bt}")),
            Some(bt.to_string()),
            format!(
                "default build-tools of AGP {} (from its release notes; AGP downloads it if missing)",
                a.agp.as_deref().unwrap_or("?")
            ),
            Vec::new(),
        );
    }

    // NDK and CMake (RES-005).
    let rn = matches!(facts.framework, Framework::ReactNative);
    if let Some(ndk) = &a.ndk_version {
        c.need(
            "android-ndk",
            Some(format!("ndk/{ndk}")),
            Some(ndk.clone()),
            format!(
                "ndkVersion = \"{ndk}\" in the app module's build file (in {})",
                a.dir
            ),
            Vec::new(),
        );
    } else if a.uses_cmake || rn {
        if let Some((r, ndk)) = agp
            .as_ref()
            .filter(|_| !agp_from_pack)
            .and_then(|v| agp_default(pack, v, |r| r.default_ndk.as_ref()))
        {
            let why = if rn {
                "React Native native modules"
            } else {
                "the CMake build"
            };
            c.need(
                "android-ndk",
                Some(format!("ndk/{ndk}")),
                Some(ndk.clone()),
                format!("{why} need the NDK; AGP {} default NDK {ndk}", r.agp),
                c.url(&r.source),
            );
        } else {
            c.notes
                .push("project needs the NDK but its version could not be determined".into());
        }
    }
    // TB-107: React Native builds the app's own C++ part, though no file of the project says so
    if a.uses_cmake || rn {
        let (v, why) = match &a.cmake_version {
            Some(v) => (
                v.clone(),
                format!("externalNativeBuild cmake version \"{v}\""),
            ),
            None if !a.uses_cmake => (
                pack.defaults.default_cmake.clone(),
                format!(
                    "React Native's Android build compiles C++ with AGP's default CMake {}",
                    pack.defaults.default_cmake
                ),
            ),
            None => (
                pack.defaults.default_cmake.clone(),
                format!(
                    "project uses CMake without a version; AGP default CMake {}",
                    pack.defaults.default_cmake
                ),
            ),
        };
        c.need(
            "android-cmake",
            Some(format!("cmake/{v}")),
            Some(v),
            why,
            c.url(&pack.defaults.source),
        );
    }

    a.target_sdk.clone().or_else(|| a.compile_sdk.clone())
}

fn resolve_flutter(c: &mut Ctx<'_>, facts: &ProjectFacts) {
    let (version, min, reason) = match (&facts.flutter_pinned, &facts.flutter_constraint) {
        (Some(p), _) => (
            Some(p.clone()),
            Some(p.clone()),
            format!("Flutter {p} pinned in .fvmrc"),
        ),
        (None, Some(r)) => {
            let min = Range::parse(r)
                .and_then(|r| r.minimum())
                .map(|v| v.to_string());
            (None, min, format!("pubspec.yaml environment.flutter: {r}"))
        }
        (None, None) => (
            None,
            None,
            "Flutter SDK (stable channel) builds and hot-reloads the app".into(),
        ),
    };
    c.reqs.push(Requirement {
        component: "flutter".into(),
        package: None,
        version,
        min,
        max: None,
        reason,
        sources: c.url("poc-006"),
    });
    c.reqs.push(Requirement {
        component: "git".into(),
        package: None,
        version: None,
        min: None,
        max: None,
        reason: "the Flutter tool needs Git".into(),
        sources: c.url("poc-006"),
    });
}

#[allow(clippy::too_many_lines)]
fn resolve_node(c: &mut Ctx<'_>, facts: &ProjectFacts) {
    let pack = c.pack;
    let mut min: Option<(Version, String, Vec<String>)> = None;
    let mut bump = |v: Option<Version>, why: String, src: Vec<String>| {
        if let Some(v) = v {
            if min.as_ref().is_none_or(|(m, _, _)| v > *m) {
                min = Some((v, why, src));
            }
        }
    };
    if let Some(expo) = &facts.expo {
        let major = Range::parse(expo)
            .and_then(|r| r.minimum())
            .or_else(|| Version::parse(expo))
            .map(|v| v.major());
        match major.and_then(|m| pack.expo_sdk.iter().find(|r| u64::from(r.sdk) == m)) {
            Some(r) => {
                bump(
                    Version::parse(&r.min_node),
                    format!("Expo SDK {} needs Node {}+", r.sdk, r.min_node),
                    c.url(&r.source),
                );
                // C-22: on a PC without the app's npm packages, the Android build's packages
                // come from the Knowledge Pack (measured per Expo SDK) instead of Gradle
                let fresh = facts.android.is_some()
                    && !std::path::Path::new(&facts.root)
                        .join("node_modules")
                        .is_dir();
                if let Some(a) = r.android.as_ref().filter(|_| fresh) {
                    let why = format!("Expo SDK {}'s Android build ({EXPO_FROM_PACK})", r.sdk);
                    let src = c.url(&a.source);
                    for (comp, pkg, ver) in [
                        (
                            "android-platform",
                            format!("platforms/android-{}", a.compile_sdk),
                            &a.compile_sdk,
                        ),
                        (
                            "android-build-tools",
                            format!("build-tools/{}", a.build_tools),
                            &a.build_tools,
                        ),
                        ("android-ndk", format!("ndk/{}", a.ndk), &a.ndk),
                        ("android-cmake", format!("cmake/{}", a.cmake), &a.cmake),
                    ] {
                        if !c.reqs.iter().any(|q| q.component == comp) {
                            c.need(comp, Some(pkg), Some(ver.clone()), why.clone(), src.clone());
                        }
                    }
                }
            }
            None => c.notes.push(format!(
                "Expo SDK {expo} is not in this Knowledge Pack ({})",
                pack.pack_version
            )),
        }
        expo_library_build_tools(c, facts);
    }
    if let Some(rn) = &facts.react_native {
        let line = line_of(rn);
        match line.and_then(|l| {
            pack.react_native
                .iter()
                .find(|r| Version::parse(&r.react_native).is_some_and(|x| eq(&x, &l)))
        }) {
            Some(r) => bump(
                Version::parse(&r.min_node),
                format!("React Native {} needs Node {}+", r.react_native, r.min_node),
                c.url(&r.source),
            ),
            None => c.notes.push(format!(
                "React Native {rn} is not in this Knowledge Pack; Node requirement is best effort"
            )),
        }
    }
    let project_range = facts.node_constraint.as_deref().and_then(Range::parse);
    let default = Version(vec![u64::from(pack.defaults.node_major)]);
    let preferred = match &project_range {
        Some(r) if !r.contains(&Version(vec![default.major(), 999, 999])) => {
            r.minimum().map_or(default.major(), |m| m.major())
        }
        _ => default.major(),
    };
    let (min_v, why, mut sources) = min.unwrap_or_else(|| {
        if facts.framework == Framework::Web {
            (
                Version(vec![18]),
                "the web app's dev server (`npm run dev`) runs on Node".into(),
                Vec::new(),
            )
        } else {
            (
                Version(vec![18]),
                "React Native tooling (Metro) needs Node".into(),
                c.url("rn-env-setup"),
            )
        }
    });
    let mut reason = why;
    if let Some(r) = &facts.node_constraint {
        let _ = write!(reason, "; project asks for Node {r}");
    }
    if Version(vec![preferred, 999, 999]) < min_v {
        c.conflict(
            "node-too-old",
            format!(
                "the project asks for Node {} but {reason}",
                facts.node_constraint.as_deref().unwrap_or("?")
            ),
            "Update engines.node / .nvmrc to a supported Node version".into(),
            sources.clone(),
        );
    }
    sources.dedup();
    c.reqs.push(Requirement {
        component: "node".into(),
        package: None,
        version: Some(preferred.to_string()),
        min: Some(min_v.to_string()),
        max: None,
        reason,
        sources,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::AndroidFacts;

    #[test]
    fn the_build_tools_reason_names_the_projects_agp() {
        // AUD-P3-33: it read "default build-tools of AGP 9.0" for projects on AGP 9.2 and 9.3
        assert_eq!(
            build_tools_reason("9.0.1", "9.0"),
            "default build-tools of AGP 9.0.1 (AGP downloads it if missing)"
        );
        let r = build_tools_reason("9.2.1", "9.0");
        assert!(
            r.starts_with("default build-tools of AGP 9.2.1 ")
                && r.contains("AGP 9.0, the newest line recorded"),
            "{r}"
        );
    }

    fn pack() -> Pack {
        serde_json::from_str(crate::pack::BUNDLED_PACK).unwrap()
    }

    fn facts(framework: Framework, android: Option<AndroidFacts>) -> ProjectFacts {
        ProjectFacts {
            root: ".".into(),
            framework,
            android,
            flutter_constraint: None,
            dart_constraint: None,
            flutter_pinned: None,
            react_native: None,
            expo: None,
            node_constraint: None,
            package_manager: None,
            notes: Vec::new(),
        }
    }

    fn native(agp: &str, gradle: &str, compile: &str) -> AndroidFacts {
        AndroidFacts {
            dir: ".".into(),
            gradle: Some(gradle.into()),
            agp: Some(agp.into()),
            compile_sdk: Some(compile.into()),
            target_sdk: Some(compile.into()),
            ..AndroidFacts::default()
        }
    }

    fn req<'a>(r: &'a Resolution, c: &str) -> &'a Requirement {
        r.requirements
            .iter()
            .find(|x| x.component == c)
            .unwrap_or_else(|| panic!("no {c} in {:#?}", r.requirements))
    }

    #[test]
    fn android_cli_template_resolves_cleanly() {
        let r = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("9.0.1", "9.1.0", "36")),
            ),
            &pack(),
        );
        assert_eq!(r.conflicts, Vec::<ResolveConflict>::new());
        let jdk = req(&r, "jdk");
        assert_eq!(
            (
                jdk.version.as_deref(),
                jdk.min.as_deref(),
                jdk.max.as_deref()
            ),
            (Some("17"), Some("17"), Some("25"))
        );
        assert!(jdk.sources.iter().all(|s| s.starts_with("https://")));
        assert_eq!(
            req(&r, "android-platform").package.as_deref(),
            Some("platforms/android-36")
        );
        assert_eq!(
            req(&r, "android-build-tools").package.as_deref(),
            Some("build-tools/36.0.0")
        );
        // C-09: the pack's newest image for every framework; the project's own API is the floor
        let image = req(&r, "android-system-image");
        assert_eq!(
            image.package.as_deref(),
            Some("system-images/android-37.0/google_apis/x86_64")
        );
        assert_eq!(image.min.as_deref(), Some("36"));
        assert!(r.requirements.iter().all(|x| x.component != "android-ndk"));
    }

    #[test]
    fn api_37_uses_platform_override_and_flags_old_agp() {
        let r = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("9.0.1", "9.1.0", "37")),
            ),
            &pack(),
        );
        assert_eq!(
            req(&r, "android-platform").package.as_deref(),
            Some("platforms/android-37.0")
        );
        assert_eq!(
            req(&r, "android-system-image").package.as_deref(),
            Some("system-images/android-37.0/google_apis/x86_64")
        );
        assert!(
            r.conflicts
                .iter()
                .any(|c| c.id == "agp-too-old-for-compile-sdk"),
            "{:?}",
            r.conflicts
        );
    }

    #[test]
    fn old_wrapper_conflicts_with_agp() {
        let r = resolve(
            &facts(Framework::AndroidNative, Some(native("8.7.3", "8.4", "35"))),
            &pack(),
        );
        let c = r
            .conflicts
            .iter()
            .find(|c| c.id == "gradle-too-old-for-agp")
            .expect("conflict");
        assert!(c.message.contains("8.9"), "{}", c.message);
        assert_ne!(c.sources, Vec::<String>::new());
    }

    #[test]
    fn agp7_gradle7_uses_jdk11_to_17() {
        let r = resolve(
            &facts(Framework::AndroidNative, Some(native("7.4.2", "7.5", "33"))),
            &pack(),
        );
        let jdk = req(&r, "jdk");
        assert_eq!(
            (
                jdk.min.as_deref(),
                jdk.max.as_deref(),
                jdk.version.as_deref()
            ),
            (Some("11"), Some("17"), Some("17"))
        );
        assert_eq!(
            req(&r, "android-build-tools").version.as_deref(),
            Some("30.0.2")
        );
    }

    #[test]
    fn an_old_project_gets_a_jdk_its_gradle_runs_on() {
        // TB-35: Google's connectivity samples: AGP 4.1, Gradle 6.7.1 (Java 11 at most here)
        let r = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("4.1.1", "6.7.1", "30")),
            ),
            &pack(),
        );
        let jdk = req(&r, "jdk");
        assert_eq!(
            (
                jdk.min.as_deref(),
                jdk.max.as_deref(),
                jdk.version.as_deref()
            ),
            (Some("8"), Some("11"), Some("11"))
        );
        assert!(
            r.conflicts.iter().all(|c| c.id != "no-jdk-fits"),
            "{:?}",
            r.conflicts
        );
        // and the build-tools that AGP line uses by default
        assert_eq!(
            req(&r, "android-build-tools").version.as_deref(),
            Some("29.0.2")
        );
        let r42 = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("4.2.2", "6.7.1", "28")),
            ),
            &pack(),
        );
        assert_eq!(
            req(&r42, "android-build-tools").version.as_deref(),
            Some("30.0.2")
        );
    }

    #[test]
    fn newer_agp_than_pack_is_best_effort() {
        let r = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("9.9.0", "9.8.0", "36")),
            ),
            &pack(),
        );
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("newer than this Knowledge Pack")),
            "{:?}",
            r.notes
        );
        assert_eq!(req(&r, "jdk").min.as_deref(), Some("17"));
    }

    #[test]
    fn cmake_and_ndk_defaults() {
        let mut a = native("8.13.0", "8.13", "36");
        a.uses_cmake = true;
        let r = resolve(&facts(Framework::AndroidNative, Some(a)), &pack());
        assert_eq!(
            req(&r, "android-cmake").package.as_deref(),
            Some("cmake/3.22.1")
        );
        assert_eq!(
            req(&r, "android-ndk").package.as_deref(),
            Some("ndk/25.1.8937393")
        );
    }

    /// WEB-MOBILE-01: a web app needs Node (for its dev server) and a device, never a JDK; a
    /// plain HTML folder does not even need Node.
    #[test]
    fn web_apps_need_node_but_no_jdk() {
        let d = std::env::temp_dir().join(format!("tumr-resolve-web-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        let mut f = facts(Framework::Web, None);
        f.root = d.display().to_string();
        let r = resolve(&f, &pack());
        assert_eq!(r.profile, "web-mobile");
        assert!(
            req(&r, "node").reason.contains("dev server"),
            "{:?}",
            req(&r, "node").reason
        );
        assert!(r.requirements.iter().all(|x| x.component != "jdk"));
        // OPT-103: an installed image is reused; a PC without one gets the newest
        let image = req(&r, "android-system-image");
        assert_eq!(image.min.as_deref(), Some("34"));
        assert_eq!(image.version.as_deref(), Some("37.0"));
        assert!(image.reason.contains("API 34 or newer"), "{}", image.reason);
        assert!(r
            .requirements
            .iter()
            .any(|x| x.component == "android-emulator"));
        std::fs::remove_file(d.join("package.json")).unwrap();
        let r = resolve(&f, &pack());
        assert!(r
            .requirements
            .iter()
            .all(|x| x.component != "node" && x.component != "jdk"));
    }

    #[test]
    fn an_installed_image_from_min_sdk_up_is_enough() {
        // TB-06: `tumr create --framework kotlin` (compileSdk and targetSdk 37, minSdk 24)
        let mut a = native("9.0.1", "9.1.0", "37");
        a.min_sdk = Some("24".into());
        let r = resolve(&facts(Framework::AndroidNative, Some(a)), &pack());
        let image = req(&r, "android-system-image");
        assert_eq!(
            image.min.as_deref(),
            Some("24"),
            "an API 36 image is accepted"
        );
        assert!(image.reason.contains("API 24 or newer"), "{}", image.reason);
        // a PC without an image still downloads the newest one
        assert_eq!(image.version.as_deref(), Some("37.0"));
    }

    #[test]
    fn system_image_note_names_the_projects_api_not_the_newest() {
        let r = resolve(
            &facts(
                Framework::AndroidNative,
                Some(native("9.0.1", "9.1.0", "36")),
            ),
            &pack(),
        );
        let why = &req(&r, "android-system-image").reason;
        assert!(why.contains("API 36 or newer"), "{why}");
    }

    #[test]
    fn react_native_without_node_modules_gets_its_agp_from_the_pack() {
        // RES-010: the template names compileSdk, build-tools and NDK, never AGP
        let mut a = native("0", "9.4.1", "37.0");
        a.agp = None;
        a.build_tools = Some("37.0.0".into());
        a.ndk_version = Some("27.1.12297006".into());
        let mut f = facts(Framework::ReactNative, Some(a));
        f.react_native = Some("^0.88.1".into());
        f.notes = vec![format!("{}comes later", crate::project::AGP_UNKNOWN)];
        let r = resolve(&f, &pack());
        let jdk = req(&r, "jdk");
        assert!(
            jdk.reason.contains("AGP 9.2.1 needs JDK 17+"),
            "{}",
            jdk.reason
        );
        assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
        assert!(!r.notes.iter().any(|n| n.contains("comes later")));
        assert!(!r.notes.iter().any(|n| n.contains("cannot be read")));
        assert!(r
            .notes
            .iter()
            .any(|n| n.contains("comes with React Native 0.88")));
        // a wrapper too old for that AGP is now found before the first build
        f.android.as_mut().unwrap().gradle = Some("8.14.3".into());
        let r = resolve(&f, &pack());
        assert!(r.conflicts.iter().any(|c| c.id == "gradle-too-old-for-agp"));
        // AGP's default build-tools and NDK are not React Native's
        let a = f.android.as_mut().unwrap();
        a.build_tools = None;
        a.ndk_version = None;
        let r = resolve(&f, &pack());
        for comp in ["android-build-tools", "android-ndk"] {
            assert!(
                !r.requirements.iter().any(|x| x.component == comp),
                "{comp}"
            );
        }
        // the project's own version wins; a line the pack does not know stays unknown
        f.android.as_mut().unwrap().agp = Some("8.12.0".into());
        let r = resolve(&f, &pack());
        assert!(req(&r, "jdk").reason.contains("AGP 8.12.0"));
        f.android.as_mut().unwrap().agp = None;
        f.react_native = Some("0.70.0".into());
        let r = resolve(&f, &pack());
        assert!(r.notes.iter().any(|n| n.contains("comes later")));
    }

    #[test]
    fn every_recorded_react_native_agp_has_an_agp_rule() {
        let p = pack();
        for r in &p.react_native_agp {
            let agp = Version::parse(&r.agp).unwrap();
            assert!(
                agp_rule(&p, &agp).1,
                "AGP {} of RN {}",
                r.agp,
                r.react_native
            );
        }
        let expo = p.expo_sdk.iter().map(|e| &e.react_native);
        for rn in expo {
            assert!(
                p.react_native_agp.iter().any(|r| r.react_native == *rn),
                "{rn}"
            );
        }
    }

    /// TB-107: both versions are in the plan, so Gradle adds none by itself.
    #[test]
    fn expo_libraries_bring_the_default_build_tools_of_their_agp() {
        let mut f = facts(
            Framework::Expo,
            Some(AndroidFacts {
                agp: Some("9.2.1".into()),
                build_tools: Some("37.0.0".into()),
                ..AndroidFacts::default()
            }),
        );
        f.expo = Some("~58.0.24".into());
        let tools = |f: &ProjectFacts| -> Vec<String> {
            resolve(f, &pack())
                .requirements
                .into_iter()
                .filter(|r| r.component == "android-build-tools")
                .filter_map(|r| r.version)
                .collect()
        };
        assert_eq!(tools(&f), ["37.0.0", "36.0.0"]);
        f.android.as_mut().unwrap().build_tools = Some("36.0.0".into());
        assert_eq!(tools(&f), ["36.0.0"], "named once");
        f.android = None;
        assert!(tools(&f).is_empty(), "Expo Go builds nothing");
    }

    #[test]
    fn expo_dev_build_without_node_modules_plans_its_android_packages() {
        // C-22: the crate folder has no node_modules, like a fresh clone
        let mut f = facts(Framework::Expo, Some(AndroidFacts::default()));
        f.expo = Some("~58.0.24".into());
        let r = resolve(&f, &pack());
        for (comp, pkg) in [
            ("android-platform", "platforms/android-37.0"),
            ("android-ndk", "ndk/27.1.12297006"),
            ("android-cmake", "cmake/3.22.1"),
        ] {
            assert_eq!(req(&r, comp).package.as_deref(), Some(pkg), "{comp}");
        }
        assert!(r
            .requirements
            .iter()
            .any(|x| x.component == "android-build-tools"));
        assert!(
            !r.notes.iter().any(|n| n.contains("cannot be read")),
            "no Gradle warning when the pack knows the SDK: {:?}",
            r.notes
        );
        // an SDK the pack has no Android data for keeps the warning
        f.expo = Some("~57.0.0".into());
        let r = resolve(&f, &pack());
        assert!(
            r.notes.iter().any(|n| n.contains("cannot be read")),
            "{:?}",
            r.notes
        );
    }

    #[test]
    fn expo_go_needs_node_but_no_jdk() {
        let mut f = facts(Framework::Expo, None);
        f.expo = Some("~58.0.24".into());
        let r = resolve(&f, &pack());
        assert_eq!(r.profile, "expo-go");
        let node = req(&r, "node");
        assert_eq!(
            (node.min.as_deref(), node.version.as_deref()),
            (Some("22.13"), Some("24"))
        );
        assert!(r.requirements.iter().all(|x| x.component != "jdk"));
        assert!(r
            .requirements
            .iter()
            .any(|x| x.component == "android-emulator"));
        assert!(
            r.requirements
                .iter()
                .any(|x| x.component == "android-cmdline-tools"),
            "Android CLI is needed to install the emulator and image"
        );
    }

    #[test]
    fn project_node_pin_too_old_is_a_conflict() {
        let mut f = facts(Framework::Expo, None);
        f.expo = Some("58.0.0".into());
        f.node_constraint = Some("20".into());
        let r = resolve(&f, &pack());
        assert!(
            r.conflicts.iter().any(|c| c.id == "node-too-old"),
            "{:?}",
            r.conflicts
        );
        assert_eq!(req(&r, "node").version.as_deref(), Some("20"));
    }

    #[test]
    fn flutter_with_computed_compile_sdk() {
        let a = AndroidFacts {
            dir: "android".into(),
            gradle: Some("8.14".into()),
            agp: Some("8.11.1".into()),
            ndk_version: Some("28.2.13676358".into()),
            ..AndroidFacts::default()
        };
        let mut f = facts(Framework::Flutter, Some(a));
        f.flutter_pinned = Some("3.38.1".into());
        let r = resolve(&f, &pack());
        assert_eq!(r.profile, "flutter-android");
        assert_eq!(req(&r, "flutter").version.as_deref(), Some("3.38.1"));
        assert!(r.requirements.iter().any(|x| x.component == "git"));
        assert_eq!(
            req(&r, "android-ndk").package.as_deref(),
            Some("ndk/28.2.13676358")
        );
        assert!(r
            .requirements
            .iter()
            .all(|x| x.component != "android-platform"));
        // preview image falls back to the newest API the pack knows
        assert_eq!(
            req(&r, "android-system-image").version.as_deref(),
            Some("37.0")
        );
    }
}

/// OPT-9: where the user runs their apps ("Where will you run your app?" in setup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunOn {
    /// The Android Emulator only (today's default).
    #[default]
    Emulator,
    /// A USB phone only: no emulator and no system image (~2.7 GB less to download).
    Phone,
    /// Both.
    Both,
}

impl RunOn {
    /// `emulator`, `phone` or `both`; anything else is `None`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "emulator" => Some(Self::Emulator),
            "phone" => Some(Self::Phone),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Emulator => "emulator",
            Self::Phone => "phone",
            Self::Both => "both",
        }
    }
}

/// OPT-9: keeps only what the chosen target needs. A phone-only setup has no emulator and no
/// system image; everything else (adb, the build tools) stays.
pub fn for_target(res: &mut Resolution, run_on: RunOn) {
    if run_on != RunOn::Phone {
        return;
    }
    let before = res.requirements.len();
    res.requirements
        .retain(|r| r.component != "android-emulator" && r.component != "android-system-image");
    if res.requirements.len() != before {
        res.notes.push(
            "set up to run on your USB phone: the Android Emulator and its system image are not installed (choose \"emulator\" or \"both\" to add them)"
                .into(),
        );
    }
}

#[cfg(test)]
mod run_on_tests {
    use super::*;

    #[test]
    fn phone_only_drops_the_emulator_and_its_image() {
        let mk = |c: &str| Requirement {
            component: c.into(),
            package: None,
            version: None,
            min: None,
            max: None,
            reason: String::new(),
            sources: Vec::new(),
        };
        let base = Resolution {
            framework: Framework::AndroidNative,
            profile: "android-native".into(),
            pack_version: "t".into(),
            requirements: [
                "jdk",
                "android-platform-tools",
                "android-emulator",
                "android-system-image",
            ]
            .into_iter()
            .map(mk)
            .collect(),
            conflicts: Vec::new(),
            notes: Vec::new(),
        };
        for (run_on, n) in [(RunOn::Emulator, 4), (RunOn::Both, 4), (RunOn::Phone, 2)] {
            let mut r = base.clone();
            for_target(&mut r, run_on);
            assert_eq!(r.requirements.len(), n, "{run_on:?}");
        }
        let mut r = base;
        for_target(&mut r, RunOn::Phone);
        assert!(r
            .requirements
            .iter()
            .any(|x| x.component == "android-platform-tools"));
        assert_eq!(r.notes.len(), 1);
        assert_eq!(RunOn::parse(" Phone "), Some(RunOn::Phone));
        assert_eq!(RunOn::parse("tablet"), None);
    }
}
