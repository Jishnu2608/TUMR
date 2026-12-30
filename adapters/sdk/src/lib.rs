//! Framework adapter contract (ADP-001, Phase 3 step 3.1).
//!
//! The Core holds no framework logic (`master_build` §6): every framework is an [`Adapter`] that
//! declares its [`Capabilities`] and turns a project folder into a running app on a device.
//!
//! | Item | Meaning |
//! |---|---|
//! | [`Adapter::detect`] | Confidence 0–100 that a folder is this framework's project |
//! | [`Adapter::validate`] | What is missing before a run (tools, wrapper, SDK) — with a fix |
//! | [`Adapter::start`] | Build, install, launch; returns a [`RunningApp`] |
//! | [`RunningApp::reload`] | `Hot` / `Restart` / `Full` — only what the capabilities declare; anything else is [`AdapterError::Unsupported`] |
//! | [`Event`] | Progress, log lines, structured [`Problem`]s (file and line), app started / reloaded / stopped |
//! | [`contract`] | Test kit every adapter must pass (static rules + a live scenario) |
//!
//! Long-running tools (Gradle, `flutter run`) run through the Supervisor in the run's process
//! group, so a session stop ends them and everything they started (Gradle daemon, Dart VM).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tumr_device::server::AdbServer;
use tumr_supervisor::Supervisor;

pub mod contract;
pub mod heap;
pub mod per_cpu;
pub mod problems;
pub mod signing;
pub mod testing;

pub use tumr_resolver::project::Framework;

/// What an adapter can do. The Core never assumes more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[allow(clippy::struct_excessive_bools)] // independent yes/no capabilities
pub struct Capabilities {
    /// Code changes applied to the running app, state kept (Flutter hot reload, Fast Refresh).
    pub hot_reload: bool,
    /// App restarted in place without a native rebuild (Flutter hot restart).
    pub hot_restart: bool,
    /// Rebuilds reuse previous work (Gradle incremental build + daemon).
    pub incremental_build: bool,
    /// Build errors arrive as structured events, not only as console text.
    pub structured_build_events: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReloadKind {
    /// Keep state, apply changed code.
    Hot,
    /// Restart the app without a native rebuild.
    Restart,
    /// Rebuild, reinstall, relaunch.
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// A build or runtime problem with its location, when the tool reports one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// Tool that reported it: `kotlinc`, `javac`, `gradle`, `dart`, `flutter`, ...
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Building,
    Installing,
    Launching,
    Reloading,
}

/// What an adapter reports while it works.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Phase {
        phase: Phase,
        message: String,
    },
    Log {
        line: String,
    },
    Problem(Problem),
    AppStarted {
        package: String,
        pid: Option<u32>,
    },
    Reloaded {
        kind: ReloadKind,
        ms: u64,
    },
    AppStopped {
        reason: String,
    },
    /// TB-110: the runtime errors in these saved files came from the code before the save.
    Repaired {
        files: Vec<String>,
    },
}

/// Receives events (the Core forwards them to the session and to clients).
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// A sink that drops everything.
#[must_use]
pub fn null_sink() -> Sink {
    Arc::new(|_| {})
}

/// Something that must be fixed before a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub message: String,
    pub fix: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    /// The folder is not this adapter's kind of project.
    NotApplicable(String),
    /// A tool or file the run needs is missing (see [`Adapter::validate`]).
    Missing(String),
    /// The build failed; `problems` holds what the tools reported.
    BuildFailed {
        summary: String,
        problems: Vec<Problem>,
    },
    InstallFailed(String),
    LaunchFailed(String),
    /// The capability is not declared.
    Unsupported(String),
    /// Anything else (process could not start, protocol error, ...).
    Failed(String),
    /// TB-70: TUMR ended the build itself (Stop, Cancel, shutdown): no problem of the app.
    Stopped,
}

