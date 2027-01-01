//! `tumr` — command-line interface of the Toolchain Universal Mobile Runtime (CLI-001).
//!
//! Commands now: `status`, `start`, `stop`, `doctor`, `plan`, `install`, `components`, `remove`,
//! `repair`, `clean`, `admin`, `project`, `trust`, `device list|profiles|create|boot|stop|use|posture`, `session`, `app`, `screenshot`, `ui`, `input`. More (`run`, `device`, `logs`, `mcp`, …)
//! arrive with later tasks.
//!
//! Exit codes: 0 success · 1 failure / not running (status) / failing checks (doctor) · 2 usage error.

mod agent_clients;
mod agent_cmd;
mod agent_hook;
mod agent_local;
mod agent_open;
mod agent_repair;
mod agent_restart;
mod agent_setup;
mod agy_plugin;
mod core_process;
mod create_cmd;
mod device_cmd;
mod diag_cmd;
mod env_print;
mod install_cmd;
mod manage_cmd;
mod mate_cmd;
mod mcp_cmd;
mod path_cmd;
mod person;
mod plan_print;
mod preview_cmd;
mod project_cmd;
mod rpc_cmd;
mod run_cmd;
mod session_cmd;
mod update_cmd;
mod update_hint;

use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use serde_json::Value;
use tumr_api::methods::{
    self, CheckStatus, CoreInfo, DoctorReport, ProjectPlanParams, ShutdownAccepted,
};

use crate::core_process::CoreTarget;

