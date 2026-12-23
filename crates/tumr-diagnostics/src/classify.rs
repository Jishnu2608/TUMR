//! Classifier (DIA-002): collector output → [`Diagnostic`] with one of six categories and an
//! app-versus-environment origin.
//!
//! Order of decision:
//! 1. What the collector already knows: crash buffer / ANR ⇒ `Crash`; a missing tool ⇒
//!    `Environment`; an install failure ⇒ `Device` unless the text says otherwise.
//! 2. Text rules ([`RULES`]), first match wins: device, then network, then environment. These
//!    override a compiler's "it is a build error" because Gradle reports a failed download or a
//!    wrong JDK through the same failure summary as a compile error.
//! 3. The reporting tool's default: compilers / bundlers ⇒ `Build`; JS and Flutter framework
//!    errors in a running app ⇒ `Runtime`.
//!
//! Origin: a location inside the project (relative path, outside `build/`, `node_modules/`,
//! `.dart_tool/`, …) or an app stack frame ⇒ `App`; environment, device and network ⇒
//! `Environment`; otherwise `Unknown`.

use tumr_adapter::{AdapterError, Problem, Severity};

use crate::crash::{AnrEvent, CrashEvent, CrashKind};
use crate::fingerprint::fingerprint;
use crate::js::JsError;
use crate::model::{Category, Diagnostic, Origin};

/// Text patterns, matched case-insensitively against the message. First match wins.
pub const RULES: &[(Category, &str)] = &[
    // device
    (Category::Device, "device offline"),
    (Category::Device, "device unauthorized"),
    (Category::Device, "unauthorized device"),
    (Category::Device, "no connected devices"),
    (Category::Device, "no devices/emulators found"),
    (Category::Device, "device not found"),
    (Category::Device, "device '"),
    (Category::Device, "install_failed_insufficient_storage"),
    (Category::Device, "install_failed_older_sdk"),
    (Category::Device, "install_failed_update_incompatible"),
    (Category::Device, "install_failed_no_matching_abis"),
    (Category::Device, "install_failed_version_downgrade"),
    (Category::Device, "install_failed_user_restricted"),
    (Category::Device, "emulator exited"),
    (Category::Device, "emulator process"),
    (Category::Device, "boot timed out"),
    (Category::Device, "adb: failed to"),
    (Category::Device, "error: closed"),
    (Category::Device, "lost connection to device"),
    (Category::Device, "device disconnected"),
    // network
    (Category::Network, "unknownhostexception"),
    (Category::Network, "unknown host"),
    (Category::Network, "failed host lookup"),
    (Category::Network, "getaddrinfo"),
    (Category::Network, "enotfound"),
    (Category::Network, "econnrefused"),
    (Category::Network, "econnreset"),
    (Category::Network, "etimedout"),
    (Category::Network, "connection refused"),
    (Category::Network, "connection reset"),
    (Category::Network, "connect timed out"),
    (Category::Network, "read timed out"),
    (Category::Network, "sockettimeoutexception"),
    (Category::Network, "socketexception"),
    (Category::Network, "could not get '"),
    (Category::Network, "could not head '"),
    (Category::Network, "could not download"),
    (Category::Network, "unable to find valid certification path"),
    (Category::Network, "pkix path building failed"),
    (Category::Network, "self signed certificate"),
    (Category::Network, "unable to get local issuer certificate"),
    (Category::Network, "proxy authentication required"),
    (Category::Network, "network is unreachable"),
    (Category::Network, "network request failed"),
    (Category::Network, "could not connect to development server"),
    (Category::Network, "unable to load script"),
    (Category::Network, "no internet connection"),
    (Category::Network, "got socket error trying to find package"),
    (Category::Network, "pub get failed"),
    (Category::Network, "request to https://registry"),
    (Category::Network, "fetch failed"),
    // environment
    (Category::Environment, "sdk location not found"),
    (Category::Environment, "android_home"),
    (Category::Environment, "android_sdk_root"),
    (Category::Environment, "java_home"),
    (
        Category::Environment,
        "unsupported class file major version",
    ),
    (Category::Environment, "requires java"),
    (Category::Environment, "incompatible java"),
    (Category::Environment, "could not determine java version"),
    (
        Category::Environment,
        "failed to find target with hash string",
    ),
    (Category::Environment, "failed to find build tools"),
    (Category::Environment, "failed to find platform sdk"),
    (Category::Environment, "did not have a source.properties"),
    (Category::Environment, "no installed build tools found"),
    (Category::Environment, "licenses have not been accepted"),
    (Category::Environment, "licences have not been accepted"),
    (Category::Environment, "license for package"),
    (Category::Environment, "ndk is not installed"),
    (Category::Environment, "ndk not configured"),
    (Category::Environment, "no version of ndk matched"),
    (Category::Environment, "cmake '"),
    (Category::Environment, "minimum supported gradle version"),
    (
        Category::Environment,
        "is not recognized as an internal or external command",
    ),
    (Category::Environment, "command not found"),
    (Category::Environment, "no such file or directory: 'node'"),
    (Category::Environment, "unsupported engine"),
    (Category::Environment, "requires node"),
    (Category::Environment, "the current dart sdk version is"),
    (Category::Environment, "requires sdk version"),
    (Category::Environment, "outofmemoryerror"),
    (Category::Environment, "java heap space"),
    (Category::Environment, "metaspace"),
    (Category::Environment, "gradle build daemon disappeared"),
    (Category::Environment, "daemon disappeared unexpectedly"),
    (Category::Environment, "no space left on device"),
    (Category::Environment, "not enough space"),
    (Category::Environment, "eaddrinuse"),
    (Category::Environment, "address already in use"),
    (Category::Environment, "port 8081"),
    (Category::Environment, "eperm"),
    (Category::Environment, "access is denied"),
    // RN-001: ninja (C++ builds of React Native native modules) ignores Windows long paths
    (Category::Environment, "longer than 260 characters"),
    (Category::Environment, "filename too long"),
    (Category::Environment, "filename or extension is too long"),
    (Category::Environment, "path too long"),
    (Category::Environment, "hardware acceleration"),
    (Category::Environment, "whpx"),
    (Category::Environment, "hypervisor"),
];

