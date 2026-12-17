//! DEC-022: the current run's problems and newest log lines, kept across a Core restart. One
//! row: the Core saves it when the run's diagnostics change and reads it once at start.

use rusqlite::{params, OptionalExtension};

use crate::db::{Db, StorageError};

impl Db {
    /// Replaces the saved diagnostics with `json`.
    ///
    /// # Errors
    /// The database cannot be written.
    pub fn save_diag_snapshot(&self, saved_unix: i64, json: &str) -> Result<(), StorageError> {
        self.conn().execute(
            "INSERT INTO diag_snapshot (id, saved_unix, data) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET saved_unix = excluded.saved_unix, data = excluded.data",
            params![saved_unix, json],
        )?;
        Ok(())
    }

    /// The saved diagnostics and when they were saved, if any.
    ///
    /// # Errors
    /// The database cannot be read.
    pub fn load_diag_snapshot(&self) -> Result<Option<(i64, String)>, StorageError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT saved_unix, data FROM diag_snapshot WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::tests::temp_db_path;
    use crate::db::Db;

    #[test]
    fn the_snapshot_is_replaced_and_read_back() {
        let db = Db::open(&temp_db_path("diag-snapshot")).unwrap();
        assert_eq!(db.load_diag_snapshot().unwrap(), None);
        db.save_diag_snapshot(1, "{\"a\":1}").unwrap();
        db.save_diag_snapshot(2, "{\"a\":2}").unwrap();
        assert_eq!(
            db.load_diag_snapshot().unwrap(),
            Some((2, "{\"a\":2}".into()))
        );
    }
}