#[derive(Debug, Parser)]
#[command(
    name = "tumr",
    version,
    about = "Toolchain Universal Mobile Runtime — run and preview mobile apps next to your coding agent"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum KeyAction {
    /// Show TUMR's and Android Studio's debug keys with their fingerprints (for Google sign-in,
    /// Firebase and Maps), and which one signs the project's builds.
    Show {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Sign the project's builds with another debug key. The key is read where it is.
    Use {
        /// `studio` (Android Studio's on this PC), `tumr` (the default: the project's own key,
        /// else TUMR's) or the path of a debug keystore.
        key: String,
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum MateAction {
    /// TUMR Mate's version and engines on the device, and the fingerprint of TUMR's debug key.
    Status {
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// What of a project will not work in TUMR Mate, before anything is built: each feature, the
    /// file it is in and what it means. Reads files only. Exit codes: 0 it opens in TUMR Mate,
    /// 1 failed, 2 wrong use, 3 it needs another way (its own app, a custom Mate, its packages).
    Check {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        /// Phone id or emulator serial (default: the device in use; none is needed).
        #[arg(long)]
        device: Option<String>,
        /// Another Mate's package (default: the standard Mate).
        #[arg(long)]
        mate: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The QR code that installs TUMR Mate on a phone without a cable: scan it with the phone's
    /// camera. Exit codes: 0 shown, 1 TUMR Mate has no release yet.
    Qr,
    /// Connect a phone over Wi-Fi, without a cable: shows a QR code for TUMR Mate on the phone,
    /// after asking. The code works once, for five minutes. Exit codes: 0 paired, 1 the code
    /// expired or it failed, 3 no person confirmed it.
    Pair {
        /// The paired phones, and whether they are here.
        #[arg(long, conflicts_with_all = ["forget", "off", "on"])]
        list: bool,
        /// End the pairing of a phone (its name or id).
        #[arg(long, value_name = "PHONE", conflicts_with_all = ["off", "on"])]
        forget: Option<String>,
        /// Put a device first (its name or id): it gets a project when nobody names a device and it is
        /// here.
        #[arg(long, value_name = "PHONE", conflicts_with_all = ["list", "forget", "off", "on"])]
        first: Option<String>,
        /// Where a project opens: `on`: on all of your devices that are here, at the same time; `off`:
        /// on the first one that is here.
        #[arg(long, value_name = "ON|OFF", value_parser = ["on", "off"], conflicts_with_all = ["list", "forget", "first", "off", "on"])]
        together: Option<String>,
        /// No phone may connect over Wi-Fi; the pairings stay.
        #[arg(long, conflicts_with = "on")]
        off: bool,
        /// Paired phones may connect again.
        #[arg(long)]
        on: bool,
    },
    /// A finished copy of a web, React Native or Expo project in TUMR Mate that runs without this
    /// PC, to show it to somebody. An entry of its own in Mate's list; the project stays beside it.
    Demo {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
    },
    /// Install or update TUMR Mate on the device: downloads its release (or takes `--apk`), shows
    /// what happens and asks first. An update keeps the projects in Mate. Exit codes: 0 installed, 1 failed, 2 wrong use, 3 it was not
    /// confirmed or cannot replace the Mate on the device.
    Install {
        /// Mate's APK file (default: its release).
        #[arg(long)]
        apk: Option<std::path::PathBuf>,
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
        /// Install without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Build a TUMR Mate with the native modules of your projects, for a project that needs modules
    /// TUMR Mate does not have. It is an app of its own beside the standard one and holds what the
    /// projects it was built for need together. Shows what goes in and asks first. Exit codes:
    /// 0 built and installed, or not needed, 1 failed, 2 wrong use, 3 not confirmed or tools missing.
    Build {
        /// Project folders.
        #[arg(default_value = ".")]
        paths: Vec<std::path::PathBuf>,
        /// Leave out what earlier projects needed.
        #[arg(long)]
        only: bool,
        /// Folder of TUMR Mate's source (default: its release).
        #[arg(long)]
        source: Option<std::path::PathBuf>,
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
        /// Build without asking.
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Open a project in TUMR Mate, without installing it: React Native, Expo, Flutter, web, Kotlin
    /// or Java. Saved changes show in the open project; Kotlin and Java are built and opened
    /// again. With `--full` any Android project runs as its own app, which TUMR Mate's list
    /// opens too. Without either, the way chosen last. Stays and says what happens until Ctrl+C,
    /// which closes the project; without a person at the terminal it ends when the project is
    /// open. Exit codes: 0 opened, 1 failed, 2 wrong use, 3 a choice is needed (limits, its own
    /// app, no TUMR Mate on the device).
    Start {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        /// Phone id (`d-…`); default: the emulator.
        #[arg(long)]
        device: Option<String>,
        /// Emulator size class, as in `tumr run`.
        #[arg(long)]
        profile: Option<String>,
        /// In TUMR Mate, also when parts of it will not work there.
        #[arg(long, conflicts_with = "full")]
        preview: bool,
        /// As its own app, without an icon on the home screen: TUMR Mate's list opens it.
        #[arg(long)]
        full: bool,
        /// With `--full`: with its icon (`--show-icon=false`: without it again).
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, requires = "full")]
        show_icon: Option<bool>,
        /// Install a missing TUMR Mate, or the Flutter it needs, without asking.
        #[arg(long)]
        yes: bool,
        /// Print the result as JSON and end.
        #[arg(long)]
        json: bool,
    },
    /// The projects that TUMR opened in TUMR Mate or installed as their own app on the device.
    List {
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Remove own apps that TUMR installed, with their data on the device. With project names or
    /// folders: those projects only, also their data in TUMR Mate. The projects on this PC stay.
    /// Shows what goes and asks first. Exit codes: 0 done, 1 failed, 3 not confirmed.
    Clean {
        /// Folders or names as in `tumr mate list` (default: every own app).
        projects: Vec<String>,
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
        /// Remove without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Close the project that is open in TUMR Mate.
    Stop,
    /// Hand a built project to TUMR Mate and open it (for work on TUMR Mate itself; `start` will
    /// build and send a project by itself).
    #[command(hide = true)]
    Send {
        /// The project's folder: its name and identity in Mate.
        path: std::path::PathBuf,
        /// apk (Kotlin, Java), flutter, react-native or web.
        #[arg(long)]
        engine: String,
        /// The built file: the APK, or a ZIP of Flutter's `build/flutter_assets`.
        #[arg(long)]
        file: Option<std::path::PathBuf>,
        /// The dev server as the phone reaches it (react-native, web).
        #[arg(long)]
        url: Option<String>,
        /// React Native: the registered component.
        #[arg(long)]
        component: Option<String>,
        /// Another Mate's package (default: the standard Mate).
        #[arg(long)]
        mate: Option<String>,
        /// Phone id or emulator serial (default: the device in use).
        #[arg(long)]
        device: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum Command {
    /// TUMR Create: a new, minimal Expo, React Native, Flutter, Kotlin or Java project. Asks for
    /// what the flags leave out (in a terminal). Exit codes: 0 created, 1 failed (rolled back),
    /// 2 invalid input, 3 cancelled, 4 a creation tool is missing.
    Create {
        /// expo, react-native, flutter, kotlin or java.
        #[arg(long)]
        framework: Option<String>,
        /// The project's name (also the new folder's name with --parent).
        #[arg(long)]
        name: Option<String>,
        /// Android application id; default com.example.<name>.
        #[arg(long)]
        package_id: Option<String>,
        /// An existing, empty folder that becomes the project.
        #[arg(long)]
        path: Option<std::path::PathBuf>,
        /// A folder in which TUMR creates a new folder named after the project (default: the
        /// current folder).
        #[arg(long)]
        parent: Option<std::path::PathBuf>,
        /// claude-code, codex, grok-build, antigravity, copilot or none.
        #[arg(long, value_parser = agent_clients::argument)]
        agent: Option<String>,
        /// Do not trust the new folder (its build scripts then need `tumr trust` first).
        #[arg(long)]
        no_trust: bool,
        /// Install a missing creation tool without asking first (licences are still shown).
        #[arg(long)]
        install: bool,
        /// Open the agent in the project afterwards.
        #[arg(long, conflicts_with = "no_open")]
        open: bool,
        /// Do not open the agent.
        #[arg(long)]
        no_open: bool,
        /// Never ask: values with a default take it (package id, a new folder in the current
        /// folder, trust, no agent), confirmations are given. --framework and --name are needed.
        #[arg(long)]
        yes: bool,
        /// Machine-readable result; never asks.
        #[arg(long)]
        json: bool,
    },
    /// Show whether the Runtime Core is running.
    Status {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Start the Runtime Core in the background (no-op if already running).
    Start,
    /// Stop the Runtime Core.
    Stop,
    /// Check this machine (starts the Runtime Core if needed).
    Doctor {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show what a project needs and what would be installed (installs nothing, changes nothing).
    Plan {
        /// Project folder (default: current folder).
        path: Option<std::path::PathBuf>,
        /// Scan the environment again instead of using the last scan.
        #[arg(long)]
        rescan: bool,
        /// Where you run your apps: `emulator`, `phone` (USB phone only: no emulator or system
        /// image) or `both`. Default: the choice saved by setup, else `emulator`
        #[arg(long, value_parser = ["emulator", "phone", "both"])]
        target: Option<String>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Install what `tumr plan` lists into the managed folder (asks before anything is installed).
    Install {
        /// Project folder (default: current folder).
        path: Option<std::path::PathBuf>,
        /// Skip the final confirmation (licences are still shown and must be accepted).
        #[arg(long)]
        yes: bool,
        /// Where you run your apps: `emulator`, `phone` (no emulator or system image) or `both`.
        /// Saved as this PC's choice. Default: the saved choice, else `emulator`
        #[arg(long, value_parser = ["emulator", "phone", "both"])]
        target: Option<String>,
    },
    /// List installed components, check that they work, and show disk usage.
    Components {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Remove one component the product installed (id from `tumr components`).
    Remove {
        id: String,
        /// Remove even if other components need it.
        #[arg(long)]
        force: bool,
        /// Do not ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Remove broken components; with a project folder, install them again.
    Repair {
        path: Option<std::path::PathBuf>,
        /// Skip the final install confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Show what kind of project a folder is, with the evidence, and whether it is trusted.
    Project {
        path: Option<std::path::PathBuf>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Trust a project folder so its build scripts may run (or `--revoke` the trust).
    Trust {
        path: Option<std::path::PathBuf>,
        #[arg(long)]
        revoke: bool,
        /// Do not ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Devices seen by the product's adb server.
    Device {
        #[command(subcommand)]
        action: DeviceAction,
    },
    /// TUMR Mate, the app on the phone or emulator that opens projects. Exit codes: 0 done,
    /// 1 failed, 2 wrong use, 3 a choice is needed.
    #[command(hide = true)]
    Mate {
        #[command(subcommand)]
        action: MateAction,
    },
    /// Build a project without a device: the debug APK (Kotlin, Java), or with --release the APK
    /// and AAB for a store (every framework), signed as the project says. Prints the files.
    /// Nothing is installed or started. Exit codes: 0 built, 1 failed.
    Build {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        /// App module, when the project has more than one.
        #[arg(long)]
        module: Option<String>,
        /// The release APK and AAB.
        #[arg(long)]
        release: bool,
        /// Sign the release with the debug key, to try it on a device (stores refuse it).
        #[arg(long, requires = "release")]
        debug_key: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run a project's unit tests on this PC, without a device: Gradle (Kotlin, Java),
    /// `flutter test`, or the `test` script of package.json (React Native, Expo, web). Lists each
    /// failed test with file and line. Exit codes: 0 passed, 1 failed.
    Test {
        /// Project folder.
        #[arg(default_value = ".")]
        path: std::path::PathBuf,
        /// Gradle projects: only this module's tests (e.g. `core:data`).
        #[arg(long)]
        module: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The debug key that signs a project's builds: fingerprints, and the choice of another.
    Key {
        #[command(subcommand)]
        action: KeyAction,
    },
    /// Start another project's dev server (web, React Native, Expo) next to the running app and
    /// link it to the same device, without building, installing or opening anything. For
    /// developing an app that hosts other projects, such as TUMR Mate.
    Serve {
        /// Project folder (default: the current one; with --stop: all dev servers).
        path: Option<std::path::PathBuf>,
        /// Stop the folder's dev server, or all of them.
        #[arg(long)]
        stop: bool,
    },
    /// Build, install and launch a project on the session's device (Kotlin/Java via Gradle,
    /// Flutter, React Native / Expo, web apps in the device's Chrome) and open the preview. The folder must be trusted and its
    /// toolchain installed.
    Run {
        /// Project folder (default: current folder).
        path: Option<std::path::PathBuf>,
        /// Device size class (default: standard).
        #[arg(long)]
        profile: Option<String>,
        /// Run on a phone instead of an emulator: its ID from `tumr device list` (`d-…`).
        #[arg(long, conflicts_with = "profile")]
        device: Option<String>,
        /// Boot the device cold.
        #[arg(long)]
        cold: bool,
        /// Emulator GPU mode: `host` (graphics card), or `swiftshader` (software graphics)
        /// when the app shows a black screen. Kept for later runs; a running
        /// emulator in another mode restarts.
        #[arg(long)]
        gpu: Option<String>,
        /// The app module to build when the project has several (for example `wear`); kept
        /// for the folder's later runs. Default: `app`, else the first app module.
        #[arg(long)]
        module: Option<String>,
        /// Stop the running app and its tools instead.
        #[arg(long)]
        stop: bool,
        /// Do not reload on saved files.
        #[arg(long)]
        no_watch: bool,
        /// Do not open the preview window.
        #[arg(long)]
        no_preview: bool,
        /// Show how long each stage took: checks, device, build, install, start.
        #[arg(long)]
        timings: bool,
        #[arg(long)]
        json: bool,
    },
    /// The live preview window (docked beside your terminal), its status and the latency
    /// self-test.
    Preview {
        #[command(subcommand)]
        action: Option<PreviewAction>,
        /// Where the window sits: right (default), left or float.
        #[arg(long, default_value = "right")]
        dock: String,
    },
    /// Problems of the current run, classified (build, runtime, crash, environment, device,
    /// network) and deduplicated; `tumr problems show <fingerprint>` for one with its stack.
    Problems {
        #[command(subcommand)]
        action: Option<ProblemsAction>,
        /// Only this category.
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Log lines of the current run: tool output, progress and the app's device log.
    Logs {
        /// `tool`, `tumr` or `logcat`.
        #[arg(long)]
        source: Option<String>,
        /// Lowest level: V, D, I, W, E or F.
        #[arg(long)]
        level: Option<String>,
        /// Only lines containing this text (or tag).
        #[arg(long)]
        grep: Option<String>,
        /// How many recent lines.
        #[arg(short = 'n', long, default_value_t = 100)]
        lines: usize,
        /// Keep printing new lines.
        #[arg(short, long)]
        follow: bool,
        /// One JSON object per line.
        #[arg(long)]
        json: bool,
    },
    /// The VS Code extension's connection to the Runtime Core: JSON requests on stdin, answers
    /// on stdout (a fixed set of preview, run and problem methods).
    #[command(hide = true)]
    Rpc {
        /// Serve newline-delimited JSON on stdin / stdout.
        #[arg(long)]
        stdio: bool,
    },
    /// MCP server for an AI coding agent on stdin/stdout (the agent starts it; see
    /// `tumr agent setup`).
    Mcp {
        /// The agent client whose token and permissions to use.
        #[arg(long, default_value = "claude-code", value_parser = agent_clients::argument)]
        client: String,
        /// Print the tool catalogue as JSON and exit (no Core needed; used for the docs).
        #[arg(long)]
        list_tools: bool,
    },
    /// Connect AI coding agents: setup, clients, grants, audit log.
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },
    /// Requests from agents waiting for your answer (running a new project folder, switching
    /// the device).
    Approvals {
        #[command(subcommand)]
        action: Option<ApprovalAction>,
    },
    /// Apply code changes to the running app: hot (default), restart or full.
    Reload {
        kind: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Framework adapters.
    Adapter {
        #[command(subcommand)]
        action: AdapterAction,
    },
    /// The current runtime session (device and app).
    Session {
        #[command(subcommand)]
        action: Option<SessionAction>,
    },
    /// Install, launch, stop or uninstall an app on the current device.
    App {
        #[command(subcommand)]
        action: AppAction,
    },
    /// Save a screenshot of the current device (PNG).
    Screenshot {
        /// Copy the PNG here as well.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
        /// Device serial (default: the current session's device).
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        json: bool,
        /// On a phone, also when another app is in front (by default TUMR reads and touches only
        /// the app it runs, for privacy).
        #[arg(long)]
        any_app: bool,
    },
    /// Show the UI tree of the current screen (text, ids, bounds, clickable elements).
    Ui {
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        json: bool,
        /// Whole texts (by default a text longer than 40 characters ends with "…").
        #[arg(long)]
        full: bool,
        /// On a phone, also when another app is in front (by default TUMR reads and touches only
        /// the app it runs, for privacy).
        #[arg(long)]
        any_app: bool,
    },
    /// Send input to the current device.
    Input {
        #[command(subcommand)]
        action: InputCmd,
        #[arg(long, global = true)]
        target: Option<String>,
        /// On a phone, also when another app is in front (by default TUMR touches only the app
        /// it runs, for privacy).
        #[arg(long, global = true)]
        any_app: bool,
    },
    /// Check for a newer version and install it (installed copies; portable copies get a link).
    Update {
        /// Only check, do not install.
        #[arg(long)]
        check: bool,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
        /// Open the desktop app again once the new version is installed (the app's Update now
        /// button uses this).
        #[arg(long)]
        relaunch: bool,
        #[arg(long)]
        json: bool,
    },
    /// Delete the download cache, old logs and the quick-start states of emulators not started
    /// for 14 days (their apps and data stay).
    Clean {
        /// Only the states that the emulator wrote by itself and TUMR never loads.
        #[arg(long)]
        leftovers: bool,
    },
    /// The install folder on your user PATH, so `tumr` works in any new terminal (off by default):
    /// `status`, `add`, `remove`. `restore` (the installer) adds it back only if you chose it.
    Path {
        #[arg(default_value = "status")]
        action: String,
        /// With `remove`: keep the choice, so the next install adds it back (the uninstaller).
        #[arg(long)]
        keep_choice: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run one administrator action through a Windows UAC prompt:
    /// `enable-whpx`, `enable-long-paths` or `allow-phones` (Windows Firewall, for TUMR Mate
    /// without a cable).
    Admin {
        action: String,
        /// Do not ask for confirmation (Windows still shows its UAC prompt).
        #[arg(long)]
        yes: bool,
    },
}

/// DEVP-02: `tumr device size …`.
#[derive(Debug, Subcommand)]
enum SizeAction {
    /// Add (or replace) a size: `tumr device size add nba-test 1080x2340 --density 400`.
    Add {
        /// 1 to 24 characters a-z, 0-9 and -; the size's id becomes custom-<name>.
        name: String,
        /// Width x height in pixels, for example 1080x2340.
        size: String,
        /// Screen density in dpi (120 to 640), for example 420.
        #[arg(long)]
        density: u32,
        /// Screen diagonal in inches, only for the label.
        #[arg(long)]
        diagonal: Option<f64>,
        /// Exact: an emulator of its own with exactly this screen, sharp for wide sizes too. Each
        /// switch to it starts it fresh (about half a minute, the first time about 1.5 minutes); 6 GB
        /// of free disk space while it runs, about 1 GB of it stays. Without it: fast, on the
        /// standard emulator (seconds).
        #[arg(long)]
        exact: bool,
    },
    /// Delete one of your sizes.
    Remove { name: String },
}

#[derive(Debug, Subcommand)]
enum DeviceAction {
    /// List devices and emulators (starts the product's private adb server if needed).
    List {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Wait until a phone's "Allow USB debugging?" prompt is accepted, with what to do.
    Authorize {
        /// Device ID from `tumr device list` (`d-…`).
        id: String,
        /// Seconds to wait (at most 300; 0 only reports the state).
        #[arg(long, default_value_t = 60)]
        timeout: u64,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Make one device the active one (app, screenshot and input commands go to it).
    Select {
        /// Device ID from `tumr device list` (`d-…`, or an emulator name).
        id: Option<String>,
        /// Clear the selection.
        #[arg(long, conflicts_with = "id")]
        clear: bool,
    },
    /// The device log (logcat) of the session's device, sanitised; filters, follow, clear the
    /// view, sanitised export, delete retained logs (asks first).
    #[allow(clippy::struct_excessive_bools)]
    Logs {
        /// Device ID (`d-…`); default: the session's device.
        id: Option<String>,
        /// Keep printing new lines until Ctrl+C.
        #[arg(short, long)]
        follow: bool,
        /// Only lines of this app.
        #[arg(long)]
        package: Option<String>,
        #[arg(long)]
        pid: Option<u32>,
        /// Lowest level: V D I W E F.
        #[arg(long)]
        level: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        /// Text (or tag) to search for.
        #[arg(long)]
        grep: Option<String>,
        /// Only the last N minutes.
        #[arg(long)]
        minutes: Option<u64>,
        /// Empty TUMR's view of the log (the phone's log and retained files stay).
        #[arg(long, conflicts_with_all = ["export", "delete"])]
        clear: bool,
        /// Write a sanitised copy of the retained logs (current and previous run).
        #[arg(long, conflicts_with = "delete")]
        export: bool,
        /// Delete the retained logs of this device (`--all`: every device); asks first.
        #[arg(long)]
        delete: bool,
        #[arg(long, requires = "delete")]
        all: bool,
        /// Do not ask (for scripts).
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show device changes as they happen (plug, unplug, authorisation, offline) until Ctrl+C.
    Watch {
        /// Stop after this many seconds (default: run until Ctrl+C).
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Find out why a phone does not work over USB (read-only).
    Doctor {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the hardware a device reports (camera, sensors, Bluetooth, NFC…) and whether it is on.
    Capabilities {
        /// Device ID from `tumr device list` (`d-…`).
        id: String,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show details of one device (model, Android version, screen, battery, storage).
    Info {
        /// Device ID from `tumr device list` (`d-…`).
        id: String,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the device size classes (compact, standard, large, fold, flip, tablet) and your own.
    Profiles {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Your own device sizes, shown on the standard emulator (switching takes seconds).
    /// Use one with `tumr run --profile custom-<name>`.
    Size {
        #[command(subcommand)]
        action: SizeAction,
    },
    /// Create the emulator (AVD) for a size class from the product's own hardware definition.
    Create {
        profile: String,
        /// API level of the system image (default: newest installed).
        #[arg(long)]
        api: Option<String>,
    },
    /// Boot the emulator for a size class headless (creates it if needed). Warm boots from the
    /// product's snapshot when the GPU mode still matches; checks that the screen renders.
    Boot {
        profile: String,
        #[arg(long)]
        api: Option<String>,
        /// Ignore the warm snapshot and boot cold.
        #[arg(long)]
        cold: bool,
        /// Show the emulator's own window (debugging).
        #[arg(long)]
        window: bool,
        /// GPU mode: `host` (default), or `swiftshader` (software graphics).
        #[arg(long)]
        gpu: Option<String>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Stop an emulator the product started. It sleeps for some minutes first, so that it is back
    /// within seconds when you start it again.
    Stop {
        profile: String,
        #[arg(long)]
        api: Option<String>,
        /// End it at once: frees its memory (about 5 GB).
        #[arg(long)]
        now: bool,
    },
    /// Start a session on a size class: boot it (switching from another device), optionally
    /// install and launch an app. A phone's ID (`d-…` from `tumr device list`) starts the
    /// session on that phone instead.
    Use {
        /// Size class, or a phone's ID (`d-…`).
        profile: String,
        #[arg(long)]
        api: Option<String>,
        #[arg(long)]
        cold: bool,
        /// APK to install and launch after boot.
        #[arg(long)]
        apk: Option<std::path::PathBuf>,
        /// Package to launch (already installed, or the APK's package).
        #[arg(long)]
        package: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Rotate the emulator 90° (left or right).
    Rotate {
        #[arg(default_value = "left")]
        direction: String,
    },
    /// Fold or unfold a foldable emulator while it runs: a posture (closed, half-opened, opened)
    /// or `--angle` in degrees (0 closed, 90 half open, 180 open flat). Closed, the app moves to
    /// the cover screen. Without either it shows the hinge as it is.
    Posture {
        posture: Option<String>,
        /// Hinge angle in degrees, 0–180.
        #[arg(long)]
        angle: Option<f32>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Touch the emulator's fingerprint sensor: unlocks the lock screen and answers an app's
    /// biometric prompt once a finger is enrolled (Settings, with a screen lock set). `down` /
    /// `up` hold the finger, e.g. while Settings enrols it.
    Fingerprint {
        /// tap (default), down or up.
        #[arg(default_value = "tap")]
        touch: String,
        /// Enrolled finger, 1-10.
        #[arg(long, default_value_t = 1)]
        finger: i32,
        #[arg(long)]
        target: Option<String>,
    },
    /// Lock screen and fingerprint state: locked, sensor waiting for a finger, fingers enrolled.
    Auth {
        #[arg(long)]
        target: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum PreviewAction {
    /// Frames, windows and the time the runtime adds.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Touch-to-screen latency and frame rate on the device; taps the home screen.
    Selftest {
        #[arg(long, default_value_t = 20)]
        taps: u32,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AgentAction {
    /// Connect a coding agent (claude-code, codex, cursor, claude-desktop, vscode, antigravity): creates its
    /// client, writes its MCP server entry and agent instructions (shows the changes and asks
    /// first). `--remove` disconnects it again.
    Setup {
        /// claude-code, codex, grok-build, claude-desktop, vscode or antigravity.
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        /// Project folder (project-scope config and instruction files); default: current folder.
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// `local` (this project, private to you; Claude Code), `project` (a file in this folder)
        /// or `user` (all projects). Default for Claude Code: the scope this project is connected
        /// in already, else local. Project for Grok Build and VS Code, user for the others.
        #[arg(long)]
        scope: Option<String>,
        /// Take the runtime out of the agent's files and revoke its token.
        #[arg(long)]
        remove: bool,
        /// Only print the server entry to add by hand; write nothing.
        #[arg(long)]
        print: bool,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
        /// Only show what would change.
        #[arg(long)]
        dry_run: bool,
        /// Only the stop hook (Codex with the TUMR plugin: the plugin provides the MCP server,
        /// and a setup entry of the same name would hide it)
        #[arg(long)]
        hook_only: bool,
        /// Antigravity: install the TUMR plugin into %USERPROFILE%\.gemini\config\plugins\tumr
        /// (with --remove: delete it again). Works without the plugin repository
        #[arg(long)]
        plugin: bool,
        /// Machine-readable plan / result; never asks (applies only with --yes).
        #[arg(long)]
        json: bool,
    },
    /// The agent's stop hook (written by `setup` for claude-code, codex, cursor and antigravity): reads the
    /// hook input on stdin, waits for the rebuild the agent's saves started, and keeps the agent
    /// working while the app has a build error, a new runtime error or a crash. Never blocks
    /// when nothing of this folder runs.
    Hook {
        /// claude-code, codex, grok-build or antigravity.
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        /// AUD-P1-32: run after a file edit inside the agent's turn (Claude Code `PostToolUse`):
        /// report problems the app already shows, without waiting for a build.
        #[arg(long)]
        after_edit: bool,
    },
    /// One-click install link for Grok Build or VS Code, made for this PC's tumr.exe (creates the
    /// agent client if needed).
    Link {
        /// grok-build or vscode.
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        #[arg(long)]
        json: bool,
    },
    /// Point every all-projects agent entry that runs another tumr.exe at this one, and Claude
    /// Code's entries for single projects whose tumr.exe is gone (the installer runs it after an
    /// install). Changes nothing else and starts nothing.
    Repoint,
    /// Connect an agent to a new project: the `tumr` server in the agent's own settings once (if
    /// missing), plus this project's instructions. Without --yes only lists the changes (JSON).
    Connect {
        /// claude-code, codex, grok-build, claude-desktop, vscode or antigravity.
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        /// Project folder; default: current folder.
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Make the changes (backed up first).
        #[arg(long)]
        yes: bool,
        /// Machine-readable output (always JSON today).
        #[arg(long)]
        json: bool,
    },
    /// Start a coding agent in a project folder and report what TUMR could see: app launched,
    /// workspace opened, MCP config written, MCP connected, session ready.
    Open {
        /// claude-code, codex, grok-build, antigravity or copilot.
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        /// Project folder; default: current folder.
        folder: Option<std::path::PathBuf>,
        /// Seconds to watch for the agent's MCP connection.
        #[arg(long, default_value_t = 20)]
        wait: u64,
        /// Machine-readable result.
        #[arg(long)]
        json: bool,
    },
    /// Check each connected agent end to end: config entry, program path, token, a real MCP
    /// handshake and its last call. `--fix` repoints entries at this tumr.exe.
    Doctor {
        /// Only this agent.
        #[arg(value_parser = agent_clients::argument)]
        agent: Option<String>,
        /// Project folder whose project-scope configs are checked; default: current folder.
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Rewrite entries whose program path is missing or points at another tumr.exe.
        #[arg(long)]
        fix: bool,
        #[arg(long)]
        json: bool,
    },
    /// Create an agent client with its own token (default scopes: observe, interact, control).
    Add {
        name: String,
        /// Comma-separated: observe, interact, control.
        #[arg(long)]
        scopes: Option<String>,
    },
    /// Coding agents on this PC (Claude Code, Codex, Grok Build, Claude Desktop, VS Code, Antigravity): installed,
    /// connected, and how to connect each one. Does not need the Core.
    Clients {
        /// Project folder whose config files are checked; default: current folder.
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Agent clients, their scopes and grants.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Remove an agent client (its token stops working).
    Remove { name: String },
    /// Let an agent run a project folder (or `device:switch`) without asking each time.
    Grant { name: String, what: String },
    /// Take a grant back.
    Ungrant { name: String, what: String },
    /// How the stop hook may send an agent back to fix the app. Without options it shows
    /// the settings. `--mode auto` sends it back by itself until the app is clean
    /// (at most `--cap` times per prompt), `ask` asks you in the TUMR window first, `off` never
    /// sends it back.
    Loop {
        /// claude-code, codex, grok-build, antigravity or vscode
        #[arg(value_parser = agent_clients::argument)]
        agent: String,
        #[arg(long, value_parser = ["auto", "ask", "off"])]
        mode: Option<String>,
        /// At most this many send-backs per prompt (1 to 100)
        #[arg(long)]
        cap: Option<u32>,
        #[arg(long)]
        json: bool,
    },
    /// What agents called (newest last).
    Audit {
        /// Only this agent.
        #[arg(long)]
        client: Option<String>,
        #[arg(short = 'n', long, default_value_t = 30)]
        lines: usize,
        #[arg(long)]
        json: bool,
    },
    /// Print the agent instructions (`skill` = Claude Code SKILL.md, `agents` = AGENTS.md
    /// section, `short` = MCP instructions).
    Instructions {
        #[arg(long, default_value = "skill")]
        format: String,
    },
}

#[derive(Debug, Subcommand)]
enum ApprovalAction {
    /// Allow a request.
    Allow {
        id: String,
        /// Remember it for this agent (records a grant).
        #[arg(long)]
        always: bool,
    },
    /// Deny a request.
    Deny { id: String },
}

#[derive(Debug, Subcommand)]
enum ProblemsAction {
    /// One problem with its stack.
    Show {
        fingerprint: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AdapterAction {
    /// Run the adapter contract test kit live: start, every reload kind, stop.
    Check {
        path: Option<std::path::PathBuf>,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum SessionAction {
    /// State, recent events, supervised processes and ports (default).
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Stop the session and its emulator.
    Stop,
    /// Print each session change as it happens (state, device, app) until Ctrl+C. Uses
    /// `session.wait`, so nothing polls.
    Follow {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AppAction {
    Install {
        apk: std::path::PathBuf,
        #[arg(long)]
        target: Option<String>,
    },
    Launch {
        package: String,
        /// Activity (`.Main` or `pkg/.Main`); default: the launcher activity.
        #[arg(long)]
        activity: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Stop the app gently (Android 14+: its alarms and jobs stay); `--force` force-stops.
    Stop {
        package: String,
        /// Force-stop (also cancels the app's alarms and jobs).
        #[arg(long)]
        force: bool,
        #[arg(long)]
        target: Option<String>,
    },
    /// Force-stop and start the app again.
    Restart {
        package: String,
        #[arg(long)]
        target: Option<String>,
    },
    /// A basic performance snapshot: memory, CPU, last start-up time (not a profiler). Without a
    /// package: the running project's app.
    Perf {
        package: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Diagnose the app's permissions (denied, permanently denied, not declared, restricted,
    /// hardware missing, granted but failing) and show which hardware it really used. Read only:
    /// never grants or revokes. Without a package: the running project's app.
    Permissions {
        package: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Show the app's version, Android levels, whether it is debuggable and who installed it.
    Info {
        package: String,
        #[arg(long)]
        target: Option<String>,
    },
    /// Delete the app's data and cache on the device (asks first; cannot be undone).
    Clear {
        package: String,
        /// Do not ask (for scripts).
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        target: Option<String>,
    },
    /// Remove the app and its data from the device (asks first; cannot be undone).
    Uninstall {
        package: String,
        /// Do not ask (for scripts).
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        target: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum InputCmd {
    /// Tap at device pixels.
    Tap { x: i32, y: i32 },
    /// Swipe from (x1, y1) to (x2, y2).
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        #[arg(long, default_value_t = 300)]
        ms: u64,
    },
    /// Type text into the focused field.
    Text { text: String },
    /// Press a key: home, back, recents, enter, delete, tab, escape, menu, power, `volume_up`, `volume_down`, up, down, left, right.
    Key { name: String },
}

/// The command line parser and the dispatch below need more stack than the main thread's 1 MB in
/// debug builds (clap's derive code for this many commands); run them on a thread with 8 MB.
fn main() -> ExitCode {
    std::thread::Builder::new()
        .name("tumr".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(run)
        .map_or_else(
            |e| fail(&format!("cannot start: {e}")),
            |t| t.join().unwrap_or(ExitCode::FAILURE),
        )
}

#[allow(clippy::too_many_lines)] // one flat dispatch over all commands
fn run() -> ExitCode {
    let cli = Cli::parse();
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return fail(&format!("cannot start async runtime: {e}")),
    };
    rt.block_on(async {
        let target = match CoreTarget::resolve() {
            Ok(t) => t,
            Err(e) => return fail(&e),
        };
        // UPD-004: the daily "update available" line, only for a person at a terminal
        let hint = update_hint::allowed(
            matches!(cli.command, Command::Update { .. }),
            matches!(cli.command, Command::Mcp { .. } | Command::Rpc { .. } | Command::Agent { .. }),
        );
        // USB-702: actions that delete, trust code, answer approvals or hand out access need a
        // person at a terminal (`--yes` only skips the question)
        let sensitive = match &cli.command {
            Command::Trust { revoke: false, .. } => Some("Trusting a folder (TUMR then runs its build scripts)"),
            Command::Approvals { action: Some(_) } => Some("Answering an approval"),
            Command::Agent {
                action: AgentAction::Add { .. } | AgentAction::Remove { .. } | AgentAction::Grant { .. },
            } => Some("Creating, removing or granting an agent client"),
            Command::App {
                action: AppAction::Clear { .. } | AppAction::Uninstall { .. },
            } => Some("Clearing or uninstalling an app"),
            Command::Device {
                action: DeviceAction::Logs { delete: true, .. },
            } => Some("Deleting kept device logs"),
            Command::Remove { .. } | Command::Clean { .. } => Some("Removing installed components"),
            Command::Admin { .. } => Some("An administrator action"),
            _ => None,
        };
        if let Some(what) = sensitive {
            if let Err(e) = person::require(what) {
                return fail(&e);
            }
        }
        let code = match cli.command {
            Command::Create { framework, name, package_id, path, parent, agent, no_trust, install, open, no_open, yes, json } => {
                let open = if open { Some(true) } else if no_open { Some(false) } else { None };
                let a = create_cmd::CreateArgs { framework, name, package_id, path, parent, agent, no_trust, install, open, yes, json };
                Box::pin(create_cmd::create(&target, a)).await
            }
            Command::Status { json } => status(&target, json).await,
            Command::Start => start(&target).await,
            Command::Stop => stop(&target).await,
            Command::Doctor { json } => doctor(&target, json).await,
            Command::Plan {
                path,
                rescan,
                target: run_on,
                json,
            } => plan(&target, path, rescan, run_on, json).await,
            Command::Install {
                path,
                yes,
                target: run_on,
            } => match project_dir(path) {
                Ok(dir) => install_cmd::install(&target, dir, yes, run_on).await,
                Err(e) => fail(&e),
            },
            Command::Components { json } => manage_cmd::components(&target, json).await,
            Command::Remove { id, force, yes } => manage_cmd::remove(&target, id, force, yes).await,
            Command::Repair { path, yes } => {
                let dir = match path.map(|p| project_dir(Some(p))).transpose() {
                    Ok(d) => d,
                    Err(e) => return fail(&e),
                };
                manage_cmd::repair(&target, dir, yes).await
            }
            Command::Clean { leftovers } => manage_cmd::clean(&target, leftovers).await,
            Command::Path {
                action,
                keep_choice,
                json,
            } => path_cmd::run(&target, &action, keep_choice, json),
            Command::Device { action } => match action {
                DeviceAction::List { json } => device_cmd::list(&target, json).await,
                DeviceAction::Info { id, json } => device_cmd::info(&target, &id, json).await,
                DeviceAction::Capabilities { id, json } => {
                    device_cmd::capabilities(&target, &id, json).await
                }
                DeviceAction::Doctor { json } => device_cmd::doctor(&target, json).await,
                DeviceAction::Watch { seconds } => device_cmd::watch(&target, seconds).await,
                DeviceAction::Logs { id, follow, package, pid, level, tag, grep, minutes, clear, export, delete, all, yes, json } => {
                    device_cmd::logs(
                        &target,
                        device_cmd::LogsArgs { id, follow, package, pid, level, tag, grep, minutes, clear, export, delete, all, yes, json },
                    )
                    .await
                }
                DeviceAction::Select { id, clear } => {
                    device_cmd::select(&target, if clear { None } else { id }).await
                }
                DeviceAction::Authorize { id, timeout, json } => {
                    device_cmd::authorize(&target, &id, timeout, json).await
                }
                DeviceAction::Profiles { json } => device_cmd::profiles(&target, json).await,
                DeviceAction::Size { action } => {
                    let (method, params) = match action {
                        SizeAction::Add { name, size, density, diagonal, exact } => {
                            let Some((w, h)) = size
                                .split_once(['x', 'X', '×'])
                                .and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?)))
                            else {
                                return fail(&format!("size '{size}': write width x height in pixels, for example 1080x2340"));
                            };
                            (
                                methods::DEVICE_SIZE_ADD,
                                serde_json::json!({ "name": name, "width": w, "height": h, "density": density, "diagonal_in": diagonal, "exact": exact }),
                            )
                        }
                        SizeAction::Remove { name } => {
                            (methods::DEVICE_SIZE_REMOVE, serde_json::json!({ "name": name }))
                        }
                    };
                    session_cmd::call_print(&target, method, params).await
                }
                DeviceAction::Create { profile, api } => {
                    device_cmd::create(&target, &profile, api).await
                }
                DeviceAction::Boot {
                    profile,
                    api,
                    cold,
                    window,
                    gpu,
                    json,
                } => device_cmd::boot(&target, &profile, api, cold, window, gpu, json).await,
                DeviceAction::Stop { profile, api, now } => {
                    device_cmd::stop(&target, &profile, api, now).await
                }
                DeviceAction::Use {
                    profile,
                    api,
                    cold,
                    apk,
                    package,
                    json,
                } => session_cmd::use_profile(&target, &profile, api, cold, apk, package, json).await,
                DeviceAction::Rotate { direction } => preview_cmd::rotate(&target, &direction).await,
                DeviceAction::Fingerprint { touch, finger, target: t } => {
                    session_cmd::call_print(
                        &target,
                        methods::DEVICE_FINGERPRINT,
                        serde_json::json!({ "touch": touch, "id": finger, "target": t }),
                    )
                    .await
                }
                DeviceAction::Auth { target: t } => {
                    session_cmd::call_print(
                        &target,
                        methods::DEVICE_AUTH_STATE,
                        serde_json::json!({ "target": t }),
                    )
                    .await
                }
                DeviceAction::Posture {
                    posture,
                    angle,
                    target: t,
                } => {
                    session_cmd::call_print(
                        &target,
                        methods::DEVICE_POSTURE,
                        serde_json::json!({ "posture": posture, "angle": angle, "target": t }),
                    )
                    .await
                }
            },
            Command::Mate { action } => match action {
                MateAction::Status { device, json } => mate_cmd::status(&target, device, json).await,
                MateAction::Check { path, device, mate, json } => {
                    mate_cmd::check(&target, &path, device, mate, json).await
                }
                MateAction::Install { apk, device, yes } => mate_cmd::install(&target, apk.as_deref(), device, yes).await,
                MateAction::Build { paths, only, source, device, yes, json } => {
                    mate_cmd::build(&target, mate_cmd::Build { paths, only, source, device, yes, json }).await
                }
                MateAction::Qr => mate_cmd::qr(&target).await,
                MateAction::Pair { list, forget, first, together, off, on } => {
                    let on = (off || on).then_some(on);
                    mate_cmd::pair(&target, mate_cmd::Pair { list, forget, first, together: together.map(|t| t == "on"), on }).await
                }
                MateAction::Demo { path, device } => mate_cmd::demo(&target, &path, device).await,
                MateAction::Start { path, device, profile, preview, full, show_icon, yes, json } => {
                    let route = if full { "full" } else if preview { "preview" } else { "auto" };
                    let a = mate_cmd::Start { path, device, profile, route, show_icon, yes, json };
                    mate_cmd::start(&target, a).await
                }
                MateAction::List { device, json } => mate_cmd::list(&target, device, json).await,
                MateAction::Clean { projects, device, yes } => mate_cmd::clean(&target, projects, device, yes).await,
                MateAction::Stop => mate_cmd::stop(&target).await,
                MateAction::Send { path, engine, file, url, component, mate, device } => {
                    let path = std::path::PathBuf::from(session_cmd::absolute(&path));
                    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let params = serde_json::json!({
                        "target": device, "package": mate, "path": path, "file": file.map(|f| session_cmd::absolute(&f)),
                        "project": {
                            "id": tumr_mate::link::project_id(&path), "name": name, "engine": engine,
                            "url": url, "component": component,
                        },
                    });
                    match run_cmd::with_progress(&target, methods::MATE_SEND, params, false).await {
                        Ok(v) => {
                            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(&e),
                    }
                }
            },
            Command::Build { path, module, release, debug_key, json } => {
                let params = serde_json::json!({
                    "path": session_cmd::absolute(&path), "module": module,
                    "release": release, "debug_key": debug_key,
                });
                run_cmd::build(&target, params, json).await
            }
            Command::Test { path, module, json } => {
                let params = serde_json::json!({
                    "path": session_cmd::absolute(&path), "module": module,
                });
                run_cmd::test(&target, params, json).await
            }
            Command::Key { action } => match action {
                KeyAction::Show { path, json } => run_cmd::key(&target, &path, None, json).await,
                KeyAction::Use { key, path } => {
                    let key = match key.as_str() {
                        "tumr" | "studio" => key,
                        file => session_cmd::absolute(std::path::Path::new(file)),
                    };
                    run_cmd::key(&target, &path, Some(key), false).await
                }
            },
            Command::Serve { path, stop } => {
                let path = path.map(|p| session_cmd::absolute(&p));
                let (method, params) = if stop {
                    (methods::PROJECT_SERVE_STOP, serde_json::json!({ "path": path }))
                } else {
                    let path = path.unwrap_or_else(|| session_cmd::absolute(std::path::Path::new(".")));
                    (methods::PROJECT_SERVE, serde_json::json!({ "path": path }))
                };
                session_cmd::call_print(&target, method, params).await
            }
            Command::Run {
                stop: true,
                ..
            } => run_cmd::stop(&target).await,
            Command::Run {
                path,
                profile,
                cold,
                gpu,
                json,
                no_watch,
                no_preview,
                device,
                module,
                timings,
                ..
            } => {
                // AC-CLI-01: the app appears in the docked window (phones: USB-301, later)
                if !no_preview && !json && device.is_none() {
                    if let Err(e) = preview_cmd::open_window(&target, "right").await {
                        eprintln!("tumr: preview window: {e}");
                    }
                }
                run_cmd::run(&target, path, profile, device, cold, gpu, module, !no_watch, timings, json).await
            }
            Command::Preview { action, dock } => match action {
                None => preview_cmd::open(&target, &dock).await,
                Some(PreviewAction::Status { json }) => preview_cmd::status(&target, json).await,
                Some(PreviewAction::Selftest { taps, json }) => preview_cmd::selftest(&target, taps, json).await,
            },
            Command::Problems { action: Some(ProblemsAction::Show { fingerprint, json }), .. } => {
                diag_cmd::show(&target, &fingerprint, json).await
            }
            Command::Problems { action: None, category, json } => {
                diag_cmd::problems(&target, category, json).await
            }
            Command::Logs { source, level, grep, lines, follow, json } => {
                diag_cmd::logs(&target, source, level, grep, lines, follow, json).await
            }
            Command::Update { check, yes, relaunch, json } => update_cmd::run(&target, check, yes, relaunch, json).await,
            Command::Mcp { list_tools: true, .. } => {
                println!("{}", serde_json::to_string_pretty(&tumr_mcp::tools::catalogue(false)).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Command::Mcp { client, .. } => mcp_cmd::run(&target, &client).await,
            Command::Rpc { .. } => rpc_cmd::stdio(&target).await,
            Command::Agent { action } => match action {
                AgentAction::Setup { agent, project, scope, remove, print, yes, dry_run, hook_only, plugin, json } => {
                    let o = agent_setup::SetupOptions { project, scope, yes, dry_run, remove, print, json, hook_only, plugin };
                    agent_setup::setup(&target, &agent, o).await
                }
                AgentAction::Link { agent, json } => agent_setup::link(&target, &agent, json).await,
                AgentAction::Hook { agent, after_edit } => {
                    if after_edit {
                        agent_hook::run_after_edit(&target, &agent).await
                    } else {
                        agent_hook::run(&target, &agent).await
                    }
                }
                AgentAction::Doctor { agent, project, fix, json } => {
                    agent_setup::doctor(&target, agent, project, fix, json).await
                }
                AgentAction::Repoint => agent_setup::repoint(),
                AgentAction::Connect { agent, project, yes, json: _ } => Box::pin(agent_setup::connect(&target, &agent, project, yes)).await,
                AgentAction::Open { agent, folder, wait, json } => {
                    Box::pin(agent_open::open(&target, &agent, folder, agent_open::OpenOptions { wait, json })).await
                }
                AgentAction::Add { name, scopes } => agent_cmd::add(&target, &name, scopes).await,
                AgentAction::List { json } => agent_cmd::list(&target, json).await,
                AgentAction::Clients { project, json } => {
                    let project = std::path::PathBuf::from(session_cmd::absolute(&project.unwrap_or_else(|| ".".into())));
                    agent_clients::list(&project, json)
                }
                AgentAction::Remove { name } => agent_cmd::remove(&target, &name).await,
                AgentAction::Grant { name, what } => agent_cmd::grant(&target, &name, &what, true).await,
                AgentAction::Ungrant { name, what } => agent_cmd::grant(&target, &name, &what, false).await,
                AgentAction::Audit { client, lines, json } => agent_cmd::audit(&target, client, lines, json).await,
                AgentAction::Loop { agent, mode, cap, json } => {
                    agent_cmd::loop_settings(&target, &agent, mode, cap, json).await
                }
                AgentAction::Instructions { format } => {
                    match format.as_str() {
                        "skill" => print!("{}", tumr_mcp::instructions::skill_markdown(true)),
                        "agents" => print!("{}", tumr_mcp::instructions::skill_markdown(false)),
                        "short" => println!("{}", tumr_mcp::instructions::INSTRUCTIONS),
                        _ => return fail("--format is skill, agents or short"),
                    }
                    ExitCode::SUCCESS
                }
            },
            Command::Approvals { action } => match action {
                None => agent_cmd::approvals(&target, None).await,
                Some(ApprovalAction::Allow { id, always }) => agent_cmd::approvals(&target, Some((id, true, always))).await,
                Some(ApprovalAction::Deny { id }) => agent_cmd::approvals(&target, Some((id, false, false))).await,
            },
            Command::Reload { kind, json } => run_cmd::reload(&target, kind, json).await,
            Command::Adapter {
                action: AdapterAction::Check { path, profile, json },
            } => run_cmd::check(&target, path, profile, json).await,
            Command::Session { action } => match action.unwrap_or(SessionAction::Status { json: false }) {
                SessionAction::Status { json } => session_cmd::status(&target, json).await,
                SessionAction::Stop => session_cmd::stop(&target).await,
                SessionAction::Follow { json } => session_cmd::follow(&target, json).await,
            },
            Command::App { action } => {
                let (method, params) = match action {
                    AppAction::Install { apk, target: t } => (
                        methods::APP_INSTALL,
                        serde_json::json!({ "apk": session_cmd::absolute(&apk), "target": t }),
                    ),
                    AppAction::Launch { package, activity, target: t } => (
                        methods::APP_LAUNCH,
                        serde_json::json!({ "package": package, "activity": activity, "target": t }),
                    ),
                    AppAction::Stop { package, force, target: t } => (
                        if force { methods::APP_FORCE_STOP } else { methods::APP_STOP },
                        serde_json::json!({ "package": package, "target": t }),
                    ),
                    AppAction::Restart { package, target: t } => (
                        methods::APP_RESTART,
                        serde_json::json!({ "package": package, "target": t }),
                    ),
                    AppAction::Perf { package, target: t } => (
                        methods::APP_PERF,
                        serde_json::json!({ "package": package.unwrap_or_default(), "target": t }),
                    ),
                    AppAction::Permissions { package, target: t } => (
                        methods::APP_PERMISSIONS,
                        serde_json::json!({ "package": package.unwrap_or_default(), "target": t }),
                    ),
                    AppAction::Info { package, target: t } => (
                        methods::APP_INFO,
                        serde_json::json!({ "package": package, "target": t }),
                    ),
                    AppAction::Clear { package, yes, target: t } => {
                        if !yes && !session_cmd::confirm_package("delete all data of", &package) {
                            return ExitCode::from(3);
                        }
                        (
                            methods::APP_CLEAR_DATA,
                            serde_json::json!({ "package": package, "target": t, "confirm": true }),
                        )
                    }
                    AppAction::Uninstall { package, yes, target: t } => {
                        if !yes && !session_cmd::confirm_package("uninstall (and delete the data of)", &package) {
                            return ExitCode::from(3);
                        }
                        (
                            methods::APP_UNINSTALL,
                            serde_json::json!({ "package": package, "target": t, "confirm": true }),
                        )
                    }
                };
                session_cmd::call_print(&target, method, params).await
            }
            Command::Screenshot { out, target: t, json, any_app } => {
                session_cmd::screenshot(&target, out, t, json, any_app).await
            }
            Command::Ui { target: t, json, any_app, full } => session_cmd::ui(&target, t, json, any_app, full).await,
            Command::Input { action, target: t, any_app } => {
                let params = match action {
                    InputCmd::Tap { x, y } => serde_json::json!({ "action": "tap", "x": x, "y": y }),
                    InputCmd::Swipe { x1, y1, x2, y2, ms } => serde_json::json!({
                        "action": "swipe", "x": x1, "y": y1, "x2": x2, "y2": y2, "ms": ms
                    }),
                    InputCmd::Text { text } => serde_json::json!({ "action": "text", "text": text }),
                    InputCmd::Key { name } => serde_json::json!({ "action": "key", "key": name }),
                };
                let mut params = params;
                params["target"] = serde_json::json!(t);
                params["any_app"] = serde_json::json!(any_app);
                session_cmd::call_print(&target, methods::DEVICE_INPUT, params).await
            }
            Command::Project { path, json } => match project_dir(path) {
                Ok(dir) => project_cmd::show(&target, dir, json).await,
                Err(e) => fail(&e),
            },
            Command::Trust { path, revoke, yes } => match project_dir(path) {
                Ok(dir) => project_cmd::trust(&target, dir, revoke, yes).await,
                Err(e) => fail(&e),
            },
            Command::Admin { action, yes } => manage_cmd::admin(&target, &action, yes).await,
        };
        if hint {
            update_hint::maybe(&target).await;
        }
        code
    })
}

/// Absolute project folder without the `\\?\` prefix `canonicalize` adds on Windows.
fn project_dir(path: Option<std::path::PathBuf>) -> Result<String, String> {
    let dir = path
        .map_or_else(std::env::current_dir, Ok)
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("project folder: {e}"))?;
    let dir = dir.display().to_string();
    Ok(dir
        .strip_prefix(r"\\?\")
        .map_or_else(|| dir.clone(), str::to_string))
}

pub(crate) fn fail(msg: &str) -> ExitCode {
    eprintln!("tumr: {}", path_cmd::runnable_hints(msg));
    ExitCode::FAILURE
}

async fn status(target: &CoreTarget, json: bool) -> ExitCode {
    let client = match target.connect().await {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let Some(mut client) = client else {
        if json {
            println!("{}", serde_json::json!({ "running": false }));
        } else {
            println!("Runtime Core: not running");
            println!("Start it with: tumr start");
        }
        return ExitCode::FAILURE;
    };
    match client.call::<CoreInfo>(methods::INFO, Value::Null).await {
        Ok(info) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "running": true, "version": info.version, "api_version": info.api_version,
                        "pid": info.pid, "uptime_s": info.uptime_s, "data_root": info.data_root, "toolchains_root": info.toolchains_root, "pipe": target.pipe,
                        "load": info.load
                    })
                );
            } else {
                println!("Runtime Core: running");
                println!("  version    {} (API {})", info.version, info.api_version);
                println!("  pid        {}", info.pid);
                println!("  uptime     {}", format_uptime(info.uptime_s));
                println!("  data       {}", info.data_root);
                if !info.toolchains_root.is_empty() && info.toolchains_root != info.data_root {
                    println!("  toolchains {}", info.toolchains_root);
                }
                print_load(&info.load);
                // OPT-144
                if info.on_battery {
                    println!(
                        "\n{}",
                        if info.battery_mode == "off" {
                            "On battery; battery mode is off (Settings in the TUMR window)."
                        } else {
                            "On battery: nothing starts that you did not ask for."
                        }
                    );
                }
                // TB-98
                let session: Result<Value, _> =
                    client.call(methods::SESSION_STATUS, Value::Null).await;
                if let Some(note) = session
                    .ok()
                    .as_ref()
                    .and_then(|s| s["device_note"].as_str().or(s["restart_note"].as_str()))
                {
                    println!("\n{note}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

/// OPT-139: Windows' Task Manager adds all of them up under TUMR's name.
fn print_load(parts: &[tumr_api::methods::LoadPart]) {
    if parts.is_empty() {
        return;
    }
    println!("\nTaken of this PC now      memory  processor");
    for p in parts {
        println!(
            "  {:<24} {:>5} MB {:>8} %",
            p.title, p.memory_mb, p.cpu_percent
        );
    }
    if parts.iter().any(|p| p.id == "java") {
        println!("  Gradle and Kotlin end by themselves ten minutes after the last build.");
    }
}

async fn start(target: &CoreTarget) -> ExitCode {
    match target.connect_or_start().await {
        Ok((mut client, started)) => {
            let pid = client
                .call::<CoreInfo>(methods::INFO, Value::Null)
                .await
                .map(|i| i.pid)
                .ok();
            let pid = pid.map_or_else(String::new, |p| format!(" (pid {p})"));
            if started {
                println!("Runtime Core started{pid}");
            } else {
                println!("Runtime Core is already running{pid}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// TB-28: a running emulator saves its state first (3 to 6 s measured, more on a slow disk).
const STOP_WAIT: Duration = Duration::from_secs(120);

async fn stop(target: &CoreTarget) -> ExitCode {
    let client = match target.connect().await {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let Some(mut client) = client else {
        println!("Runtime Core is not running");
        return ExitCode::SUCCESS;
    };
    if let Err(e) = client
        .call::<ShutdownAccepted>(methods::SHUTDOWN, Value::Null)
        .await
    {
        return fail(&format!("stop request failed: {e}"));
    }
    drop(client);
    if target.wait_until_stopped(STOP_WAIT).await {
        println!("Runtime Core stopped");
        ExitCode::SUCCESS
    } else {
        fail(&format!(
            "the Runtime Core did not stop within {} s",
            STOP_WAIT.as_secs()
        ))
    }
}

/// Stops the Core if it runs; errors are ignored (used before an update replaces its files).
pub(crate) async fn stop_quiet(target: &CoreTarget) {
    if let Ok(Some(mut client)) = target.connect().await {
        let _ = client
            .call::<ShutdownAccepted>(methods::SHUTDOWN, Value::Null)
            .await;
        drop(client);
        let _ = target.wait_until_stopped(STOP_WAIT).await;
    }
}

/// UX-AUDIT-01 C-01: the phones TUMR's adb server sees, so a phone user knows the phone was found.
/// Read-only; a failure here is shown, not fatal.
async fn print_phones(client: &mut tumr_api::client::Client) {
    let v: Value = match client.call(methods::DEVICE_LIST, Value::Null).await {
        Ok(v) => v,
        Err(e) => {
            println!(
                "
Phones
  could not list them: {e}"
            );
            return;
        }
    };
    let phones: Vec<&Value> = v["registry"]
        .as_array()
        .map(|r| r.iter().filter(|d| d["kind"] != "emulator").collect())
        .unwrap_or_default();
    println!(
        "
Phones"
    );
    if phones.is_empty() {
        println!("  none on USB. Plug one in with USB debugging on; `tumr device doctor` finds out why one does not show.");
    }
    for d in phones {
        println!(
            "  {:<16} {:<9} {:<14} {}",
            d["id"].as_str().unwrap_or("?"),
            d["kind"].as_str().unwrap_or("?"),
            d["status"].as_str().unwrap_or("?"),
            d["model"].as_str().unwrap_or("")
        );
    }
}

async fn doctor(target: &CoreTarget, json: bool) -> ExitCode {
    let (mut client, started) = match target.connect_or_start().await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let report = match client
        .call::<DoctorReport>(methods::DOCTOR, Value::Null)
        .await
    {
        Ok(r) => r,
        Err(e) => return fail(&e.to_string()),
    };
    if !json {
        if started {
            println!("(started the Runtime Core)\n");
        }
        for c in &report.checks {
            let mark = match c.status {
                CheckStatus::Ok => "[ ok ]",
                CheckStatus::Warn => "[warn]",
                CheckStatus::Fail => "[FAIL]",
            };
            println!("{mark} {:<22} {}", c.title, c.detail);
        }
        println!("\nScanning the development environment…");
    }
    // OPT-106: the phone list needs TUMR's adb, which takes seconds to start: begun meanwhile
    let arm = std::env::var("PROCESSOR_IDENTIFIER").is_ok_and(|p| p.starts_with("ARM"));
    let adb = (!json && !arm).then(|| {
        let target = target.clone();
        tokio::spawn(async move {
            if let Ok((mut c, _)) = target.connect_or_start().await {
                let _ = c.call::<Value>(methods::DEVICE_LIST, Value::Null).await;
            }
        })
    });
    let env: tumr_env::EnvReport = match client.call(methods::ENV_SCAN, Value::Null).await {
        Ok(r) => r,
        Err(e) => return fail(&format!("environment scan failed: {e}")),
    };
    if let Some(adb) = adb {
        let _ = adb.await;
    }
    if json {
        let out = serde_json::json!({ "checks": report.checks, "environment": env });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        env_print::print(&env);
        // not on Arm PCs, where phones are not supported yet (the capability says so)
        if env.capabilities.status("physical_device") == tumr_env::capabilities::Status::Supported {
            print_phones(&mut client).await;
        }
        println!();
        println!(
            "{}",
            match report.overall() {
                CheckStatus::Ok => "Core checks passed.",
                CheckStatus::Warn => "Core checks passed with warnings.",
                CheckStatus::Fail => "Some core checks failed.",
            }
        );
    }
    if report.overall() == CheckStatus::Fail {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
async fn plan(
    target: &CoreTarget,
    path: Option<std::path::PathBuf>,
    rescan: bool,
    run_on: Option<String>,
    json: bool,
) -> ExitCode {
    let dir = match path
        .map_or_else(std::env::current_dir, Ok)
        .and_then(std::fs::canonicalize)
    {
        Ok(d) => d,
        Err(e) => return fail(&format!("project folder: {e}")),
    };
    // canonicalize gives a \\?\ path on Windows; send the plain form.
    let dir = dir.display().to_string();
    let dir = dir
        .strip_prefix(r"\\?\")
        .map_or_else(|| dir.clone(), str::to_string);
    let (mut client, started) = match target.connect_or_start().await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if started && !json {
        println!("(started the Runtime Core)\n");
    }
    let params = serde_json::to_value(ProjectPlanParams {
        path: dir,
        rescan,
        framework: None,
        target: run_on,
        mate_flutter: false,
    })
    .unwrap_or_default();
    let out: Value = match client.call(methods::PROJECT_PLAN, params).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    let facts: Result<tumr_resolver::project::ProjectFacts, _> =
        serde_json::from_value(out["project"].clone());
    let plan: Result<tumr_resolver::plan::Plan, _> = serde_json::from_value(out["plan"].clone());
    match (facts, plan) {
        (Ok(f), Ok(p)) => {
            plan_print::print(&f, &p);
            if p.conflicts.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (Err(e), _) | (_, Err(e)) => fail(&format!("unexpected plan format: {e}")),
    }
}

fn format_uptime(s: u64) -> String {
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min {} s", s / 60, s % 60),
        _ => format!("{} h {} min", s / 3600, (s % 3600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn uptime_formatting() {
        assert_eq!(format_uptime(5), "5 s");
        assert_eq!(format_uptime(125), "2 min 5 s");
        assert_eq!(format_uptime(7260), "2 h 1 min");
    }
}