/// Category from text alone, if any rule matches.
#[must_use]
pub fn rule_category(message: &str) -> Option<Category> {
    let m = message.to_ascii_lowercase();
    RULES.iter().find(|(_, p)| m.contains(p)).map(|(c, _)| *c)
}

/// Default category for problems a tool reported without a rule match.
fn source_default(source: &str, message: &str) -> Category {
    let m = message.to_ascii_lowercase();
    match source {
        "react-native" | "web" | "web-console" => Category::Runtime,
        // WEB-MOBILE-01: failed requests of a web page
        "web-network" => Category::Network,
        "flutter" if m.contains("exception caught by") || m.contains("unhandled exception") => {
            Category::Runtime
        }
        _ if m.contains("unhandled exception") => Category::Runtime,
        _ => Category::Build,
    }
}

/// Folders inside a project that hold generated or third-party code.
const NOT_APP_DIRS: &[&str] = &[
    "build",
    "node_modules",
    ".dart_tool",
    ".gradle",
    ".pub-cache",
    "generated",
    ".expo",
    "Pods",
];

/// A path the adapters reported relative to the project (outside generated folders).
#[must_use]
pub fn is_app_file(file: &str) -> bool {
    let f = file.replace('\\', "/");
    let absolute = f.starts_with('/') || (f.len() > 1 && f.as_bytes()[1] == b':');
    !f.is_empty()
        && !absolute
        && !f.contains("://")
        && !f.split('/').any(|seg| NOT_APP_DIRS.contains(&seg))
}

/// Folders that hold third-party code the user does not edit (npm packages, Gradle caches,
/// pub packages, `CocoaPods`, Maven).
const DEPENDENCY_DIRS: &[&str] = &["node_modules", ".gradle", ".pub-cache", "Pods", ".m2"];

/// EXPO-006: a warning located in a dependency (for example a Kotlin deprecation warning inside
/// `node_modules/expo-modules-core`). The user cannot fix it, and dozens of them would bury the
/// project's own problems, so it goes to the logs instead of the problems list. Errors in
/// dependencies still count: they break the build.
#[must_use]
pub fn is_dependency_warning(d: &Diagnostic) -> bool {
    d.severity != Severity::Error
        && d.file.as_deref().is_some_and(|f| {
            f.replace('\\', "/")
                .split('/')
                .any(|seg| DEPENDENCY_DIRS.contains(&seg))
        })
}

fn origin(category: Category, app_located: bool) -> Origin {
    match category {
        Category::Environment | Category::Device => Origin::Environment,
        _ if app_located => Origin::App,
        Category::Network => Origin::Environment,
        _ => Origin::Unknown,
    }
}

