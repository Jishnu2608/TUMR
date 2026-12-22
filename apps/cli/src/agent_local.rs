//! DEC-031: Claude Code's **local** scope: a server for one project, private to this user, in
//! `~/.claude.json` under `projects.<folder>.mcpServers`. Nothing with this PC's `tumr.exe` path
//! goes into the project's `.mcp.json`.
//!
//! `<folder>` is the key Claude Code itself uses (checked with 2.1.337 on 2026-12-19): the root
//! of the git repository (for a worktree the main one), else the folder; with `/`.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// The folder Claude Code files this project under.
#[must_use]
pub fn project_key(project: &Path) -> String {
    let root = git_root(project).unwrap_or_else(|| project.to_path_buf());
    let text = on_disk_case(&root).display().to_string().replace('\\', "/");
    if text.len() > 3 {
        text.trim_end_matches('/').to_string()
    } else {
        text
    }
}

/// `d:\work\App` as the disk spells it. Claude Code keys by the spelling of its working folder,
/// which is the real one unless somebody typed it differently.
fn on_disk_case(p: &Path) -> PathBuf {
    let Ok(real) = p.canonicalize() else {
        return p.to_path_buf();
    };
    let real = real.display().to_string();
    let real = real.strip_prefix(r"\\?\").unwrap_or(&real);
    // a mapped or substituted drive resolves to another path: keep the one in use
    if real.eq_ignore_ascii_case(&p.display().to_string().replace('/', "\\")) {
        PathBuf::from(real)
    } else {
        p.to_path_buf()
    }
}

fn git_root(project: &Path) -> Option<PathBuf> {
    let root = project.ancestors().find(|d| d.join(".git").exists())?;
    let git = root.join(".git");
    // a worktree's `.git` is a file: `gitdir: <main>/.git/worktrees/<name>`
    if let Ok(text) = std::fs::read_to_string(&git) {
        let dir = text.trim().strip_prefix("gitdir:")?.trim();
        let dir = root.join(dir);
        let main = dir
            .ancestors()
            .find(|d| d.file_name().is_some_and(|n| n == "worktrees"))
            .and_then(Path::parent)
            .filter(|d| d.file_name().is_some_and(|n| n == ".git"))
            .and_then(Path::parent);
        return Some(main.map_or_else(|| root.to_path_buf(), Path::to_path_buf));
    }
    Some(root.to_path_buf())
}

/// The keys in the file for this project: normally one, more when it was opened with other
/// upper and lower case letters.
fn keys(v: &Value, key: &str) -> Vec<String> {
    v["projects"]
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
        .filter(|k| k.eq_ignore_ascii_case(key))
        .cloned()
        .collect()
}

/// This project's `tumr` server entry.
#[must_use]
pub fn entry(v: &Value, project: &Path) -> Option<Value> {
    keys(v, &project_key(project))
        .iter()
        .find_map(|k| v["projects"][k]["mcpServers"].get("tumr").cloned())
}

/// Every project with a `tumr` server entry: folder and entry.
#[must_use]
pub fn entries(v: &Value) -> Vec<(String, Value)> {
    v["projects"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, p)| Some((k.clone(), p["mcpServers"].get("tumr")?.clone())))
        .collect()
}

/// Sets this project's `tumr` entry; everything else in the file stays.
pub fn set(v: &mut Value, project: &Path, entry: &Value) {
    if !v["projects"].is_object() {
        v["projects"] = json!({});
    }
    let key = project_key(project);
    let mut at = keys(v, &key);
    if at.is_empty() {
        at.push(key);
    }
    for k in at {
        let p = &mut v["projects"][&k];
        if !p.is_object() {
            *p = json!({});
        }
        if !p["mcpServers"].is_object() {
            p["mcpServers"] = json!({});
        }
        p["mcpServers"]["tumr"] = entry.clone();
    }
}

