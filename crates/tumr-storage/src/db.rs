//! The SQLite database: opening, pragmas and migrations.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::migrations::{latest_version, Migration, MIGRATIONS};

/// File name of the database inside the data root.
pub const DB_FILE: &str = "tumr.db";

/// Storage errors with user-facing messages.
#[derive(Debug)]
pub enum StorageError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    /// The database was written by a newer version of the product.
    TooNew {
        found: u32,
        supported: u32,
    },
    /// A migration failed; the database was left at `at_version` (the transaction rolled back).
    MigrationFailed {
        version: u32,
        description: &'static str,
        at_version: u32,
        error: rusqlite::Error,
    },
    /// A request that does not match the stored data (e.g. an unknown id).
    Invalid(String),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "database error: {e}"),
            Self::Io(e) => write!(f, "database file error: {e}"),
            Self::TooNew { found, supported } => write!(
                f,
                "the database has schema version {found}, but this version of the product supports up to {supported}; \
                 update the product or remove the database"
            ),
            Self::MigrationFailed { version, description, at_version, error } => {
                write!(f, "database upgrade to version {version} ({description}) failed (still at {at_version}): {error}")
            }
            Self::Invalid(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<rusqlite::Error> for StorageError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl From<std::io::Error> for StorageError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// An open, migrated database.
#[derive(Debug)]
pub struct Db {
    conn: Connection,
    path: PathBuf,
}

impl Db {
    /// Opens (creating if needed) `<root>/tumr.db` and brings the schema up to date.
    pub fn open_in(root: &Path) -> Result<Self, StorageError> {
        Self::open(&root.join(DB_FILE))
    }

    /// Opens a database file and applies all pending migrations.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::open_with(path, MIGRATIONS)
    }

    pub(crate) fn open_with(path: &Path, migrations: &[Migration]) -> Result<Self, StorageError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut db = Self {
            conn,
            path: path.to_path_buf(),
        };
        db.migrate(migrations)?;
        db.make_private();
        Ok(db)
    }

    /// STOR-002: the database and its WAL files are readable by this user only (plus SYSTEM and
    /// Administrators), whatever the folder's permissions. Re-applied on every open, because
    /// SQLite recreates the `-wal` / `-shm` files. A failure is logged, not fatal: the data stays
    /// usable and the private home folder already protects it in the default setup.
    fn make_private(&self) {
        #[cfg(windows)]
        {
            let base = self.path.as_os_str().to_owned();
            for suffix in ["", "-wal", "-shm"] {
                let mut p = base.clone();
                p.push(suffix);
                let p = std::path::PathBuf::from(p);
                if p.is_file() {
                    if let Err(e) = tumr_platform::secure_file::make_private(&p) {
                        tracing::warn!(file = %p.display(), error = %e, "cannot restrict database file permissions");
                    }
                }
            }
        }
    }

    /// STOR-001: deletes audit-log entries and environment scans older than `days` (0 = keep
    /// everything), and (OPT-122) finished sessions with their events. Returns how many rows went
    /// (audit, scans).
    pub fn prune(&self, days: u32, now_unix: i64) -> Result<(usize, usize), StorageError> {
        if days == 0 {
            return Ok((0, 0));
        }
        let cutoff = now_unix - i64::from(days) * 86_400;
        let audit = self
            .conn
            .execute("DELETE FROM audit_log WHERE at_unix < ?1", [cutoff])?;
        let scans = self
            .conn
            .execute("DELETE FROM env_scans WHERE scanned_unix < ?1", [cutoff])?;
        // the events first: they point to their session; one that has not ended always stays
        let old =
            "SELECT id FROM sessions WHERE updated_unix < ?1 AND state IN ('idle', 'stopped')";
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            &format!("DELETE FROM session_events WHERE session_id IN ({old})"),
            [cutoff],
        )?;
        tx.execute(
            &format!("DELETE FROM sessions WHERE id IN ({old})"),
            [cutoff],
        )?;
        tx.commit()?;
        Ok((audit, scans))
    }

    /// A value from the `meta` key/value table (`None` when the key is not set).
    pub fn meta_get(&self, key: &str) -> Result<Option<String>, StorageError> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Sets a value in the `meta` key/value table (OPT-9: the user's "run on" choice).
    pub fn meta_set(&self, key: &str, value: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Current schema version (`PRAGMA user_version`).
    pub fn schema_version(&self) -> Result<u32, StorageError> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// Database file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Journal mode in effect (expected: `wal`).
    pub fn journal_mode(&self) -> Result<String, StorageError> {
        Ok(self
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))?)
    }

    /// Runs `PRAGMA quick_check`; returns `true` when the database is consistent.
    pub fn quick_check(&self) -> Result<bool, StorageError> {
        let result: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok(result == "ok")
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    fn migrate(&mut self, migrations: &[Migration]) -> Result<(), StorageError> {
        let current = self.schema_version()?;
        let supported = migrations.last().map_or(0, |m| m.version);
        if current > supported {
            return Err(StorageError::TooNew {
                found: current,
                supported,
            });
        }
        for m in migrations.iter().filter(|m| m.version > current) {
            let at = self.schema_version()?;
            let tx = self.conn.transaction()?;
            let result = tx
                .execute_batch(m.sql)
                .and_then(|()| tx.pragma_update(None, "user_version", m.version));
            match result {
                Ok(()) => tx.commit()?,
                Err(error) => {
                    drop(tx); // rolls back
                    return Err(StorageError::MigrationFailed {
                        version: m.version,
                        description: m.description,
                        at_version: at,
                        error,
                    });
                }
            }
        }
        Ok(())
    }
}