#[allow(clippy::too_many_arguments)]
fn make(
    category: Category,
    app_located: bool,
    severity: Severity,
    source: &str,
    message: &str,
    file: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    stack: Vec<String>,
) -> Diagnostic {
    let mut d = Diagnostic {
        category,
        origin: origin(category, app_located),
        severity,
        source: source.to_string(),
        message: message.trim().to_string(),
        file,
        line,
        column,
        stack,
        fingerprint: String::new(),
        fix: fix_for(message),
        context: None,
    };
    d.fingerprint = fingerprint(&d);
    d
}

/// EXPO-003: Expo module classes and the npm package that provides them.
const EXPO_MODULES: &[(&str, &str)] = &[
    ("expo.modules.splashscreen.", "expo-splash-screen"),
    ("expo.modules.systemui.", "expo-system-ui"),
    ("expo.modules.devlauncher.", "expo-dev-client"),
    ("expo.modules.devmenu.", "expo-dev-client"),
    ("expo.modules.updates.", "expo-updates"),
    ("expo.modules.font.", "expo-font"),
    ("expo.modules.constants.", "expo-constants"),
    ("expo.modules.statusbar.", "expo-status-bar"),
    ("expo.modules.asset.", "expo-asset"),
    ("expo.modules.image.", "expo-image"),
    ("expo.modules.camera.", "expo-camera"),
    ("expo.modules.notifications.", "expo-notifications"),
];

/// EXPO-003: an app log line saying an Expo native module's class is missing from the build
/// (for example `java.lang.ClassNotFoundException: expo.modules.splashscreen.SplashScreenManager`
/// after `create-expo-app` + `expo prebuild` without `expo-splash-screen`: the app stays on its
/// splash screen). Returns a Runtime problem with the package to install, or `None`.
#[must_use]
pub fn missing_expo_module(line: &str) -> Option<Diagnostic> {
    let at = line.find("ClassNotFoundException: ")? + "ClassNotFoundException: ".len();
    let class: String = line[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '$')
        .collect();
    if !class.starts_with("expo.modules.") {
        return None;
    }
    let package = EXPO_MODULES
        .iter()
        .find(|(prefix, _)| class.starts_with(prefix))
        .map(|(_, p)| *p);
    let (message, fix) = match package {
        Some(p) => (
            format!("The app's native build is missing the Expo module {p} (java.lang.ClassNotFoundException: {class}); parts of the app that need it do not work (without expo-splash-screen the app stays on its splash screen)."),
            format!("Run `npx expo install {p}` in the project, then run again (the native app is rebuilt)."),
        ),
        None => (
            format!("The app's native build is missing an Expo module (java.lang.ClassNotFoundException: {class})."),
            "Install the Expo package that provides this class with `npx expo install <package>`, then run again (the native app is rebuilt).".to_string(),
        ),
    };
    let mut d = make(
        Category::Runtime,
        false,
        Severity::Error,
        "expo",
        &message,
        None,
        None,
        None,
        Vec::new(),
    );
    d.fix = Some(fix);
    Some(d)
}

/// The fix for the Windows path limit (RN-001).
pub const LONG_PATH_FIX: &str = "The project's path is too long for Windows (260 characters). Move the project to a shorter folder, such as C:\\dev\\app, delete android\\app\\.cxx and run again. `tumr admin enable-long-paths` helps Gradle and Node, not ninja (the C++ build of React Native native modules).";

/// A known fix for this message, if any.
#[must_use]
pub fn fix_for(message: &str) -> Option<String> {
    let m = message.to_ascii_lowercase();
    [
        "longer than 260 characters",
        "filename too long",
        "filename or extension is too long",
        "path too long",
    ]
    .iter()
    .any(|p| m.contains(p))
    .then(|| LONG_PATH_FIX.to_string())
}

/// A build or runtime [`Problem`] from an adapter (Gradle, kotlinc, javac, AAPT, Dart, Flutter,
/// Metro, React Native).
#[must_use]
pub fn from_problem(p: &Problem) -> Diagnostic {
    let category =
        rule_category(&p.message).unwrap_or_else(|| source_default(&p.source, &p.message));
    let app = p.file.as_deref().is_some_and(is_app_file);
    make(
        category,
        app,
        p.severity,
        &p.source,
        &p.message,
        p.file.clone(),
        p.line,
        p.column,
        Vec::new(),
    )
}