/// Takes this project's `tumr` entry out. Returns whether there was one. A project entry that
/// held nothing else goes too; Claude Code's own entries keep their (empty) server list.
pub fn remove(v: &mut Value, project: &Path) -> bool {
    let mut found = false;
    for k in keys(v, &project_key(project)) {
        let p = &mut v["projects"][&k];
        let Some(servers) = p.get_mut("mcpServers").and_then(Value::as_object_mut) else {
            continue;
        };
        found |= servers.remove("tumr").is_some();
        let ours = servers.is_empty() && p.as_object().is_some_and(|o| o.len() == 1);
        if found && ours {
            if let Some(all) = v["projects"].as_object_mut() {
                all.shift_remove(&k);
            }
        }
    }
    if found && v["projects"].as_object().is_some_and(Map::is_empty) {
        if let Some(o) = v.as_object_mut() {
            o.shift_remove("projects");
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-local-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        on_disk_case(&d.canonicalize().map_or(d.clone(), |c| {
            PathBuf::from(c.display().to_string().trim_start_matches(r"\\?\"))
        }))
    }

    /// The keys Claude Code 2.1.337 wrote for the same layout.
    #[test]
    fn keys_are_the_ones_claude_code_uses() {
        let d = temp("keys");
        let slash = |p: &Path| p.display().to_string().replace('\\', "/");
        let plain = d.join("Proj A");
        std::fs::create_dir_all(plain.join("sub")).unwrap();
        assert_eq!(project_key(&plain), slash(&plain));
        assert_eq!(project_key(&plain.join("sub")), slash(&plain.join("sub")));
        // another spelling of the same folder
        let typed = PathBuf::from(plain.display().to_string().to_lowercase());
        assert_eq!(project_key(&typed), slash(&plain));
        // a folder in a repository, and a worktree of it
        let repo = d.join("repo");
        std::fs::create_dir_all(repo.join(".git").join("worktrees").join("wt")).unwrap();
        std::fs::create_dir_all(repo.join("app")).unwrap();
        assert_eq!(project_key(&repo.join("app")), slash(&repo));
        let wt = d.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let gitdir = format!("gitdir: {}/.git/worktrees/wt\n", slash(&repo));
        std::fs::write(wt.join(".git"), gitdir).unwrap();
        assert_eq!(project_key(&wt), slash(&repo));
        // a submodule is a project of its own
        let sm = repo.join("sm");
        std::fs::create_dir_all(&sm).unwrap();
        std::fs::write(sm.join(".git"), "gitdir: ../.git/modules/sm\n").unwrap();
        assert_eq!(project_key(&sm), slash(&sm));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn set_and_remove_touch_only_this_projects_tumr() {
        let d = temp("set");
        let key = project_key(&d);
        let before = json!({
            "numStartups": 3, "mcpServers": { "other": { "command": "o" } },
            "projects": {
                "C:/else": { "mcpServers": { "tumr": { "command": "keep" } } },
                key.clone(): { "allowedTools": ["x"], "mcpServers": {}, "lastCost": 0.123_456_789 }
            }
        });
        let mut v = before.clone();
        let e = json!({ "command": "t" });
        set(&mut v, &d, &e);
        assert_eq!(entry(&v, &d), Some(e.clone()));
        let once = v.clone();
        set(&mut v, &d, &e);
        assert_eq!(v, once, "setting twice changes nothing");
        assert_eq!(entries(&v).len(), 2);
        assert!(remove(&mut v, &d));
        assert_eq!(v.to_string(), before.to_string(), "same content and order");
        assert!(!remove(&mut v, &d));
        assert_eq!(v, before);
        // a file setup created is empty again
        let mut fresh = json!({});
        set(&mut fresh, &d, &e);
        assert!(remove(&mut fresh, &d));
        assert_eq!(fresh, json!({}));
        // a key in other letters is the same project
        let mut typed = json!({ "projects": { key.to_lowercase(): { "allowedTools": [] } } });
        set(&mut typed, &d, &e);
        assert_eq!(typed["projects"].as_object().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