/// TB-70: whether TUMR ended this process, as opposed to one that ended on its own. A process the
/// supervisor no longer knows was ended by it too.
#[must_use]
pub fn was_stopped(status: Option<&tumr_supervisor::ProcessStatus>) -> bool {
    status.is_none_or(|s| s.state == tumr_supervisor::RunState::Stopped)
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotApplicable(m) => write!(f, "not a project for this adapter: {m}"),
            Self::Stopped => write!(f, "the build was stopped"),
            Self::Missing(m) => write!(f, "missing: {m}"),
            Self::BuildFailed { summary, problems } => {
                write!(f, "build failed: {summary}")?;
                // TB-15: the first error, not a warning the tools printed before it
                let first = problems
                    .iter()
                    .find(|p| p.severity == Severity::Error)
                    .or_else(|| problems.first());
                if let Some(p) = first.filter(|p| p.severity == Severity::Error) {
                    write!(f, " (first problem: {}", p.message)?;
                    if let (Some(file), Some(line)) = (&p.file, p.line) {
                        write!(f, " at {file}:{line}")?;
                    }
                    write!(f, ")")?;
                }
                Ok(())
            }
            Self::InstallFailed(m) => write!(f, "install failed: {m}"),
            Self::LaunchFailed(m) => write!(f, "launch failed: {m}"),
            Self::Unsupported(m) => write!(f, "not supported: {m}"),
            Self::Failed(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for AdapterError {}

/// The device a run targets (the product's private adb server + serial).
#[derive(Debug, Clone)]
pub struct DeviceTarget {
    pub serial: String,
    pub adb: AdbServer,
}

/// Everything an adapter gets from the Core for one run.
#[derive(Debug, Clone)]
pub struct AdapterContext {
    pub project: PathBuf,
    /// Isolated child environment (tumr-env recipe: `JAVA_HOME`, `ANDROID_HOME`, `FLUTTER_ROOT`, `PATH`,
    /// `ANDROID_USER_HOME`, `TEMP`, adb port, ...).
    pub env: HashMap<String, String>,
    pub sdk: PathBuf,
    pub jdk_home: Option<PathBuf>,
    pub flutter_root: Option<PathBuf>,
    pub device: DeviceTarget,
    pub supervisor: Supervisor,
    /// Supervisor group of this run (`run:<session id>`): stopped with the session.
    pub group: String,
    /// TB-40: Supervisor group of the project's build tools (`tools:<project>`), such as the
    /// Gradle daemon: it outlives a run, so running the same project again builds warm. Ended
    /// by `tumr run --stop`, a run of another project, or the Core stopping.
    pub tools_group: String,
    pub log_dir: PathBuf,
    /// TB-02: the app module the user chose (`tumr run --module`); `None`: `app`, else the
    /// first module that applies `com.android.application`.
    pub module: Option<String>,
}

/// A framework adapter.
pub trait Adapter: Send + Sync {
    /// Stable id: `gradle-android`, `flutter`, ...
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn frameworks(&self) -> &'static [Framework];
    fn capabilities(&self) -> Capabilities;
    /// 0 = not this framework; 100 = certain.
    fn detect(&self, root: &Path) -> u8 {
        let d = tumr_resolver::detect::detect(root);
        if self.frameworks().contains(&d.framework) {
            d.confidence
        } else {
            0
        }
    }
    /// Problems to fix before [`Adapter::start`]; empty = ready.
    fn validate(&self, ctx: &AdapterContext) -> Vec<Issue>;
    /// Builds, installs and launches the app.
    fn start(&self, ctx: &AdapterContext, sink: Sink) -> Result<Box<dyn RunningApp>, AdapterError>;
    /// TB-18: builds the debug APK and touches no device (`ctx.device.serial` is empty).
    ///
    /// # Errors
    /// The build failed, or this framework has no build-only step.
    fn build(&self, _ctx: &AdapterContext, _sink: &Sink) -> Result<Built, AdapterError> {
        Err(AdapterError::Unsupported(format!(
            "`tumr build` makes the debug APK of Kotlin and Java projects; for {} use `tumr run`, or `tumr build --release`",
            self.display_name()
        )))
    }
    /// TB-01: builds the release APK and AAB, signed as the project says; touches no device.
    ///
    /// # Errors
    /// The build failed, or this framework has no release build.
    fn build_release(
        &self,
        _ctx: &AdapterContext,
        _sink: &Sink,
    ) -> Result<Vec<PathBuf>, AdapterError> {
        Err(AdapterError::Unsupported(format!(
            "{} projects have no Android release build",
            self.display_name()
        )))
    }
    /// TB-77: runs the project's unit tests on this PC; touches no device. Failed tests are part of
    /// the answer, not an error.
    ///
    /// # Errors
    /// The tests did not compile or could not run, or this framework has none.
    fn test(&self, _ctx: &AdapterContext, _sink: &Sink) -> Result<testing::Tested, AdapterError> {
        Err(AdapterError::Unsupported(format!(
            "{} projects have no unit tests TUMR can run",
            self.display_name()
        )))
    }
    /// TB-11: starts only the project's dev server and links it to the device (`adb reverse`),
    /// next to whatever runs there; installs and opens nothing on the device.
    ///
    /// # Errors
    /// The project has no dev server of its own, or it did not start.
    fn serve(&self, _ctx: &AdapterContext, _sink: Sink) -> Result<Box<dyn Served>, AdapterError> {
        Err(AdapterError::Unsupported(format!(
            "{} projects have no dev server that runs on its own; use `tumr run`",
            self.display_name()
        )))
    }
    /// TMW-03: problems to fix before [`Adapter::preview`]. Default: as for a run.
    fn validate_preview(&self, ctx: &AdapterContext) -> Vec<Issue> {
        self.validate(ctx)
    }
    /// TMW-03: opens the project inside `host` (TUMR Mate) instead of installing it as its own app.
    /// The answer is a running app like any other: saved changes, problems and stopping work alike.
    ///
    /// # Errors
    /// The project did not build or open, or this framework cannot be previewed yet.
    fn preview(
        &self,
        _ctx: &AdapterContext,
        _host: Arc<dyn PreviewHost>,
        _sink: Sink,
    ) -> Result<Box<dyn RunningApp>, AdapterError> {
        Err(AdapterError::Unsupported(format!(
            "{} projects do not open in TUMR Mate yet; use `tumr run`",
            self.display_name()
        )))
    }
    /// ADP-006: what a saved file needs (`rel` is relative to the project, `/`-separated).
    /// `None`: nothing (not a source file, or the framework applies it by itself).
    /// Generated folders are filtered out before (see [`ignored`]).
    fn change_kind(&self, _rel: &str) -> Option<ReloadKind> {
        None
    }
}

/// TMW-03: what an app that shows projects needs to open one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewProject {
    /// The dev server as the device reaches it (`localhost:8081`).
    pub url: Option<String>,
    /// React Native and Expo: the component the entry registers.
    pub component: Option<String>,
    /// React Native and Expo: the entry's path on the dev server, without its extension.
    pub entry: Option<String>,
    /// Expo: the project's own app config as JSON (`Constants.expoConfig`).
    pub config: Option<String>,
    /// The built file, for frameworks without a dev server.
    pub file: Option<PathBuf>,
}

/// TMW-03: the app that shows projects (TUMR Mate) on the run's device. It holds one at a time.
pub trait PreviewHost: Send + Sync + std::fmt::Debug {
    /// The host's Android package.
    fn package(&self) -> &str;
    /// The host starts and comes to the front while the project is still being prepared.
    fn wake(&self) {}
    /// Opens the project; one that is open there closes first.
    ///
    /// # Errors
    /// The host refused it or did not answer.
    fn open(&self, project: &PreviewProject, sink: &Sink) -> Result<(), AdapterError>;
    /// Loads the project's code again, with the project open.
    ///
    /// # Errors
    /// The host did not answer.
    fn reload(&self) -> Result<(), AdapterError>;
    /// Closes the project; the host stays.
    fn close(&self);
    /// Whether the project is open, as far as the host has told (not closed, not crashed).
    fn is_open(&self) -> bool;
    /// Waits until the project shows something of its own on the device, at most `limit`: large
    /// projects start for many seconds after their code has arrived (MATE-113). `false` when it does
    /// not (yet): still starting, closed, or stopped by an error, which is reported by itself.
    fn wait_shown(&self, limit: Duration) -> bool;
    /// Asks the host itself: after a restart of the device it could tell nothing.
    fn still_open(&self) -> bool;
}

/// MATE-167: what one more device needs to show the project that runs, from the same dev server.
#[derive(Debug, Clone)]
pub struct Shared {
    /// The server's port, the same on this PC and on the device.
    pub port: u16,
    pub project: PreviewProject,
    /// The server brings saved files into the open project by itself.
    pub refreshes: bool,
    /// After a moment without its server the open project connects again by itself.
    pub returns: bool,
}

/// TB-18: what [`Adapter::build`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub apk: PathBuf,
    /// Nothing changed since the last build, so its APK is the current one.
    pub reused: bool,
}

