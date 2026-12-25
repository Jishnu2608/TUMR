//! TMW-04: what TUMR knows about projects in TUMR Mate: the choice between Preview and Full, what is
//! in Mate on which device, and which apps TUMR itself installed. Only those are ever cleaned up.

use rusqlite::{params, OptionalExtension};

use crate::db::{Db, StorageError};

/// One project, the same on every device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MateProject {
    /// Its id in the Mate link.
    pub id: String,
    pub folder: String,
    pub name: String,
    /// `react-native`, `expo`, `flutter`, `android` or `web`.
    pub kind: String,
    /// The last choice: `preview` or `full`; empty: none yet.
    pub route: String,
    /// The limits a person has accepted for Preview, comma-separated.
    pub limits: String,
    /// Its own app keeps its icon on the home screen.
    pub icon: bool,
    /// MATE-062: it was said that Preview's data does not move over.
    pub told: bool,
    pub last_unix: i64,
}

/// A project on one device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatePlace {
    pub id: String,
    /// The emulator's name or the phone's opaque id.
    pub device: String,
    /// The Mate that has it (its package); empty: none.
    pub mate: String,
    /// The app TUMR installed for it; empty: none.
    pub package: String,
    pub activity: String,
    pub last_unix: i64,
}

impl Db {
    pub fn mate_project(&self, id: &str) -> Result<Option<MateProject>, StorageError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, folder, name, kind, route, limits, icon, told, last_unix FROM mate_projects WHERE id = ?1",
                [id],
                project,
            )
            .optional()?)
    }

    /// All, the last used first.
    pub fn mate_projects(&self) -> Result<Vec<MateProject>, StorageError> {
        let mut s = self.conn().prepare(
            "SELECT id, folder, name, kind, route, limits, icon, told, last_unix FROM mate_projects ORDER BY last_unix DESC, id",
        )?;
        let all = s.query_map([], project)?.collect::<Result<_, _>>()?;
        Ok(all)
    }

    pub fn save_mate_project(&self, p: &MateProject) -> Result<(), StorageError> {
        self.conn().execute(
            "INSERT INTO mate_projects (id, folder, name, kind, route, limits, icon, told, last_unix) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET folder = excluded.folder, name = excluded.name, kind = excluded.kind, route = excluded.route,
               limits = excluded.limits, icon = excluded.icon, told = excluded.told, last_unix = excluded.last_unix",
            params![p.id, p.folder, p.name, p.kind, p.route, p.limits, p.icon, p.told, p.last_unix],
        )?;
        Ok(())
    }

    /// The projects on a device, the last used first.
    pub fn mate_places(&self, device: &str) -> Result<Vec<MatePlace>, StorageError> {
        let mut s = self.conn().prepare(
            "SELECT id, device, mate, package, activity, last_unix FROM mate_places WHERE device = ?1 ORDER BY last_unix DESC, id",
        )?;
        let all = s
            .query_map([device], |r| {
                Ok(MatePlace {
                    id: r.get(0)?,
                    device: r.get(1)?,
                    mate: r.get(2)?,
                    package: r.get(3)?,
                    activity: r.get(4)?,
                    last_unix: r.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(all)
    }

    /// Saves a place; one with neither a Mate nor an app is taken away.
    pub fn save_mate_place(&self, p: &MatePlace) -> Result<(), StorageError> {
        if p.mate.is_empty() && p.package.is_empty() {
            self.conn().execute(
                "DELETE FROM mate_places WHERE id = ?1 AND device = ?2",
                [&p.id, &p.device],
            )?;
            return Ok(());
        }
        self.conn().execute(
            "INSERT INTO mate_places (id, device, mate, package, activity, last_unix) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id, device) DO UPDATE SET mate = excluded.mate, package = excluded.package, activity = excluded.activity, last_unix = excluded.last_unix",
            params![p.id, p.device, p.mate, p.package, p.activity, p.last_unix],
        )?;
        Ok(())
    }
}

fn project(r: &rusqlite::Row) -> rusqlite::Result<MateProject> {
    Ok(MateProject {
        id: r.get(0)?,
        folder: r.get(1)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        route: r.get(4)?,
        limits: r.get(5)?,
        icon: r.get(6)?,
        told: r.get(7)?,
        last_unix: r.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_db_path;

    #[test]
    fn choices_and_places_are_kept_apart_per_device() {
        let db = Db::open(&temp_db_path("mate")).unwrap();
        let mut p = MateProject {
            id: "shop-1a2b3c".into(),
            folder: r"D:\Work\shop".into(),
            route: "preview".into(),
            last_unix: 5,
            ..MateProject::default()
        };
        db.save_mate_project(&p).unwrap();
        p.route = "full".into();
        p.told = true;
        db.save_mate_project(&p).unwrap();
        assert_eq!(db.mate_project(&p.id).unwrap(), Some(p.clone()));
        assert_eq!(db.mate_projects().unwrap(), [p.clone()]);

        let mut at = MatePlace {
            id: p.id.clone(),
            device: "standard".into(),
            package: "com.shop".into(),
            ..MatePlace::default()
        };
        db.save_mate_place(&at).unwrap();
        assert_eq!(db.mate_places("standard").unwrap(), [at.clone()]);
        assert_eq!(db.mate_places("d-1").unwrap(), []);
        at.package.clear();
        db.save_mate_place(&at).unwrap();
        assert!(
            db.mate_places("standard").unwrap().is_empty(),
            "nothing left there"
        );
        assert!(
            db.mate_project(&p.id).unwrap().is_some(),
            "the choice stays"
        );
    }
}