/// Highest schema version supported by this build.
#[must_use]
pub fn supported_schema_version() -> u32 {
    latest_version()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn temp_db_path(tag: &str) -> PathBuf {
        // TEST-004: under %TEMP%\tumr-tests, swept by the next run
        tumr_platform::test_dirs::fresh(&format!("storage-{tag}")).join(DB_FILE)
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn prune_drops_old_audit_and_scans_only() {
        let path = temp_db_path("prune");
        let db = Db::open(&path).unwrap();
        let now = 1_800_000_000_i64;
        for (at, tag) in [(now - 100 * 86_400, "old"), (now - 86_400, "new")] {
            db.conn
                .execute(
                    "INSERT INTO audit_log (at_unix, client_id, action) VALUES (?1, ?2, 'test')",
                    rusqlite::params![at, tag],
                )
                .unwrap();
            db.conn
                .execute(
                    "INSERT INTO env_scans (scanned_unix, report_json) VALUES (?1, '{}')",
                    [at],
                )
                .unwrap();
        }
        assert_eq!(db.prune(0, now).unwrap(), (0, 0), "0 keeps everything");
        assert_eq!(db.prune(90, now).unwrap(), (1, 1));
        let left: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1);
        drop(db);
        cleanup(&path);
    }

    #[cfg(windows)]
    #[test]
    fn database_files_are_private() {
        let path = temp_db_path("acl");
        let db = Db::open(&path).unwrap();
        let dacl = tumr_platform::secure_file::file_dacl_sddl(&path).unwrap();
        assert!(dacl.starts_with("D:P"), "{dacl}");
        assert_eq!(dacl.matches("(A;").count(), 3, "{dacl}");
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn new_database_is_migrated_to_latest_in_wal_mode() {
        let p = temp_db_path("new");
        let db = Db::open(&p).unwrap();
        assert_eq!(db.schema_version().unwrap(), supported_schema_version());
        assert_eq!(db.journal_mode().unwrap(), "wal");
        assert!(db.quick_check().unwrap());
        let created: String = db
            .conn()
            .query_row("SELECT value FROM meta WHERE key='created_unix'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(created.parse::<u64>().unwrap() > 1_700_000_000);
        drop(db);
        cleanup(&p);
    }

    #[test]
    fn meta_values_are_set_and_replaced() {
        let p = temp_db_path("meta");
        let db = Db::open(&p).unwrap();
        assert_eq!(db.meta_get("run_on").unwrap(), None);
        db.meta_set("run_on", "phone").unwrap();
        db.meta_set("run_on", "both").unwrap();
        assert_eq!(db.meta_get("run_on").unwrap().as_deref(), Some("both"));
        drop(db);
        cleanup(&p);
    }

    #[test]
    fn reopening_is_idempotent() {
        let p = temp_db_path("reopen");
        drop(Db::open(&p).unwrap());
        let db = Db::open(&p).unwrap();
        assert_eq!(db.schema_version().unwrap(), supported_schema_version());
        let n: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM meta", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "migration 1 must not run twice");
        drop(db);
        cleanup(&p);
    }

    #[test]
    fn newer_database_is_refused() {
        let p = temp_db_path("too-new");
        {
            let c = Connection::open(&p).unwrap();
            c.pragma_update(None, "user_version", 999).unwrap();
        }
        match Db::open(&p) {
            Err(StorageError::TooNew { found: 999, .. }) => {}
            other => panic!("expected TooNew, got {other:?}"),
        }
        cleanup(&p);
    }

    #[test]
    fn failing_migration_rolls_back_and_keeps_previous_version() {
        const GOOD: Migration = Migration {
            version: 1,
            description: "good",
            sql: "CREATE TABLE a(x INTEGER) STRICT;",
        };
        const BAD: Migration = Migration {
            version: 2,
            description: "bad",
            sql: "CREATE TABLE b(y INTEGER) STRICT; THIS IS NOT SQL;",
        };
        let p = temp_db_path("rollback");
        match Db::open_with(&p, &[GOOD, BAD]) {
            Err(StorageError::MigrationFailed {
                version: 2,
                at_version: 1,
                ..
            }) => {}
            other => panic!("expected MigrationFailed, got {other:?}"),
        }
        let c = Connection::open(&p).unwrap();
        let v: u32 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 1);
        let b_exists: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='b'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(b_exists, 0, "partial migration must be rolled back");
        drop(c);
        cleanup(&p);
    }
}