/// Java/Kotlin package prefixes that are never the app's own code.
const FRAMEWORK_FRAMES: &[&str] = &[
    "android.",
    "androidx.",
    "java.",
    "javax.",
    "jdk.",
    "sun.",
    "kotlin.",
    "kotlinx.",
    "dalvik.",
    "libcore.",
    "com.android.",
    "com.google.android.",
    "com.google.firebase.",
    "io.flutter.",
    "com.facebook.react.",
    "com.facebook.hermes.",
    "com.facebook.jni.",
    "com.swmansion.",
    "expo.modules.",
    "okhttp3.",
    "okio.",
    "retrofit2.",
    "org.jetbrains.",
    "org.chromium.",
];

/// `at a.b.C.m(File.kt:12)` → `a.b.C.m` belongs to the app (not a framework / library frame).
#[must_use]
pub fn is_app_frame(frame: &str) -> bool {
    let f = frame.trim().trim_start_matches("at ").trim();
    let class = f.split('(').next().unwrap_or(f);
    !class.is_empty() && !FRAMEWORK_FRAMES.iter().any(|p| class.starts_with(p))
}

fn frame_location(frame: &str) -> Option<(String, u32)> {
    let open = frame.rfind('(')?;
    let inner = frame[open + 1..].trim_end_matches(')');
    let (file, line) = inner.rsplit_once(':')?;
    (file.contains('.') && !line.is_empty() && line.chars().all(|c| c.is_ascii_digit()))
        .then(|| (file.to_string(), line.parse().ok()))
        .and_then(|(f, l)| Some((f, l?)))
}

/// AUD-P2-17: the headline and stack a person reads first. Android wraps the real error
/// ("Unable to start activity …"); the innermost `Caused by:` is what went wrong. The app's own
/// frames come first, then the whole trace as logcat printed it (outer exception first).
fn crash_story(c: &CrashEvent) -> (String, Vec<String>) {
    let innermost = c
        .stack
        .iter()
        .rev()
        .find_map(|l| l.strip_prefix("Caused by: "));
    let is_frame = |l: &str| l.starts_with("at ");
    let app: Vec<String> = c
        .stack
        .iter()
        .filter(|l| is_frame(l) && is_app_frame(l))
        .cloned()
        .collect();
    if innermost.is_none() && app.first() == c.stack.first() {
        return (c.message.clone(), c.stack.clone());
    }
    let mut stack = app.clone();
    stack.push(format!("Full trace: {}", c.message));
    stack.extend(
        c.stack
            .iter()
            .filter(|l| !(is_frame(l) && app.contains(l)))
            .cloned(),
    );
    (
        innermost.map_or_else(|| c.message.clone(), str::to_string),
        stack,
    )
}

/// A crash from the crash buffer. The location is the first app frame when there is one (the
/// collector's own `file`/`line` is the first frame of any kind).
#[must_use]
pub fn from_crash(c: &CrashEvent) -> Diagnostic {
    let (app, file, line) = match c.kind {
        CrashKind::Fatal => match c
            .stack
            .iter()
            .filter(|f| f.starts_with("at ") && is_app_frame(f))
            .find_map(|f| frame_location(f))
        {
            Some((f, l)) => (true, Some(f), Some(l)),
            None => (false, c.file.clone(), c.line),
        },
        // the app's own native library lives under /data/app/<package>…
        CrashKind::Native => (c.stack.iter().any(|f| f.contains("/data/app/")), None, None),
    };
    let (message, stack) = match c.kind {
        CrashKind::Fatal => crash_story(c),
        CrashKind::Native => (c.message.clone(), c.stack.clone()),
    };
    make(
        Category::Crash,
        app,
        Severity::Error,
        "logcat",
        &message,
        file,
        line,
        None,
        stack,
    )
}

/// A JavaScript error the React Native app logged (render error, uncaught exception,
/// `console.error`). The location is the source line Metro mapped it to, when it could; the
/// innermost app component is named in the message either way.
#[must_use]
pub fn from_js_error(e: &JsError) -> Diagnostic {
    let message = match e.components.first() {
        Some(c) => format!("{} (in component <{c}>)", e.message),
        None => e.message.clone(),
    };
    let category = rule_category(&e.message).unwrap_or(Category::Runtime);
    let located = e.file.as_deref().is_some_and(is_app_file);
    make(
        category,
        located || !e.components.is_empty(),
        if e.warning {
            Severity::Warning
        } else {
            Severity::Error
        },
        "react-native",
        &message,
        e.file.clone(),
        e.line,
        e.column,
        e.stack.clone(),
    )
}