/// TB-11: a dev server started by [`Adapter::serve`].
pub trait Served: Send {
    /// The port, the same on this PC and on the device.
    fn port(&self) -> u16;
    /// Whether the server still runs.
    fn alive(&self) -> bool;
    /// Sets the device link again (a restarted device or a replugged phone forgets it).
    ///
    /// # Errors
    /// adb could not reach the device.
    fn link(&self) -> Result<(), AdapterError>;
    /// Stops the server and removes the link.
    fn stop(self: Box<Self>);
}

/// Folders tools generate or own; changes there never trigger a reload.
pub const IGNORED_DIRS: &[&str] = &[
    // written by web frameworks all the time while they run; a save in between was noticed late
    ".next",
    ".vite",
    ".svelte-kit",
    ".astro",
    ".nuxt",
    ".output",
    ".angular",
    ".parcel-cache",
    ".turbo",
    ".git",
    ".idea",
    ".vscode",
    ".gradle",
    ".kotlin",
    ".cxx",
    ".dart_tool",
    ".expo",
    ".tumr",
    "build",
    "node_modules",
    "Pods",
];

/// Whether a project-relative path is generated output or tool state.
#[must_use]
pub fn ignored(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    rel.split('/').any(|seg| IGNORED_DIRS.contains(&seg))
        // tools rewrite these on every run (Flutter: android/local.properties)
        || name == "local.properties"
        || name.starts_with("GeneratedPluginRegistrant.")
        || name.ends_with('~')
        || std::path::Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("tmp"))
        || name.starts_with(".#")
}

