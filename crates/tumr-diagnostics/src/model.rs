//! The normalised diagnostic every collector's output becomes (DIA-002).

use serde::{Deserialize, Serialize};
pub use tumr_adapter::Severity;

/// The six categories of the PRD (FR-DIA-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// The machine or toolchain: missing/wrong SDK, JDK, licence, tool, port in use, out of memory.
    Environment,
    /// The project does not compile or package (compiler, resource, bundler, Gradle script errors).
    Build,
    /// The app runs but reported an error it survived (Flutter framework exception, JS error).
    Runtime,
    /// The app process died (uncaught exception, native signal, ANR).
    Crash,
    /// The device or emulator: offline, unauthorised, not found, out of storage, incompatible.
    Device,
    /// A host or service could not be reached (dependency download, Metro, DNS, TLS, proxy).
    Network,
}

/// Whether the user's own code is at fault (FR-DIA-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Located in the project's own sources (not `build/`, `node_modules/`, generated code).
    App,
    /// The toolchain, the device or the network — not something to fix in the app's code.
    Environment,
    /// Neither could be shown (e.g. a crash whose stack has only framework frames).
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub category: Category,
    pub origin: Origin,
    pub severity: Severity,
    /// Tool or collector that reported it: `kotlinc`, `gradle`, `dart`, `metro`, `logcat`, ...
    pub source: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<String>,
    /// Stable identity of "the same problem" ([`crate::fingerprint`]): equal for repeats.
    pub fingerprint: String,
    /// What to do about it, for problems whose cause and fix are known (RN-001: the Windows path
    /// limit). Shown to the user and to the agent next to the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// USB-402: where it happened — the run's project, app, device, session and operation
    /// (the build). Not part of the fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Context>,
}

/// USB-402: the run a problem belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Android package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The device as shown: an emulator name or a phone's opaque ID (never a phone serial).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Device model (`CPH2745`, `sdk_gphone64_x86_64`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The run's operation ID (USB-206), which also names its build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
}
