//! Local storage of the Runtime Core (CORE-005).
//!
//! - [`db`]: one SQLite database per data root (`<root>/tumr.db`, WAL mode) with ordered,
//!   transactional migrations tracked in `PRAGMA user_version`.
//! - [`components`]: records of SDK components and tools the installer manages.
//! - [`install`]: install journal (INS-003), licence acceptances (INS-004), audit log.
//! - [`mate`]: projects in TUMR Mate and the apps TUMR installed (TMW-04).
//! - [`sessions`]: session recovery journal (step 2.6).
//! - [`config`]: the user-editable `<root>/config.toml` with safe defaults.
//!
//! Nothing here talks to the network; all data stays on the machine.

pub mod components;
pub mod config;
pub mod db;
pub mod diag_snapshot;
pub mod env_scans;
pub mod install;
pub mod mate;
mod migrations;
pub mod sessions;
pub mod trust;

pub use db::{Db, StorageError};
