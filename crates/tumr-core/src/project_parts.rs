//! OPT-118: which project uses which installed part. Every plan names the parts of its project;
//! the last plan of each project is kept in `<data>/project-parts.json`. Nothing is ever deleted
//! because of it: a part without a known project may belong to one TUMR has not seen.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tumr_resolver::plan::{Action, Plan};

const FILE: &str = "project-parts.json";
/// Projects kept: the newest plans.
const KEEP: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    path: String,
    planned_unix: i64,
    /// The folders or programs the plan reuses.
    parts: Vec<String>,
}

static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn load(data_root: &Path) -> Vec<Known> {
    std::fs::read_to_string(data_root.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn plain(p: &str) -> String {
    p.trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_lowercase()
}

/// Notes the parts `plan` reuses for its project.
pub fn note(data_root: &Path, plan: &Plan, now: i64) {
    let parts: Vec<String> = plan
        .items
        .iter()
        .filter_map(|i| match &i.action {
            Action::Reuse { path, .. } => Some(path.clone()),
            Action::Install => None,
        })
        .collect();
    let _turn = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut all = load(data_root);
    let key = plain(&plan.project);
    // the same plan as before: nothing to write
    if all
        .iter()
        .any(|k| plain(&k.path) == key && k.parts == parts && now - k.planned_unix < 24 * 60 * 60)
    {
        return;
    }
    all.retain(|k| plain(&k.path) != key);
    all.insert(
        0,
        Known {
            path: plan.project.clone(),
            planned_unix: now,
            parts,
        },
    );
    all.truncate(KEEP);
    if let Ok(t) = serde_json::to_string_pretty(&all) {
        let _ = std::fs::write(data_root.join(FILE), t);
    }
}

/// For each component (`id`, its folder) the names of the projects that use it. Projects whose
/// folder is gone do not count. `None` while no plan was made since this is kept: nothing can be
/// said then.
#[must_use]
pub fn used_by(
    data_root: &Path,
    components: &[(String, String)],
) -> Option<BTreeMap<String, Vec<String>>> {
    let known: Vec<Known> = load(data_root)
        .into_iter()
        .filter(|k| Path::new(&k.path).is_dir())
        .collect();
    if known.is_empty() {
        return None;
    }
    let inside = |part: &str, folder: &str| {
        let (part, folder) = (plain(part), plain(folder));
        part == folder || part.starts_with(&format!("{folder}\\"))
    };
    Some(
        components
            .iter()
            .map(|(id, folder)| {
                let names = known
                    .iter()
                    // a plan may name a program in the part's folder, or the folder around it
                    .filter(|k| {
                        k.parts
                            .iter()
                            .any(|p| inside(p, folder) || inside(folder, p))
                    })
                    .filter_map(|k| Path::new(&k.path).file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .collect();
                (id.clone(), names)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(project: &Path, parts: &[&str]) -> Plan {
        let item = |path: &&str| {
            serde_json::json!({ "component": "x", "title": "x", "package": null, "version": null,
                "min": null, "action": { "kind": "reuse", "path": path, "version": null },
                "approx_download_bytes": 0, "approx_disk_bytes": 0, "licence": null,
                "reason": "", "sources": [] })
        };
        serde_json::from_value(serde_json::json!({
            "project": project, "profile": "p", "pack_version": "1",
            "items": parts.iter().map(item).collect::<Vec<_>>(),
            "licences": [], "admin_actions": [], "conflicts": [], "notes": [],
            "total_download_bytes": 0, "total_disk_bytes": 0, "disk_free_bytes": 0, "disk_ok": true
        }))
        .unwrap()
    }

    #[test]
    fn parts_know_their_projects_until_those_are_gone() {
        let tmp = crate::test_support::TempRoot::new("parts");
        let root = tmp.path();
        let (shop, game) = (root.join("shop"), root.join("game"));
        for p in [&shop, &game] {
            std::fs::create_dir_all(p).unwrap();
        }
        let of = |id: &str, folder: &str| (id.to_string(), folder.to_string());
        let parts = [
            of("jdk", r"D:\U\jdks\17"),
            of("ndk-27", r"D:\U\sdk\ndk\27"),
            of("ndk-28", r"D:\U\sdk\ndk\28"),
        ];
        assert_eq!(used_by(root, &parts), None, "no plan yet: no claim");
        note(
            root,
            &plan(&shop, &[r"D:\U\jdks\17\bin\java.exe", r"D:\U\sdk\ndk\27"]),
            1,
        );
        note(root, &plan(&game, &[r"d:/u/jdks/17"]), 2);
        let used = used_by(root, &parts).unwrap();
        assert_eq!(used["jdk"], ["game", "shop"]);
        assert_eq!(used["ndk-27"], ["shop"]);
        assert_eq!(used["ndk-28"], Vec::<String>::new());
        // a new plan takes the place of the old one; a deleted project does not count
        note(root, &plan(&shop, &[r"D:\U\sdk\ndk\28"]), 3);
        std::fs::remove_dir_all(&game).unwrap();
        let used = used_by(root, &parts).unwrap();
        assert_eq!(used["ndk-28"], ["shop"]);
        assert!(used["jdk"].is_empty() && used["ndk-27"].is_empty());
    }
}
