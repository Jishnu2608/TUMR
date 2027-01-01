//! User configuration: `<root>/config.toml`.
//!
//! Missing file or missing keys mean defaults. Unknown keys are rejected so typos are not
//! silently ignored. Privacy-relevant settings default to off.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name inside the data root.
pub const CONFIG_FILE: &str = "config.toml";

/// Whole configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub core: CoreConfig,
    pub privacy: PrivacyConfig,
    pub storage: StorageConfig,
    pub device: DeviceConfig,
    pub update: UpdateConfig,
}

/// DEC-036 (owner, 2026-11-20): the update channel when `manifest_url` is empty: the manifest of
/// the latest GitHub release.
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/Jishnu2608/TUMR/releases/latest/download/releases.json";

impl UpdateConfig {
    /// The manifest to check: the configured URL, the default when empty, `None` when `off`.
    #[must_use]
    pub fn manifest(&self) -> Option<String> {
        match self.manifest_url.trim() {
            "" => Some(DEFAULT_MANIFEST_URL.to_string()),
            u if u.eq_ignore_ascii_case("off") => None,
            u => Some(u.to_string()),
        }
    }
}

/// `[update]` section (REL-002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    /// Release manifest (`releases.json`). Empty = the project's GitHub Releases
    /// ([`DEFAULT_MANIFEST_URL`], DEC-036); `off` = no update checks. HTTPS only (plain HTTP is
    /// accepted for 127.0.0.1 / localhost, for testing).
    pub manifest_url: String,
    /// `stable`, or `beta` (also offers stable releases).
    pub channel: String,
    /// Refuse an installer without a valid Authenticode signature.
    pub require_signed: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            manifest_url: String::new(),
            channel: "stable".into(),
            require_signed: false,
        }
    }
}

/// `[device]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeviceConfig {
    /// Port of the product's own adb server (never 5037, which belongs to Android Studio and the
    /// user's `adb`). If taken by another program, the next free port is used.
    pub adb_port: u16,
    /// HW-02: the emulator's GPU mode: `host` (the PC's graphics card), or
    /// `swiftshader` (software graphics) for PCs whose graphics driver fails. Empty =
    /// the mode the last successful start used with this emulator version, else `host`.
    pub gpu: String,
    /// TB-161: a stopped emulator sleeps so many minutes before it ends, for a start within seconds.
    /// 0 = never.
    pub sleep_minutes: u32,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self {
            adb_port: 5137,
            gpu: String::new(),
            sleep_minutes: 15,
        }
    }
}

/// `[storage]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageConfig {
    /// Folder for toolchains (JDK, Android SDK, images, AVDs, Node, Flutter, downloads).
    /// Empty = inside the home folder. Must be an absolute path.
    pub toolchains_dir: String,
    /// STOR-001: audit-log entries and environment scans older than this many days are deleted
    /// when the Core starts. 0 = keep forever. Missing = [`DEFAULT_RETENTION_DAYS`].
    pub retention_days: Option<u32>,
    /// USB-401 / USB-D6: the most the retained device logs (`<home>/device-logs`) may use, in
    /// MB, over all devices. Missing = 200.
    pub device_logs_cap_mb: Option<u64>,
}

/// Default for `[storage] retention_days`.
pub const DEFAULT_RETENTION_DAYS: u32 = 90;

impl StorageConfig {
    /// The retention in days (0 = keep forever).
    #[must_use]
    pub fn retention(&self) -> u32 {
        self.retention_days.unwrap_or(DEFAULT_RETENTION_DAYS)
    }

    /// The device-log storage cap in bytes (USB-D6).
    #[must_use]
    pub fn device_logs_cap(&self) -> u64 {
        self.device_logs_cap_mb.unwrap_or(200).max(1) * 1024 * 1024
    }
}

/// `[core]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoreConfig {
    /// Log filter, e.g. `info`, `debug`, `tumr_core=trace`. The `TUMR_LOG` environment variable wins.
    pub log: String,
}

impl Default for CoreConfig {
    fn default() -> Self {
        Self { log: "info".into() }
    }
}

/// `[privacy]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacyConfig {
    /// Anonymous usage statistics. Off unless the user turns it on (master spec §11).
    pub telemetry: bool,
}