/// TB-09: an error of a web page in a `WebView` or of Flutter code inside the app, with the
/// place in the project when it is known.
#[must_use]
pub fn from_embedded_error(
    source: &str,
    message: &str,
    file: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    stack: Vec<String>,
) -> Diagnostic {
    let category = rule_category(message).unwrap_or(Category::Runtime);
    let located = file.as_deref().is_some_and(is_app_file);
    make(
        category,
        located,
        Severity::Error,
        source,
        message,
        file,
        line,
        column,
        stack,
    )
}

/// An Application Not Responding report.
#[must_use]
pub fn from_anr(a: &AnrEvent) -> Diagnostic {
    let msg = match &a.reason {
        Some(r) => format!("ANR in {}: {r}", a.package),
        None => format!("ANR in {}", a.package),
    };
    make(
        Category::Crash,
        false,
        Severity::Error,
        "logcat",
        &msg,
        None,
        None,
        None,
        Vec::new(),
    )
}

/// Free text from any other layer (session, device, supervisor): rules, else `fallback`.
#[must_use]
pub fn from_message(source: &str, message: &str, fallback: Category) -> Diagnostic {
    let category = rule_category(message).unwrap_or(fallback);
    make(
        category,
        false,
        Severity::Error,
        source,
        message,
        None,
        None,
        None,
        Vec::new(),
    )
}

/// An adapter's error. A build failure becomes one diagnostic per problem it carries.
#[must_use]
pub fn from_adapter_error(e: &AdapterError) -> Vec<Diagnostic> {
    match e {
        AdapterError::BuildFailed { summary, problems } if problems.is_empty() => {
            vec![from_message("gradle", summary, Category::Build)]
        }
        AdapterError::BuildFailed { summary, problems } => {
            // TB-15: errors before warnings; when the tools reported only warnings (a deprecation
            // note), the failure itself comes first, so the cause is never left out
            let mut v: Vec<Diagnostic> = Vec::new();
            if !problems.iter().any(|p| p.severity == Severity::Error) {
                v.push(from_message("gradle", summary, Category::Build));
            }
            v.extend(
                problems
                    .iter()
                    .filter(|p| p.severity == Severity::Error)
                    .map(from_problem),
            );
            v.extend(
                problems
                    .iter()
                    .filter(|p| p.severity != Severity::Error)
                    .map(from_problem),
            );
            v
        }
        AdapterError::Missing(m)
        | AdapterError::NotApplicable(m)
        | AdapterError::Unsupported(m) => {
            vec![from_message("adapter", m, Category::Environment)]
        }
        AdapterError::InstallFailed(m) => vec![from_message("install", m, Category::Device)],
        AdapterError::LaunchFailed(m) => vec![from_message("launch", m, Category::Runtime)],
        AdapterError::Failed(m) => vec![from_message("adapter", m, Category::Environment)],
        AdapterError::Stopped => Vec::new(),
    }
}

#[cfg(test)]
mod tb15_tests {
    use super::*;

    /// TB-70: a build TUMR ended itself is nothing the agent or the user has to fix.
    #[test]
    fn a_stopped_build_is_no_problem() {
        assert_eq!(from_adapter_error(&AdapterError::Stopped), []);
        assert!(tumr_adapter::was_stopped(None));
    }

    fn p(severity: Severity, message: &str) -> Problem {
        Problem {
            severity,
            message: message.into(),
            file: None,
            line: None,
            column: None,
            source: "gradle".into(),
        }
    }

    #[test]
    fn the_build_failure_comes_before_warnings() {
        // TB-15 (POC-05): only a deprecation warning was reported, the failed Node task was lost
        let e = AdapterError::BuildFailed {
            summary: "Execution failed for task ':app:createBundleReleaseJsAndAssets'".into(),
            problems: vec![p(
                Severity::Warning,
                "'org.jetbrains.kotlin.android' is deprecated",
            )],
        };
        let d = from_adapter_error(&e);
        assert_eq!(d.len(), 2);
        assert!(
            d[0].message.contains("createBundleReleaseJsAndAssets"),
            "{}",
            d[0].message
        );
        assert!(
            !e.to_string().contains("first problem"),
            "a warning is not named as the cause: {e}"
        );
        // with an error among them: that error first, warnings after
        let e = AdapterError::BuildFailed {
            summary: "Compilation error".into(),
            problems: vec![
                p(Severity::Warning, "w"),
                p(Severity::Error, "Unresolved reference: foo"),
            ],
        };
        let d = from_adapter_error(&e);
        assert_eq!(d[0].message, "Unresolved reference: foo");
        assert!(
            e.to_string()
                .contains("first problem: Unresolved reference: foo"),
            "{e}"
        );
    }
}
