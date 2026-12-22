//! DEC-031: what setup, doctor and the installer need to know about the other places an agent may
//! start `tumr.exe` from: the folders on this PC, whether git would share a file, and entries
//! whose `tumr.exe` is gone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent_clients::{self, Client};
use crate::agent_setup::{entry_in, Change, Scope};

/// `~/.claude.json`: its path, text and content.
fn claude_json() -> Option<(PathBuf, String, Value)> {
    let path = agent_clients::find("claude-code")?
        .local_config()?
        .resolve(None)?;
    let (text, v) = read_json(&path)?;
    Some((path, text, v))
}

fn read_json(path: &Path) -> Option<(String, Value)> {
    let text = std::fs::read_to_string(path).ok()?;
    let v = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some((text, v))
}

/// Project folders on this PC that may hold an agent's project files: the ones Claude Code knows
/// and the ones TUMR ran. Network folders are left out (an installer must not wait for them).
#[must_use]
pub fn known_folders() -> Vec<PathBuf> {
    let mut names: Vec<String> = claude_json()
        .and_then(|(_, _, v)| Some(v["projects"].as_object()?.keys().cloned().collect()))
        .unwrap_or_default();
    let recent = tumr_core::paths::CorePaths::resolve()
        .ok()
        .and_then(|p| read_json(&p.root().join("recent-projects.json")));
    names.extend(
        recent
            .iter()
            .flat_map(|(_, v)| v.as_array().into_iter().flatten())
            .filter_map(|r| r["path"].as_str().map(String::from)),
    );
    let mut seen = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|n| n.replace('/', "\\"))
        .filter(|n| !n.starts_with(r"\\") && seen.insert(n.to_lowercase()))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect()
}

/// Another project whose entry starts `tumr` as this client, so its token is still needed.
#[must_use]
pub fn used_by_another_project(
    c: &Client,
    project: &Path,
    local: Option<&Value>,
    folders: &[PathBuf],
) -> Option<PathBuf> {
    let here = crate::agent_local::project_key(project);
    if let Some((key, _)) = local
        .map(crate::agent_local::entries)
        .unwrap_or_default()
        .into_iter()
        .find(|(k, _)| !k.eq_ignore_ascii_case(&here))
    {
        return Some(PathBuf::from(key.replace('/', "\\")));
    }
    let this = project.display().to_string();
    folders
        .iter()
        .filter(|f| !f.display().to_string().eq_ignore_ascii_case(&this))
        .filter_map(|f| c.project_config?.resolve(Some(f)))
        .find(|p| c.configured_in(p))
}

/// [`used_by_another_project`] on this PC.
#[must_use]
pub fn used_elsewhere(c: &Client, project: &Path) -> Option<PathBuf> {
    let local = claude_json().filter(|_| c.local_config().is_some());
    used_by_another_project(
        c,
        project,
        local.as_ref().map(|(_, _, v)| v),
        &known_folders(),
    )
}

// ---- git -----------------------------------------------------------------------------------------

/// `git -C <dir> <args>`: its exit code; `None` without git.
fn git(dir: &Path, args: &[&str]) -> Option<i32> {
    let dir = dir.display().to_string();
    let all: Vec<&str> = ["-C", &dir]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    tumr_env::runner::run(
        Path::new("git"),
        &all,
        &HashMap::new(),
        std::time::Duration::from_secs(5),
    )
    .ok()?
    .code
}