/// Config loading errors.
#[derive(Debug)]
pub enum ConfigError {
    Io(PathBuf, std::io::Error),
    Parse(PathBuf, String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(p, e) => write!(f, "cannot read {}: {e}", p.display()),
            Self::Parse(p, e) => write!(f, "invalid {}: {e}", p.display()),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Commented template written on first start, so users can see the available settings.
pub const DEFAULT_TEMPLATE: &str = r#"# Toolchain Universal Mobile Runtime configuration.
# Delete a line to go back to its default.

[core]
# Log level: error | warn | info | debug | trace (the TUMR_LOG environment variable overrides this)
log = "info"

[privacy]
# Anonymous usage statistics. Off by default.
telemetry = false

[storage]
# Where toolchains go (JDK, Android SDK, emulator images, AVDs, Node, Flutter, downloads).
# Several GB. Empty = inside this folder. Example: toolchains_dir = 'D:\TUMR'
toolchains_dir = ""
# Days to keep audit-log entries and environment scans (deleted when the Core starts).
# 0 = keep forever. Default 90.
# retention_days = 90

[device]
# Port of the product's own adb server. 5037 (Android Studio / your own adb) is never used.
adb_port = 5137
# Emulator GPU mode: "host" (graphics card) or "swiftshader" (software graphics,
# slower; for PCs where the app shows a black screen). Empty = the mode of the
# last successful start, else "host". `tumr run --gpu <mode>` overrides it for one run.
gpu = ""
# A stopped emulator sleeps this many minutes, so that it is back within seconds. It uses no
# processor then, but keeps its memory; it ends sooner when the PC needs that. 0 = never.
sleep_minutes = 15

[update]
# Release manifest checked at start and by `tumr update` (only that file is downloaded; you
# decide whether to install). Empty = the project's GitHub Releases. "off" = no update checks.
manifest_url = ""
# stable | beta
channel = "stable"
# Only install signed updates.
require_signed = false
"#;

impl Config {
    /// Toolchains folder for a home folder (`[storage] toolchains_dir`, else the home itself).
    /// A relative `toolchains_dir` is rejected (returns an error message).
    pub fn toolchains_root(&self, home: &Path) -> Result<PathBuf, String> {
        let t = self.storage.toolchains_dir.trim();
        if t.is_empty() {
            return Ok(home.to_path_buf());
        }
        let p = PathBuf::from(t);
        if p.is_absolute() {
            Ok(p)
        } else {
            Err(format!(
                "[storage] toolchains_dir must be an absolute path, got '{t}'"
            ))
        }
    }

    /// Parses TOML text.
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Loads `<root>/config.toml`; a missing file yields the defaults.
    pub fn load_in(root: &Path) -> Result<Self, ConfigError> {
        let path = root.join(CONFIG_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map_err(|e| ConfigError::Parse(path, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ConfigError::Io(path, e)),
        }
    }

    /// Writes the commented default template if no config file exists yet. Returns whether it wrote one.
    pub fn write_template_if_missing(root: &Path) -> std::io::Result<bool> {
        let path = root.join(CONFIG_FILE);
        if path.exists() {
            return Ok(false);
        }
        std::fs::create_dir_all(root)?;
        std::fs::write(&path, DEFAULT_TEMPLATE)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_channel_defaults_to_github_and_can_be_turned_off() {
        let mut u = UpdateConfig::default();
        assert_eq!(u.manifest().as_deref(), Some(DEFAULT_MANIFEST_URL));
        u.manifest_url = " OFF ".into();
        assert_eq!(u.manifest(), None);
        u.manifest_url = "https://example.org/releases.json".into();
        assert_eq!(
            u.manifest().as_deref(),
            Some("https://example.org/releases.json")
        );
        // the written template keeps the default (empty)
        let c: Config = toml::from_str(DEFAULT_TEMPLATE).unwrap();
        assert_eq!(c.update.manifest().as_deref(), Some(DEFAULT_MANIFEST_URL));
    }

    #[test]
    fn toolchains_dir_setting() {
        let home = Path::new(r"C:\Users\u\.tumr");
        let c = Config::default();
        assert_eq!(c.toolchains_root(home).unwrap(), home);
        let c = Config::parse("[storage]\ntoolchains_dir = 'D:\\TUMR'\n").unwrap();
        assert_eq!(c.toolchains_root(home).unwrap(), Path::new(r"D:\TUMR"));
        let c = Config::parse("[storage]\ntoolchains_dir = 'relative'\n").unwrap();
        assert!(c.toolchains_root(home).is_err());
        assert!(
            Config::parse("[storage]\ntoolchain_dir = 'x'\n").is_err(),
            "typos rejected"
        );
        assert_eq!(Config::parse(DEFAULT_TEMPLATE).unwrap(), Config::default());
    }

    #[test]
    fn retention_setting() {
        assert_eq!(
            Config::default().storage.retention(),
            DEFAULT_RETENTION_DAYS
        );
        let c = Config::parse(
            "[storage]
retention_days = 0
",
        )
        .unwrap();
        assert_eq!(c.storage.retention(), 0);
        let c = Config::parse(
            "[storage]
retention_days = 30
",
        )
        .unwrap();
        assert_eq!(c.storage.retention(), 30);
    }

    #[test]
    fn defaults_are_safe() {
        let c = Config::default();
        assert_eq!(c.core.log, "info");
        assert!(!c.privacy.telemetry, "telemetry must default to off");
    }

    #[test]
    fn template_parses_to_defaults() {
        assert_eq!(Config::parse(DEFAULT_TEMPLATE).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c = Config::parse("[core]\nlog = \"debug\"\n").unwrap();
        assert_eq!(c.core.log, "debug");
        assert!(!c.privacy.telemetry);
    }

    #[test]
    fn unknown_keys_and_wrong_types_are_errors() {
        assert!(Config::parse("[core]\nlgo = \"debug\"\n").is_err());
        assert!(Config::parse("[privacy]\ntelemetry = \"yes\"\n").is_err());
        assert!(Config::parse("[nonsense]\n").is_err());
    }

    #[test]
    fn load_missing_file_gives_defaults_and_template_is_written_once() {
        let dir = std::env::temp_dir().join(format!("tumr-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Config::load_in(&dir).unwrap(), Config::default());
        assert!(Config::write_template_if_missing(&dir).unwrap());
        assert!(!Config::write_template_if_missing(&dir).unwrap());
        std::fs::write(dir.join(CONFIG_FILE), "[core]\nlog = \"warn\"\n").unwrap();
        assert_eq!(Config::load_in(&dir).unwrap().core.log, "warn");
        std::fs::write(dir.join(CONFIG_FILE), "not = [toml").unwrap();
        assert!(matches!(Config::load_in(&dir), Err(ConfigError::Parse(..))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