/// The stronger of two reloads (`Full` > `Restart` > `Hot`).
#[must_use]
pub fn stronger(a: Option<ReloadKind>, b: Option<ReloadKind>) -> Option<ReloadKind> {
    let rank = |k: Option<ReloadKind>| match k {
        None => 0,
        Some(ReloadKind::Hot) => 1,
        Some(ReloadKind::Restart) => 2,
        Some(ReloadKind::Full) => 3,
    };
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

/// TB-53: a web page as it stands on the screen, in device pixels from its own top left corner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub height: i32,
    pub elements: Vec<PageElement>,
}

/// One visible element of a [`Page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageElement {
    pub text: String,
    /// `Button`, `EditText`, `Image` or `TextView`, like Android's own names.
    pub class: &'static str,
    /// The element's HTML id.
    pub id: String,
    /// `[left, top, right, bottom]`
    pub bounds: [i32; 4],
    pub clickable: bool,
    pub focused: bool,
}

/// A running app started by an adapter.
pub trait RunningApp: Send + std::fmt::Debug {
    /// Android package (`com.example.app`).
    fn package(&self) -> &str;
    /// Applies changes; returns how long it took. Kinds outside the capabilities return
    /// [`AdapterError::Unsupported`].
    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError>;
    /// Whether the app (and the adapter's tool, if it needs one) still runs.
    fn is_alive(&mut self) -> bool;
    /// TB-47: files were saved that the framework applies by itself (`change_kind` said `None`);
    /// reports errors in them that the framework tells only the app's screen. Default: nothing.
    fn check_saved(&mut self, _files: &[String], _sink: &Sink) {}
    /// TB-49: the port of the bundler that can tell where the app's JavaScript errors were thrown
    /// (Metro). Default: none.
    fn bundler_port(&self) -> Option<u16> {
        None
    }
    /// MATE-167: what the project's dev server gives to more devices. Default: nothing, as the
    /// project is built into a file.
    fn shared(&self) -> Option<Shared> {
        None
    }
    /// USB-204: the phone came back after an unplug, reboot or adb restart; restores what lives
    /// on the device side of adb (port reverses). Default: nothing to restore.
    ///
    /// # Errors
    /// The restore failed (the caller reports it; the app may need a new run).
    fn device_back(&mut self, _sink: &Sink) -> Result<(), AdapterError> {
        Ok(())
    }
    /// TB-53: for a web app, what its page shows, asked from the page itself. Default: nothing.
    fn page(&mut self) -> Option<Page> {
        None
    }
    /// WEB-MOBILE-01: for an app that also shows the user's own content (a web app in the
    /// user's Chrome), whether the run's own content is what the screen shows. Screens are read
    /// for agents only when it is. `None`: the app shows nothing but the run's content.
    fn shows_run_content(&mut self) -> Option<bool> {
        None
    }