/// Why a file this change writes should not be shared, when git would share it: it is inside the
/// project and holds this PC's path to `tumr.exe`.
#[must_use]
pub fn share_warning(ch: &Change, project: &Path, exe: &str) -> Option<String> {
    let new = ch.new.as_deref()?;
    let rel = ch.path.strip_prefix(project).ok()?;
    if !new.contains(exe) && !new.contains(&exe.replace('\\', "\\\\")) {
        return None;
    }
    let path = ch.path.display().to_string();
    let ignored = git(project, &["check-ignore", "-q", &path]);
    // 0: ignored · 1: git would share it · else: no repository (yet) or no git
    let private_by_name = rel.ends_with("settings.local.json");
    if ignored == Some(0) || (private_by_name && ignored != Some(1)) {
        return None;
    }
    let rel = rel.display().to_string().replace('\\', "/");
    Some(format!(
        "{rel} holds this PC's path to tumr.exe, which works on no other PC and can contain your Windows user name. If the project is shared, add {rel} to .gitignore; everyone connects their own agent"
    ))
}

/// Whether git tracks the file: then a change to it would reach everyone.
fn tracked(path: &Path) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    let path = path.display().to_string();
    git(dir, &["ls-files", "--error-unmatch", &path]) == Some(0)
}

// ---- repair --------------------------------------------------------------------------------------

/// What a repair pass would do: files to change, and files it leaves because git shares them.
#[derive(Debug, Default)]
pub struct Repair {
    pub changes: Vec<Change>,
    pub shared: Vec<PathBuf>,
}

impl Repair {
    fn add(&mut self, path: PathBuf, old: String, new: String) {
        if tracked(&path) {
            self.shared.push(path);
        } else {
            self.changes.push(Change {
                path,
                old: Some(old),
                new: Some(new),
            });
        }
    }
}

fn gone(command: &str) -> bool {
    !Path::new(command).is_file()
}

/// Points Claude Code's entries for single projects at `exe` when the `tumr.exe` they start is
/// gone: the local entries of every project, and in the given folders `.mcp.json` and the hooks in
/// `.claude/settings.local.json`. Only the program path changes. An entry whose program still
/// exists is somebody's choice and stays; a file git shares is only reported.
#[must_use]
pub fn plan(local: Option<(PathBuf, String, Value)>, folders: &[PathBuf], exe: &str) -> Repair {
    let mut out = Repair::default();
    if let Some((path, old, mut v)) = local {
        let mut changed = false;
        for (key, entry) in crate::agent_local::entries(&v) {
            if entry["command"].as_str().is_some_and(gone) {
                v["projects"][&key]["mcpServers"]["tumr"]["command"] = exe.into();
                changed = true;
            }
        }
        if changed {
            let new = crate::agent_setup::pretty(&v);
            out.add(path, old, new);
        }
    }
    let Some(c) = agent_clients::find("claude-code") else {
        return out;
    };
    for folder in folders {
        let mcp = folder.join(".mcp.json");
        if entry_in(c, Scope::Project, &mcp, folder).is_some_and(|(cmd, _)| gone(&cmd)) {
            if let Some((old, mut v)) = read_json(&mcp) {
                v["mcpServers"]["tumr"]["command"] = exe.into();
                let new = crate::agent_setup::pretty(&v);
                out.add(mcp, old, new);
            }
        }
        let hooks = folder.join(".claude").join("settings.local.json");
        if let Some((old, v)) = read_json(&hooks) {
            if crate::agent_hook::programs(&v).iter().any(|p| gone(p)) {
                let shown = hooks.display().to_string();
                if let Ok(new) = crate::agent_hook::hooks_set(c.id, Some(&old), &shown, exe) {
                    out.add(hooks, old, new);
                }
            }
        }
    }
    out
}

