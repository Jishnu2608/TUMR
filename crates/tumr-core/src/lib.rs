//! Runtime Core of the Toolchain Universal Mobile Runtime.
//!
//! The Core is a per-user background service that owns all runtime state:
//! environment, devices, sessions, processes and diagnostics. The CLI, the
//! desktop app and the MCP server are thin clients of it.
//!
//! Implemented so far: managed paths, single-instance lock, logging, process
//! lifecycle (CORE-002) and the local JSON-RPC API over a user-only named pipe
//! (CORE-003). Tokens (CORE-004) and storage (CORE-005) follow.

pub mod agent_api;
pub mod api_server;
pub mod app_api;
pub mod auth;
pub mod build_api;
pub mod create_api;
pub mod custom_sizes;
pub mod daemon;
pub mod device_api;
pub mod device_logs;
pub mod diag_api;
pub mod doctor;
pub mod fold_api;
pub mod gpu_mode;
pub mod home_api;
mod icon;
pub mod install_api;
pub mod instance;
pub mod key_api;
pub mod launcher;
pub mod load;
pub mod logging;
pub mod manage_api;
pub mod mate_api;
pub mod mate_build;
pub(crate) mod mate_demo;
pub mod mate_full;
pub mod mate_host;
pub(crate) mod mate_limits;
pub(crate) mod mate_space;
pub(crate) mod mate_tap;
mod mate_updates;
pub mod operation;
pub mod paths;
pub mod preview_api;
pub mod project_api;
pub mod project_parts;
pub mod render_log;
pub mod run_api;
pub mod serve_api;
pub mod session_api;
pub mod source_path;
pub mod test_api;
pub mod unused;
pub mod watch;

#[cfg(test)]
pub(crate) mod test_support;

/// Product name shown to users.
pub const PRODUCT_NAME: &str = "Toolchain Universal Mobile Runtime";

/// Version of the Runtime Core, taken from the workspace manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One-line identification used by `--version` output and logs.
#[must_use]
pub fn version_line(binary: &str) -> String {
    format!("{binary} {VERSION} ({PRODUCT_NAME})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_contains_binary_version_and_product() {
        let line = version_line("tumr-core");
        assert!(line.starts_with("tumr-core "));
        assert!(line.contains(VERSION));
        assert!(line.contains(PRODUCT_NAME));
    }

    #[test]
    fn version_is_semver_like() {
        assert_eq!(VERSION.split('.').count(), 3);
    }
}
pub mod together;
pub mod wifi_api;