    /// TB-121: whether the first picture of the run can be seen, for apps that can tell it
    /// themselves; `None` for the others.
    fn drawn(&mut self) -> Option<bool> {
        None
    }
    /// Stops the app and the adapter's own tool (Flutter tool, Metro). Background helpers in
    /// the run's Supervisor group (Gradle daemon) stay warm until the Core ends the run, so a
    /// device switch or a restart does not pay their start-up again.
    fn stop(self: Box<Self>);
}

/// Picks the adapter with the highest detection confidence (≥ 40).
#[must_use]
pub fn choose<'a>(adapters: &'a [Box<dyn Adapter>], root: &Path) -> Option<(&'a dyn Adapter, u8)> {
    adapters
        .iter()
        .map(|a| (a.as_ref(), a.detect(root)))
        .filter(|(_, c)| *c >= 40)
        .max_by_key(|(_, c)| *c)
}

#[cfg(test)]
mod watch_tests {
    use super::*;

    #[test]
    fn generated_paths_are_ignored() {
        for p in [
            "build/app/outputs/x.apk",
            "android/app/build/tmp/a",
            "node_modules/react/index.js",
            ".dart_tool/package_config.json",
            "android/local.properties",
            "android/app/src/main/java/io/flutter/plugins/GeneratedPluginRegistrant.java",
            "lib/main.dart~",
            ".git/HEAD",
        ] {
            assert!(ignored(p), "{p}");
        }
        for p in [
            "lib/main.dart",
            "App.js",
            "app/src/main/kotlin/A.kt",
            "android/app/build.gradle.kts",
        ] {
            assert!(!ignored(p), "{p}");
        }
        assert_eq!(
            stronger(Some(ReloadKind::Hot), Some(ReloadKind::Full)),
            Some(ReloadKind::Full)
        );
        assert_eq!(stronger(None, Some(ReloadKind::Hot)), Some(ReloadKind::Hot));
        assert_eq!(
            stronger(Some(ReloadKind::Restart), None),
            Some(ReloadKind::Restart)
        );
    }
}