/// [`plan`] for this PC.
#[must_use]
pub fn plan_here(exe: &str) -> Repair {
    plan(claude_json(), &known_folders(), exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-repair-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn repair_points_only_entries_whose_program_is_gone_at_the_new_one() {
        let d = temp("stale");
        let live = std::env::current_exe().unwrap().display().to_string();
        let local = json!({ "theme": "dark", "projects": {
            "C:/a": { "mcpServers": { "tumr": { "command": "C:/gone/tumr.exe", "args": ["mcp"], "env": { "X": "1" } } } },
            "C:/b": { "mcpServers": { "tumr": { "command": live }, "other": { "command": "C:/gone/o.exe" } } }
        } });
        let app = d.join("app");
        std::fs::create_dir_all(app.join(".claude")).unwrap();
        let mcp =
            json!({ "mcpServers": { "tumr": { "command": "C:/gone/tumr.exe", "args": ["mcp"] } } });
        std::fs::write(app.join(".mcp.json"), mcp.to_string()).unwrap();
        let hooks =
            crate::agent_hook::hooks_set("claude-code", None, "h", r"C:\gone\tumr.exe").unwrap();
        std::fs::write(app.join(".claude").join("settings.local.json"), hooks).unwrap();
        let file = (d.join(".claude.json"), local.to_string(), local.clone());
        let r = plan(Some(file), std::slice::from_ref(&app), &live);
        assert_eq!(r.changes.len(), 3, "{r:?}");
        assert_eq!(r.shared, Vec::<PathBuf>::new());
        let v: Value = serde_json::from_str(r.changes[0].new.as_deref().unwrap()).unwrap();
        let mut want = local;
        want["projects"]["C:/a"]["mcpServers"]["tumr"]["command"] = live.clone().into();
        assert_eq!(v, want, "arguments, other servers and live entries stay");
        crate::agent_setup::apply(&r.changes, &d).unwrap();
        for ch in &r.changes[1..] {
            let new = ch.new.as_deref().unwrap();
            assert!(!new.contains("gone"), "{new}");
        }
        // nothing left to do once applied
        let (text, v) = read_json(&d.join(".claude.json")).unwrap();
        let again = plan(Some((d.join(".claude.json"), text, v)), &[app], &live);
        assert!(again.changes.is_empty(), "{again:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn git_decides_what_is_warned_about_and_left_alone() {
        let d = temp("git");
        if git(&d, &["init", "-q"]) != Some(0) {
            return; // no git on this PC
        }
        let exe = r"C:\gone\tumr.exe";
        let write = |rel: &str| Change {
            path: d.join(rel),
            old: None,
            new: Some(format!(
                "{{\"command\": \"{}\"}}",
                exe.replace('\\', "\\\\")
            )),
        };
        assert!(share_warning(&write(".mcp.json"), &d, exe).is_some());
        std::fs::write(d.join(".gitignore"), ".mcp.json\n").unwrap();
        assert_eq!(share_warning(&write(".mcp.json"), &d, exe), None);
        let text = Change {
            new: Some("no path".into()),
            ..write("SKILL.md")
        };
        assert_eq!(share_warning(&text, &d, exe), None);
        // a tracked .mcp.json with a stale path is reported, not rewritten
        std::fs::write(d.join(".gitignore"), "").unwrap();
        let mcp = json!({ "mcpServers": { "tumr": { "command": exe, "args": [] } } });
        std::fs::write(d.join(".mcp.json"), mcp.to_string()).unwrap();
        assert_eq!(git(&d, &["add", ".mcp.json"]), Some(0));
        let r = plan(None, std::slice::from_ref(&d), "C:/new/tumr.exe");
        assert!(r.changes.is_empty(), "{r:?}");
        assert_eq!(r.shared, [d.join(".mcp.json")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_token_another_project_uses_is_seen() {
        let d = temp("token");
        let c = agent_clients::find("claude-code").unwrap();
        let here = crate::agent_local::project_key(&d);
        let one = |k: &str| json!({ "projects": { k: { "mcpServers": { "tumr": {} } } } });
        assert_eq!(used_by_another_project(c, &d, Some(&one(&here)), &[]), None);
        assert_eq!(
            used_by_another_project(c, &d, Some(&one("C:/b")), &[]),
            Some(PathBuf::from(r"C:\b"))
        );
        let other = d.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(".mcp.json"), r#"{"mcpServers":{"tumr":{}}}"#).unwrap();
        assert_eq!(
            used_by_another_project(c, &d, None, &[d.clone(), other.clone()]),
            Some(other.join(".mcp.json"))
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
