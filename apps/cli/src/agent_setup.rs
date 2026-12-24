//! Connecting coding agents to the runtime (Phase 6 MCP-004/005, Phase 10 CON-002…004).
//!
//! * `tumr agent setup <client> [--scope local|project|user] [--remove] [--print]`: writes (or removes)
//!   the client's `tumr` MCP server entry and its agent instructions, after showing exactly what
//!   changes and asking. Other servers and settings in those files are kept; a re-run changes
//!   nothing; `--remove` takes out only what setup added and revokes the client's token.
//! * `tumr agent doctor [client] [--fix]`: checks every connection end to end, including a real
//!   MCP handshake with the program the client would start.
//!
//! The clients and their file formats come from [`crate::agent_clients`].

use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tumr_api::methods;

use crate::agent_clients::{self, Client, Format, Place, CLIENTS};
use crate::agent_cmd::{call, ensure_client, find_client, AGENT_SCOPES};
use crate::core_process::CoreTarget;
use crate::fail;
use crate::mcp_cmd::token_path;

// ---- scopes ------------------------------------------------------------------------------------

/// Where the server entry goes: the project's config, the user's (all projects), or, for Claude
/// Code, the user's for this one project (DEC-031).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Project,
    User,
}

impl Scope {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "local" => Ok(Self::Local),
            "project" => Ok(Self::Project),
            "user" => Ok(Self::User),
            other => Err(format!("unknown scope '{other}': local, project or user")),
        }
    }
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Project => "project",
            Self::User => "user",
        }
    }
}

/// The scope a first setup uses when none is given. DEC-031 (owner, 2026-12-19): local for Claude
/// Code, so no path of this PC goes into the project; the others as before scopes existed.
#[must_use]
pub fn default_scope(c: &Client) -> Scope {
    if c.local_config().is_some() {
        return Scope::Local;
    }
    // Antigravity: the App reads only the user file (the workspace file is for its CLI and IDE)
    if c.project_config.is_some() && c.id != "codex" && c.id != "antigravity" {
        Scope::Project
    } else {
        Scope::User
    }
}

/// The scope `setup` works in: the one asked for; else, for Claude Code, the one this project is
/// connected in already, so a re-run updates that entry and never adds a second one (DEC-031).
/// `remove` never picks the all-projects entry by itself.
pub fn setup_scope(
    c: &Client,
    asked: Option<&str>,
    project: &Path,
    remove: bool,
) -> Result<Scope, String> {
    if let Some(s) = asked {
        return Scope::parse(s);
    }
    if c.local_config().is_none() || connected(c, Scope::Local, project).is_some() {
        return Ok(default_scope(c));
    }
    // a shared `.mcp.json` with a colleague's path connects nothing on this PC
    let in_project = config_place(c, Scope::Project)
        .ok()
        .and_then(|p| p.resolve(Some(project)))
        .and_then(|p| entry_in(c, Scope::Project, &p, project))
        .is_some_and(|(command, _)| remove || Path::new(&command).is_file());
    Ok(if in_project {
        Scope::Project
    } else if !remove && user_connected(c) {
        Scope::User
    } else {
        Scope::Local
    })
}

/// The config file that starts `tumr` for this client in exactly this scope.
#[must_use]
pub fn connected(c: &Client, scope: Scope, project: &Path) -> Option<PathBuf> {
    let path = config_place(c, scope).ok()?.resolve(Some(project))?;
    entry_in(c, scope, &path, project).map(|_| path)
}

fn config_place(c: &Client, scope: Scope) -> Result<Place, String> {
    match scope {
        Scope::Local => c.local_config(),
        Scope::Project => c.project_config,
        Scope::User => c.user_config,
    }
    .ok_or_else(|| format!("{} has no {}-scope configuration", c.name, scope.word()))
}

/// Where the agent instructions go for this client and scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstrTarget {
    /// A file that belongs to the runtime (created and removed whole).
    Own(Place),
    /// A marked section of a shared `AGENTS.md`.
    Section(Place),
}

fn instructions_target(c: &Client, scope: Scope) -> Option<InstrTarget> {
    match (c.id, scope) {
        ("claude-code", Scope::Local | Scope::Project) => Some(InstrTarget::Own(Place::Project(
            ".claude/skills/tumr-runtime/SKILL.md",
        ))),
        ("claude-code", Scope::User) => Some(InstrTarget::Own(Place::ClaudeHome(
            "skills/tumr-runtime/SKILL.md",
        ))),
        ("codex", _) => Some(InstrTarget::Section(Place::Project("AGENTS.md"))),
        ("cursor", Scope::Project) => Some(InstrTarget::Own(Place::Project(
            ".cursor/rules/tumr-runtime.mdc",
        ))),
        ("vscode", Scope::Project) => Some(InstrTarget::Own(Place::Project(
            ".github/instructions/tumr-runtime.instructions.md",
        ))),
        ("antigravity", Scope::Project) => Some(InstrTarget::Own(Place::Project(
            ".agents/rules/tumr-runtime.md",
        ))),
        ("antigravity", Scope::User) => Some(InstrTarget::Own(Place::Home(
            ".gemini/config/rules/tumr-runtime.md",
        ))),
        // Claude Desktop, and Grok Build / VS Code at user scope, have no instructions file:
        // the agent gets the MCP `instructions` sent at start-up.
        _ => None,
    }
}

/// Where the stop hook (HOOK-001) goes for this client and scope. Claude Code's project hook
/// (project and local scope) goes to `settings.local.json`: it holds this PC's `tumr.exe` path,
/// and that file is for personal settings; setup warns when git would share it.
fn hook_place(c: &Client, scope: Scope) -> Option<Place> {
    match (c.id, scope) {
        ("claude-code", Scope::Local | Scope::Project) => {
            Some(Place::Project(".claude/settings.local.json"))
        }
        ("claude-code", Scope::User) => Some(Place::ClaudeHome("settings.json")),
        ("codex", Scope::Project) => Some(Place::Project(".codex/hooks.json")),
        ("codex", Scope::User) => Some(Place::CodexHome("hooks.json")),
        ("cursor", Scope::Project) => Some(Place::Project(".cursor/hooks.json")),
        ("cursor", Scope::User) => Some(Place::Home(".cursor/hooks.json")),
        ("antigravity", Scope::Project) => Some(Place::Project(".agents/hooks.json")),
        ("antigravity", Scope::User) => Some(Place::Home(".gemini/config/hooks.json")),
        // PLUG-005: GitHub Copilot's agent hooks (workspace `.github/hooks/*.json`, user
        // `~/.copilot/hooks/*.json`)
        ("vscode", Scope::Project) => Some(Place::Project(".github/hooks/tumr.json")),
        ("vscode", Scope::User) => Some(Place::Home(".copilot/hooks/tumr.json")),
        _ => None,
    }
}

const SKILL_DESCRIPTION: &str = "Run and check the user's Android app (Kotlin/Java, Flutter, React Native/Expo) or web app (in the device's Chrome) on the Toolchain Universal Mobile Runtime emulator through the `tumr` MCP tools: status after edits, problems with file:line, screenshots, taps, reloads.";

/// The instructions file content for a client (CON-003).
fn instructions_text(c: &Client) -> String {
    let body = tumr_mcp::instructions::skill_markdown(false);
    match c.id {
        "claude-code" => tumr_mcp::instructions::skill_markdown(true),
        // Grok Build project rule: .mdc with front matter; always loaded
        "cursor" => {
            format!("---\ndescription: {SKILL_DESCRIPTION}\nalwaysApply: true\n---\n\n{body}")
        }
        // Antigravity rule: skipped without front matter that names a trigger
        "antigravity" => {
            format!("---\ntrigger: always_on\ndescription: {SKILL_DESCRIPTION}\n---\n\n{body}")
        }
        // VS Code instructions file: applies to every file in the workspace
        "vscode" => format!(
            "---\nname: tumr-runtime\ndescription: {SKILL_DESCRIPTION}\napplyTo: '**'\n---\n\n{body}"
        ),
        _ => body,
    }
}

// ---- file edits ----------------------------------------------------------------------------------

/// A planned file change. `new: None` deletes the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// Lines that differ between `old` and `new` (common start and end left out), `-` / `+`.
#[must_use]
pub fn diff(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let removed = a[pre..a.len() - suf].iter().map(|l| format!("- {l}\n"));
    let added = b[pre..b.len() - suf].iter().map(|l| format!("+ {l}\n"));
    removed.chain(added).collect()
}

fn parse_json(old: Option<&str>, path: &str) -> Result<Value, String> {
    let v: Value = match old {
        Some(t) if !t.trim().is_empty() => {
            // Claude Desktop and VS Code files may start with a BOM
            serde_json::from_str(t.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{path} is not valid JSON ({e}); fix it first"))?
        }
        _ => json!({}),
    };
    if v.is_object() {
        Ok(v)
    } else {
        Err(format!("{path} is not a JSON object"))
    }
}

#[must_use]
pub fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}

/// The JSON config with `<key>.tumr` set to `entry`; everything else kept in its order.
pub fn json_set(old: Option<&str>, path: &str, key: &str, entry: &Value) -> Result<String, String> {
    let mut v = parse_json(old, path)?;
    if !v[key].is_object() {
        v[key] = json!({});
    }
    v[key]["tumr"] = entry.clone();
    Ok(pretty(&v))
}

/// The JSON config without `<key>.tumr`; `None` when nothing else is left (the file was ours).
pub fn json_remove(old: &str, path: &str, key: &str) -> Result<Option<String>, String> {
    let mut v = parse_json(Some(old), path)?;
    let Some(servers) = v.get_mut(key).and_then(Value::as_object_mut) else {
        return Ok(Some(old.to_string()));
    };
    servers.shift_remove("tumr");
    if servers.is_empty() {
        if let Some(o) = v.as_object_mut() {
            o.shift_remove(key);
        }
    }
    Ok(if v.as_object().is_some_and(Map::is_empty) {
        None
    } else {
        Some(pretty(&v))
    })
}

/// Codex `config.toml` with the `[mcp_servers.tumr]` table set (the rest kept as it is).
#[must_use]
pub fn codex_toml(old: Option<&str>, exe: &str, client: &str) -> String {
    let table = format!(
        "[mcp_servers.tumr]\ncommand = '{exe}'\nargs = [\"mcp\", \"--client\", \"{client}\"]\nstartup_timeout_sec = 30\ntool_timeout_sec = 600\n"
    );
    let old = old.unwrap_or("");
    match codex_table_range(old) {
        Some((start, end, lines)) => {
            let mut out: Vec<String> = lines[..start].iter().map(ToString::to_string).collect();
            out.extend(table.lines().map(String::from));
            if end < lines.len() {
                out.push(String::new());
            }
            out.extend(lines[end..].iter().map(ToString::to_string));
            out.join("\n") + "\n"
        }
        None if old.trim().is_empty() => table,
        None => format!("{}\n\n{table}", old.trim_end()),
    }
}

/// Codex `config.toml` without the `[mcp_servers.tumr]` table; `None` when nothing else is left.
#[must_use]
pub fn codex_toml_remove(old: &str) -> Option<String> {
    let Some((start, end, lines)) = codex_table_range(old) else {
        return Some(old.to_string());
    };
    let mut kept: Vec<&str> = lines[..start].to_vec();
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    let rest = &lines[end..];
    if !kept.is_empty() && !rest.is_empty() {
        kept.push("");
    }
    kept.extend_from_slice(rest);
    let text = kept.join("\n");
    if text.trim().is_empty() {
        None
    } else {
        Some(text.trim_end().to_string() + "\n")
    }
}

/// Start and end line of the `[mcp_servers.tumr]` table, and the lines.
fn codex_table_range(text: &str) -> Option<(usize, usize, Vec<&str>)> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.trim() == "[mcp_servers.tumr]")?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |j| start + 1 + j);
    Some((start, end, lines))
}

const BEGIN: &str =
    "<!-- tumr:begin (written by `tumr agent setup`; replaced on the next setup) -->";
const END: &str = "<!-- tumr:end -->";

/// `AGENTS.md` with the runtime section set (marked; the rest kept).
#[must_use]
pub fn agents_md(old: Option<&str>) -> String {
    let section = format!(
        "{BEGIN}\n{}{END}\n",
        tumr_mcp::instructions::skill_markdown(false)
    );
    let old = old.unwrap_or("");
    match (old.find(BEGIN), old.find(END)) {
        (Some(a), Some(b)) if b > a => format!(
            "{}{section}{}",
            &old[..a],
            old[b + END.len()..].trim_start_matches('\n')
        ),
        _ if old.trim().is_empty() => section,
        _ => format!("{}\n\n{section}", old.trim_end()),
    }
}

/// `AGENTS.md` without the runtime section; `None` when nothing else is left.
#[must_use]
pub fn agents_md_remove(old: &str) -> Option<String> {
    match (old.find(BEGIN), old.find(END)) {
        (Some(a), Some(b)) if b > a => {
            let before = old[..a].trim_end();
            let after = old[b + END.len()..].trim_start_matches('\n');
            let text = match (before.is_empty(), after.trim().is_empty()) {
                (true, true) => String::new(),
                (true, false) => after.to_string(),
                (false, true) => format!("{before}\n"),
                (false, false) => format!("{before}\n\n{after}"),
            };
            (!text.trim().is_empty()).then_some(text)
        }
        _ => Some(old.to_string()),
    }
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn resolve(place: Place, project: &Path) -> Result<PathBuf, String> {
    place
        .resolve(Some(project))
        .ok_or_else(|| "cannot find the home or AppData folder".into())
}

/// `~/.claude.json` with this project's `tumr` entry set or taken out; text that needs no change
/// comes back as it is, since the file belongs to Claude Code.
fn local_text(
    old: Option<&str>,
    shown: &str,
    project: &Path,
    entry: &Value,
    remove: bool,
) -> Result<Option<String>, String> {
    let mut v = parse_json(old, shown)?;
    let change = if remove {
        crate::agent_local::remove(&mut v, project)
    } else {
        let before = v.clone();
        crate::agent_local::set(&mut v, project, entry);
        before != v
    };
    if !change {
        return Ok(old.map(String::from));
    }
    Ok((!v.as_object().is_some_and(Map::is_empty)).then(|| pretty(&v)))
}

/// Everything `setup` (or `setup --remove`) would change for one client and scope.
pub fn plan(
    c: &Client,
    scope: Scope,
    project: &Path,
    exe: &str,
    remove: bool,
) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    let path = resolve(config_place(c, scope)?, project)?;
    let shown = path.display().to_string();
    let old = read(&path);
    let new = match (c.format, remove) {
        (Format::Json { .. }, _) if scope == Scope::Local => local_text(
            old.as_deref(),
            &shown,
            project,
            &c.server_entry(exe),
            remove,
        )?,
        (Format::Json { key, .. }, false) => {
            Some(json_set(old.as_deref(), &shown, key, &c.server_entry(exe))?)
        }
        (Format::Json { key, .. }, true) => match &old {
            // #55: Antigravity creates its user file (empty) when it is installed; leave it
            // there, empty, instead of deleting it when only our entry was in it
            Some(o) if c.id == "antigravity" && scope == Scope::User => {
                Some(json_remove(o, &shown, key)?.unwrap_or_default())
            }
            Some(o) => json_remove(o, &shown, key)?,
            None => None,
        },
        (Format::CodexToml, false) => Some(codex_toml(old.as_deref(), exe, c.id)),
        (Format::CodexToml, true) => old.as_deref().and_then(codex_toml_remove),
    };
    out.push(Change { path, old, new });
    // Claude Code's local and project entries share the skill and the hook in the project: they
    // stay until the last of the two is removed
    let sibling = match scope {
        Scope::Local => Some(Scope::Project),
        Scope::Project => Some(Scope::Local),
        Scope::User => None,
    };
    if remove && sibling.is_some_and(|s| connected(c, s, project).is_some()) {
        out.retain(|ch| ch.old != ch.new);
        return Ok(out);
    }

    match instructions_target(c, scope) {
        Some(InstrTarget::Own(place)) => {
            let path = resolve(place, project)?;
            let old = read(&path);
            let new = (!remove).then(|| instructions_text(c));
            out.push(Change { path, old, new });
        }
        Some(InstrTarget::Section(place)) => {
            let path = resolve(place, project)?;
            let old = read(&path);
            let new = if remove {
                old.as_deref().and_then(agents_md_remove)
            } else {
                Some(agents_md(old.as_deref()))
            };
            out.push(Change { path, old, new });
        }
        None => {}
    }

    if let Some(place) = hook_place(c, scope) {
        let path = resolve(place, project)?;
        let shown = path.display().to_string();
        let old = read(&path);
        let new = if remove {
            match &old {
                Some(o) => crate::agent_hook::hooks_remove(c.id, o, &shown)?,
                None => None,
            }
        } else {
            Some(crate::agent_hook::hooks_set(
                c.id,
                old.as_deref(),
                &shown,
                exe,
            )?)
        };
        out.push(Change { path, old, new });
    }
    // nothing to do: same text, or deleting a file that is not there
    out.retain(|ch| ch.old != ch.new);
    Ok(out)
}

/// CRT-D5: copies every existing file the changes would alter or delete into a new folder
/// `<root>\backups\agent-config\<unix time>-<pid>\` (`1-mcp.json`, `2-.claude.json`, …) with an
/// `index.txt` that names each original. Returns the folder, or `None` when no existing file
/// changes. Nothing is changed when a copy fails.
pub fn backup_to(changes: &[Change], root: &Path) -> Result<Option<PathBuf>, String> {
    let existing: Vec<&Change> = changes.iter().filter(|c| c.old.is_some()).collect();
    if existing.is_empty() {
        return Ok(None);
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // `repoint` backs up once per agent, several times in one second: each gets its own folder
    let base = root.join("backups").join("agent-config");
    let name = format!("{stamp}-{}", std::process::id());
    let dir = (1..1000)
        .map(|n| match n {
            1 => base.join(&name),
            n => base.join(format!("{name}-{n}")),
        })
        .find(|d| !d.exists())
        .unwrap_or_else(|| base.join(&name));
    std::fs::create_dir_all(&dir).map_err(|e| format!("backup {}: {e}", dir.display()))?;
    let mut index = String::new();
    for (i, c) in existing.iter().enumerate() {
        let name = c
            .path
            .file_name()
            .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
        let copy = dir.join(format!("{}-{name}", i + 1));
        std::fs::copy(&c.path, &copy).map_err(|e| {
            format!(
                "cannot back up {} (nothing was changed): {e}",
                c.path.display()
            )
        })?;
        let _ = writeln!(
            index,
            "{} <- {}",
            copy.file_name().unwrap_or_default().to_string_lossy(),
            c.path.display()
        );
    }
    std::fs::write(dir.join("index.txt"), index)
        .map_err(|e| format!("backup {}: {e}", dir.display()))?;
    Ok(Some(dir))
}

/// [`apply`] after backing up every existing file it changes into TUMR's data folder
/// (CRT-D5: a backup before any change).
pub fn apply_backed(changes: &[Change], project: &Path) -> Result<(), String> {
    if let Ok(paths) = tumr_core::paths::CorePaths::resolve() {
        if let Some(dir) = backup_to(changes, paths.root())? {
            println!("  (backed up the files it changes to {})", dir.display());
        }
    }
    apply(changes, project)
}

/// CRT-D5: the project half of "user scope once, plus project instructions": only the agent's
/// project instructions file (no project MCP entry, so the `tumr` server is not listed twice,
/// and no project hook, which would run next to the user one). Empty when the agent has no
/// project instructions or they are up to date.
pub fn project_instructions_plan(c: &Client, project: &Path) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    match instructions_target(c, Scope::Project) {
        Some(InstrTarget::Own(place)) => {
            let path = resolve(place, project)?;
            let old = read(&path);
            out.push(Change {
                path,
                old,
                new: Some(instructions_text(c)),
            });
        }
        Some(InstrTarget::Section(place)) => {
            let path = resolve(place, project)?;
            let old = read(&path);
            let new = Some(agents_md(old.as_deref()));
            out.push(Change { path, old, new });
        }
        None => {}
    }
    out.retain(|ch| ch.old != ch.new);
    Ok(out)
}

/// CRT-D5, for a new project: the user-scope entry (with its instructions and hook) only when
/// no user config starts `tumr` yet, plus the project's instructions. One change per file.
/// DEC-031: for Claude Code the entry is local; all projects only when the user chose that.
pub fn new_project_plan(c: &Client, project: &Path, exe: &str) -> Result<Vec<Change>, String> {
    let scope = if c.local_config().is_some() {
        Scope::Local
    } else {
        Scope::User
    };
    let mut changes = if user_connected(c) {
        Vec::new()
    } else {
        plan(c, scope, project, exe, false)?
    };
    for ch in project_instructions_plan(c, project)? {
        if !changes.iter().any(|x| x.path == ch.path) {
            changes.push(ch);
        }
    }
    Ok(changes)
}

/// `tumr agent connect <client> --project <folder> [--yes] --json`: [`new_project_plan`] for
/// the desktop's Create Project wizard (the CLI wizard uses the same plan). Without `--yes` it
/// only lists the changes; with it, creates the agent client if needed, backs up and writes.
pub async fn connect(
    target: &CoreTarget,
    agent: &str,
    project: Option<PathBuf>,
    yes: bool,
) -> ExitCode {
    let Some(c) = agent_clients::find(agent) else {
        return fail(&format!(
            "unknown agent '{agent}'; known: {}",
            agent_clients::ids(false)
        ));
    };
    let result = async {
        let exe = current_exe()?;
        let project = project_dir(project)?;
        let changes = new_project_plan(c, &project, &exe)?;
        let connected_before = user_connected(c);
        let has_token = token_path(target, c.id).is_file();
        let listed: Vec<Value> = changes
            .iter()
            .map(|ch| {
                let action = match (&ch.old, &ch.new) {
                    (None, _) => "create",
                    (Some(_), Some(_)) => "change",
                    (Some(_), None) => "delete",
                };
                json!({
                    "path": ch.path.display().to_string(),
                    "action": action,
                    "diff": diff(ch.old.as_deref().unwrap_or(""), ch.new.as_deref().unwrap_or("")),
                })
            })
            .collect();
        let up_to_date = changes.is_empty() && has_token;
        let mut backup = None;
        if yes && !up_to_date {
            ensure_client(target, c.id, &AGENT_SCOPES.map(String::from)).await?;
            if let Ok(paths) = tumr_core::paths::CorePaths::resolve() {
                backup = backup_to(&changes, paths.root())?;
            }
            // read again: the files may have changed since
            apply(&new_project_plan(c, &project, &exe)?, &project)?;
        }
        Ok::<Value, String>(json!({
            "client": c.id,
            "name": c.name,
            "project": project.display().to_string(),
            "user_connected_before": connected_before,
            "scope": if c.local_config().is_some() { "local" } else { "user" },
            "client_exists": has_token,
            "changes": listed,
            "up_to_date": up_to_date,
            "applied": yes && !up_to_date,
            "backup": backup.map(|b| b.display().to_string()),
        }))
    }
    .await;
    match result {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// Does the client's user-scope config already start the runtime?
#[must_use]
pub fn user_connected(c: &Client) -> bool {
    c.user_config
        .and_then(|p| p.resolve(None))
        .is_some_and(|p| c.configured_in(&p))
}

/// Writes a file in one step, so a program that reads it at the same moment (Claude Code reads
/// `~/.claude.json` all the time) never sees half of it.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    // a linked settings file stays a link: its target is replaced
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tumr-{}", std::process::id()));
    let temp = path.with_file_name(name);
    std::fs::write(&temp, text)?;
    if std::fs::rename(&temp, &path).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&temp);
    std::fs::write(&path, text) // another program holds the file open
}

/// Writes the changes. Deleting a file inside `project` also removes the folders that are left
/// empty, up to the project folder (setup created them); outside the project only our own
/// `tumr-runtime` folder is removed.
pub fn apply(changes: &[Change], project: &Path) -> Result<(), String> {
    for c in changes {
        if let Some(text) = &c.new {
            if let Some(dir) = c.path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            write_whole(&c.path, text).map_err(|e| format!("{}: {e}", c.path.display()))?;
        } else {
            std::fs::remove_file(&c.path).map_err(|e| format!("{}: {e}", c.path.display()))?;
            let mut dir = c.path.parent();
            while let Some(d) = dir {
                let ours = (d.starts_with(project) && d != project)
                    || d.file_name().is_some_and(|n| n == "tumr-runtime");
                let empty = std::fs::read_dir(d).is_ok_and(|mut rd| rd.next().is_none());
                if !ours || !empty || std::fs::remove_dir(d).is_err() {
                    break;
                }
                dir = d.parent();
            }
        }
    }
    Ok(())
}

pub fn show(changes: &[Change]) {
    for c in changes {
        let verb = match (&c.old, &c.new) {
            (None, _) => "create",
            (Some(_), Some(_)) => "change",
            (Some(_), None) => "delete",
        };
        println!("\n{verb} {}", c.path.display());
        print!(
            "{}",
            diff(
                c.old.as_deref().unwrap_or(""),
                c.new.as_deref().unwrap_or("")
            )
        );
    }
}

fn ask(question: &str) -> bool {
    print!("\n{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes")
}

/// The `tumr.exe` agent entries and hooks run. From an app package (the Microsoft Store's
/// MSIX), that is the App Execution Alias, whose path stays the same across updates (STORE-003);
/// the package's own folder (`…\WindowsApps\<name>_<version>_…\`) changes with each version.
///
/// # Errors
/// Windows cannot tell where `tumr.exe` is.
pub fn current_exe() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate tumr.exe: {e}"))?;
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    Ok(stable_exe(&exe, local.as_deref(), std::path::Path::is_file)
        .display()
        .to_string())
}

/// STORE-003: the alias `%LOCALAPPDATA%\Microsoft\WindowsApps\tumr.exe` for a `tumr.exe` inside an
/// installed package, when that alias exists; else `exe` unchanged.
fn stable_exe(
    exe: &std::path::Path,
    local_app_data: Option<&std::path::Path>,
    exists: impl Fn(&std::path::Path) -> bool,
) -> PathBuf {
    let packaged = tumr_platform::package::in_package(exe);
    let alias = local_app_data.map(|l| l.join("Microsoft").join("WindowsApps").join("tumr.exe"));
    match alias {
        Some(a) if packaged && exists(&a) => a,
        _ => exe.to_path_buf(),
    }
}

fn project_dir(project: Option<PathBuf>) -> Result<PathBuf, String> {
    let p = PathBuf::from(crate::session_cmd::absolute(
        &project.unwrap_or_else(|| PathBuf::from(".")),
    ));
    if p.is_dir() {
        Ok(p)
    } else {
        Err(format!("{} is not a folder", p.display()))
    }
}

/// The options of `tumr agent setup` (one field per command-line flag).
#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct SetupOptions {
    pub project: Option<PathBuf>,
    pub scope: Option<String>,
    pub yes: bool,
    pub dry_run: bool,
    pub remove: bool,
    pub print: bool,
    /// Machine-readable result (the desktop app): never asks; applies only with `yes`.
    pub json: bool,
    /// P-02: only the stop hook (with the agent's own plugin providing the MCP server).
    pub hook_only: bool,
    /// P-03: Antigravity only: install (or with `remove`, remove) the plugin itself.
    pub plugin: bool,
}

/// `tumr agent setup <client> …`
#[allow(clippy::too_many_lines)]
pub async fn setup(target: &CoreTarget, agent: &str, o: SetupOptions) -> ExitCode {
    if o.plugin {
        if agent != "antigravity" {
            return fail("--plugin is for antigravity (the other agents install their plugin from their marketplace)");
        }
        return crate::agy_plugin::run(o.remove, o.yes, o.dry_run, ask);
    }
    let Some(c) = agent_clients::find(agent) else {
        return fail(&format!(
            "unknown agent '{agent}'; known: {}. Any other MCP client: `tumr agent add <name>`, then a stdio server `tumr.exe mcp --client <name>`",
            agent_clients::ids(false)
        ));
    };
    let exe = match current_exe() {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    if o.print {
        print_entry(c, &exe);
        return ExitCode::SUCCESS;
    }
    let project = match project_dir(o.project) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let scope = match setup_scope(c, o.scope.as_deref(), &project, o.remove) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    // P-02: with the agent's plugin installed, its MCP server stays the one in use (a setup
    // entry of the same name would hide it); only the stop hook is written
    let hook = hook_place(c, scope).and_then(|p| resolve(p, &project).ok());
    if o.hook_only && hook.is_none() {
        return fail(&format!("{} has no stop hook", c.name));
    }
    // made again right before writing: the agent may change its file while the question waits
    let make = || {
        plan(c, scope, &project, &exe, o.remove).map(|mut ch| {
            if o.hook_only {
                ch.retain(|x| Some(&x.path) == hook.as_ref());
            }
            ch
        })
    };
    let changes = match make() {
        Ok(ch) => ch,
        Err(e) => return fail(&e),
    };
    if o.json {
        return match setup_json(
            target,
            c,
            scope,
            &project,
            &make,
            &exe,
            o.remove,
            o.yes && !o.dry_run,
        )
        .await
        {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        };
    }
    if o.remove {
        return remove(target, c, &project, scope, &make, o.yes, o.dry_run).await;
    }

    let has_client = token_path(target, c.id).is_file();
    println!(
        "Connecting {} to Toolchain Universal Mobile Runtime ({} scope):",
        c.name,
        scope.word()
    );
    if !has_client {
        println!(
            "  • create agent client '{}' (scopes: {}; new project folders and device switches ask you first)",
            c.id,
            AGENT_SCOPES.join(", ")
        );
    }
    if changes.is_empty() {
        println!("  • its files are already up to date");
    }
    show(&changes);
    let mut notes: Vec<String> = changes
        .iter()
        .filter_map(|ch| crate::agent_repair::share_warning(ch, &project, &exe))
        .collect();
    notes.extend(other_scope_note(c, scope, &project));
    for n in &notes {
        println!("\nNote: {n}.");
    }
    if o.dry_run {
        println!("\n(dry run: nothing written)");
        return ExitCode::SUCCESS;
    }
    if !has_client || !changes.is_empty() {
        if !o.yes && !ask("Apply?") {
            println!("Nothing changed.");
            return ExitCode::SUCCESS;
        }
        if let Err(e) = ensure_client(target, c.id, &AGENT_SCOPES.map(String::from)).await {
            return fail(&e);
        }
        if let Err(e) = make().and_then(|ch| apply_backed(&ch, &project)) {
            return fail(&e);
        }
    }
    println!("\nDone. {}", next_step(c, scope, &project));
    println!(
        "Check the connection any time: tumr agent doctor {}",
        c.argument()
    );
    ExitCode::SUCCESS
}

/// Live test 2026-11-19: disconnecting Codex from one project revoked its token and broke its
/// connection for all projects. The token stays while another scope here, or another project,
/// still starts the runtime as this client. Returns that file or project.
fn still_connected(c: &Client, scope: Scope, project: &Path) -> Option<PathBuf> {
    other_scope(c, scope, project)
        .map(|(_, p)| p)
        .or_else(|| crate::agent_repair::used_elsewhere(c, project))
}

/// Another scope that starts `tumr` in this project, the winning one first (Claude Code: local
/// beats project beats user).
fn other_scope(c: &Client, scope: Scope, project: &Path) -> Option<(Scope, PathBuf)> {
    BY_PRECEDENCE
        .into_iter()
        .filter(|s| *s != scope)
        .find_map(|s| Some((s, connected(c, s, project)?)))
}

const BY_PRECEDENCE: [Scope; 3] = [Scope::Local, Scope::Project, Scope::User];

/// DEC-031: an entry in another scope is never moved or removed by itself; setup says which one
/// the agent uses and how to take the other out.
fn other_scope_note(c: &Client, scope: Scope, project: &Path) -> Option<String> {
    c.local_config()?;
    let (other, path) = other_scope(c, scope, project)?;
    let (used, unused) =
        if BY_PRECEDENCE.iter().find(|s| **s == scope || **s == other) == Some(&other) {
            (other, scope)
        } else {
            (scope, other)
        };
    Some(format!(
        "{} is also connected in the {} scope ({}); here it uses the {} entry. To take the {} one out: tumr agent setup {} --remove --scope {}",
        c.name,
        other.word(),
        path.display(),
        used.word(),
        unused.word(),
        c.argument(),
        unused.word()
    ))
}

/// `--json`: the plan (and, with `apply`, the result) for the desktop app's agent page.
#[allow(clippy::too_many_arguments)]
async fn setup_json(
    target: &CoreTarget,
    c: &Client,
    scope: Scope,
    project: &Path,
    make: &dyn Fn() -> Result<Vec<Change>, String>,
    exe: &str,
    remove: bool,
    apply_now: bool,
) -> Result<Value, String> {
    let client_exists = token_path(target, c.id).is_file();
    let changes = make()?;
    let note = (!remove)
        .then(|| other_scope_note(c, scope, project))
        .flatten();
    let listed: Vec<Value> = changes
        .iter()
        .map(|ch| {
            let action = match (&ch.old, &ch.new) {
                (None, _) => "create",
                (Some(_), Some(_)) => "change",
                (Some(_), None) => "delete",
            };
            json!({
                "path": ch.path.display().to_string(),
                "action": action,
                "diff": diff(ch.old.as_deref().unwrap_or(""), ch.new.as_deref().unwrap_or("")),
                "warning": crate::agent_repair::share_warning(ch, project, exe),
            })
        })
        .collect();
    if apply_now {
        if remove {
            apply_backed(&changes, project)?;
            let keep = still_connected(c, scope, project).is_some();
            if keep {
                // the other scope still uses this client's token
            } else if let Ok(Some(client)) = find_client(target, c.id).await {
                call(
                    target,
                    methods::AUTH_CLIENT_REVOKE,
                    json!({ "id": client["id"] }),
                )
                .await?;
            }
            if !keep {
                let _ = std::fs::remove_file(token_path(target, c.id));
                let _ = std::fs::write(crate::mcp_cmd::off_path(target, c.id), b"disconnected\n");
            }
        } else {
            ensure_client(target, c.id, &AGENT_SCOPES.map(String::from)).await?;
            apply_backed(&make()?, project)?;
        }
    }
    Ok(json!({
        "client": c.id,
        "name": c.name,
        "scope": scope.word(),
        "project": project.display().to_string(),
        "remove": remove,
        "client_exists": client_exists,
        "changes": listed,
        "applied": apply_now,
        "note": note,
        "next_step": if remove {
            format!("{} is disconnected; restart it if it is open.", c.name)
        } else {
            next_step(c, scope, project)
        },
    }))
}

// ---- install links (CON-006) ---------------------------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Percent-encodes everything except unreserved URL characters.
fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A one-click install link for clients that have one. It carries this PC's `tumr.exe` path, so
/// it is made on the PC (CLI or desktop app), never on the website (DEC-055).
pub fn install_link(c: &Client, exe: &str) -> Option<String> {
    link_with(c, c.server_entry(exe))
}

/// The client's install link for a server entry.
fn link_with(c: &Client, entry: Value) -> Option<String> {
    match c.id {
        // https://cursor.com/docs/mcp/install-links: base64 of the server config, then URL-encoded
        "cursor" => Some(format!(
            "cursor://anysphere.cursor-deeplink/mcp/install?name=tumr&config={}",
            url_encode(&base64(entry.to_string().as_bytes()))
        )),
        // https://code.visualstudio.com/api/extension-guides/ai/mcp: URL-encoded JSON with a name
        "vscode" => {
            let mut v = entry;
            v["name"] = json!("tumr");
            Some(format!("vscode:mcp/install?{}", url_encode(&v.to_string())))
        }
        _ => None,
    }
}

/// `tumr agent link <cursor|vscode> [--json]`: creates the agent client if needed and prints the
/// install link; opening it lets the client add the `tumr` server itself (it asks first).
pub async fn link(target: &CoreTarget, agent: &str, json_out: bool) -> ExitCode {
    let Some(c) = agent_clients::find(agent) else {
        return fail(&format!(
            "unknown agent '{agent}'; known: {}",
            agent_clients::ids(false)
        ));
    };
    let exe = match current_exe() {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    let Some(url) = install_link(c, &exe) else {
        return fail(&format!(
            "{} has no install link; use `tumr agent setup {}`",
            c.name,
            c.argument()
        ));
    };
    if let Err(e) = ensure_client(target, c.id, &AGENT_SCOPES.map(String::from)).await {
        return fail(&e);
    }
    if json_out {
        println!("{}", json!({ "client": c.id, "link": url }));
    } else {
        println!("Install link for {} (open it on this PC; {} shows the server and asks before adding it):\n\n{url}\n", c.name, c.name);
        println!("The link only adds the MCP server. For the agent instructions as well, use: tumr agent setup {}", c.argument());
    }
    ExitCode::SUCCESS
}

fn next_step(c: &Client, scope: Scope, project: &Path) -> String {
    let p = project.display();
    match (c.id, scope) {
        ("claude-code", Scope::Project) => format!("Start Claude Code in {p} and approve the project MCP server `tumr` when it asks (`/mcp` shows it)."),
        ("claude-code", Scope::Local) => format!("Start Claude Code in {p}; `/mcp` lists the `tumr` server."),
        ("claude-code", Scope::User) => "Start Claude Code in any project; `/mcp` lists the `tumr` server.".into(),
        ("codex", _) => format!("Start Codex in {p}; `/mcp` lists the `tumr` server."),
        ("cursor", _) => "Open Customize → MCP in Grok Build and make sure `tumr` is switched on (it may ask to enable a new server).".into(),
        // live test 2026-11-19: a running Claude Desktop rewrote this file minutes later and dropped `tumr`
        ("claude-desktop", _) => "Quit Claude Desktop completely now (also from the tray) and start it again; the `tumr` tools appear under the tools menu. If it was running while you connected, it may have written its settings back without `tumr`: check with `tumr agent doctor claude-desktop` after the restart and connect again while it is closed.".into(),
        ("vscode", _) => "In VS Code, open the Chat view in agent mode; start the `tumr` server when VS Code offers it (MCP: List Servers).".into(),
        ("antigravity", _) => "In Antigravity, open Customizations → MCP Servers (App) or … → MCP Servers → Manage MCP Servers (IDE) and refresh or restart `tumr`; a new conversation picks up the rule and the stop hook.".into(),
        _ => String::new(),
    }
}

async fn remove(
    target: &CoreTarget,
    c: &Client,
    project: &Path,
    scope: Scope,
    make: &dyn Fn() -> Result<Vec<Change>, String>,
    yes: bool,
    dry_run: bool,
) -> ExitCode {
    let changes = match make() {
        Ok(ch) => ch,
        Err(e) => return fail(&e),
    };
    let keep = still_connected(c, scope, project);
    let has_client = keep.is_none()
        && (matches!(find_client(target, c.id).await, Ok(Some(_)))
            || token_path(target, c.id).is_file());
    println!(
        "Disconnecting {} from Toolchain Universal Mobile Runtime ({} scope):",
        c.name,
        scope.word()
    );
    if changes.is_empty() {
        println!("  • nothing of the runtime is in its files");
    }
    if has_client {
        println!(
            "  • remove agent client '{}' (its token stops working)",
            c.id
        );
    } else if let Some(p) = &keep {
        println!(
            "  • keep agent client '{}': {} still uses it",
            c.id,
            p.display()
        );
    }
    show(&changes);
    if dry_run {
        println!("\n(dry run: nothing changed)");
        return ExitCode::SUCCESS;
    }
    if changes.is_empty() && !has_client {
        return ExitCode::SUCCESS;
    }
    if !yes && !ask("Remove?") {
        println!("Nothing changed.");
        return ExitCode::SUCCESS;
    }
    if let Err(e) = make().and_then(|ch| apply_backed(&ch, project)) {
        return fail(&e);
    }
    if has_client {
        if let Ok(Some(client)) = find_client(target, c.id).await {
            if let Err(e) = call(
                target,
                methods::AUTH_CLIENT_REVOKE,
                json!({ "id": client["id"] }),
            )
            .await
            {
                return fail(&e);
            }
        }
        let _ = std::fs::remove_file(token_path(target, c.id));
        let _ = std::fs::write(crate::mcp_cmd::off_path(target, c.id), b"disconnected\n");
    }
    let what = if let Some(p) = &keep {
        format!(
            "{} is disconnected here; its connection in {} stays",
            c.name,
            p.display()
        )
    } else {
        format!("{} is disconnected", c.name)
    };
    println!("\nDone. {what}; restart it if it is open.");
    ExitCode::SUCCESS
}

/// `--print`: the entry to add by hand, for clients set up some other way.
fn print_entry(c: &Client, exe: &str) {
    println!(
        "MCP server entry for {} (stdio, no secret in it):\n",
        c.name
    );
    match c.format {
        Format::Json { key, .. } => println!(
            "{}",
            serde_json::to_string_pretty(&json!({ key: { "tumr": c.server_entry(exe) } }))
                .unwrap_or_default()
        ),
        Format::CodexToml => print!("{}", codex_toml(None, exe, c.id)),
    }
    println!(
        "\nThe client '{}' needs its token first: tumr agent add {}",
        c.id, c.id
    );
}

// ---- doctor (CON-004) ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Ok,
    Warn,
    Fail,
}

impl Mark {
    fn word(self) -> &'static str {
        match self {
            Self::Ok => "ok  ",
            Self::Warn => "warn",
            Self::Fail => "FAIL",
        }
    }
}

#[derive(Debug)]
struct Check {
    mark: Mark,
    what: String,
    fix: Option<String>,
}

fn check(mark: Mark, what: impl Into<String>, fix: Option<String>) -> Check {
    Check {
        mark,
        what: what.into(),
        fix,
    }
}

/// CON-006: the website's install links start `tumr.exe` through `cmd` with `%LOCALAPPDATA%` in the
/// path, so that one link fits every PC. Gives the program and arguments behind such an entry;
/// any other entry stays as it is.
fn unwrap_cmd(command: String, args: Vec<String>) -> (String, Vec<String>) {
    let is_cmd = Path::new(&command)
        .file_stem()
        .is_some_and(|n| n.eq_ignore_ascii_case("cmd"));
    let program = args.iter().position(|a| {
        Path::new(a)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("tumr.exe"))
    });
    match program {
        Some(i) if is_cmd => (expand_vars(&args[i]), args[i + 1..].to_vec()),
        _ => (command, args),
    }
}

/// Replaces each `%NAME%` that is set, as `cmd` does; an unknown one stays.
fn expand_vars(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let known = after
            .split_once('%')
            .and_then(|(name, tail)| Some((std::env::var(name).ok()?, tail)));
        if let Some((value, tail)) = known {
            out.push_str(&value);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out + rest
}

/// The `tumr` server entry in a config file: (command, args).
#[must_use]
pub fn entry_in(
    c: &Client,
    scope: Scope,
    path: &Path,
    project: &Path,
) -> Option<(String, Vec<String>)> {
    let text = read(path)?;
    match c.format {
        Format::Json { key, .. } => {
            let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
            let e = if scope == Scope::Local {
                crate::agent_local::entry(&v, project)?
            } else {
                v.get(key)?.get("tumr")?.clone()
            };
            let args = e["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(String::from))
                .collect();
            Some(unwrap_cmd(e["command"].as_str()?.to_string(), args))
        }
        Format::CodexToml => {
            let (start, end, lines) = codex_table_range(&text)?;
            let mut command = None;
            let mut args = Vec::new();
            for l in &lines[start + 1..end] {
                let l = l.trim();
                if let Some(v) = l.strip_prefix("command") {
                    let v = v.trim_start().trim_start_matches('=').trim();
                    command = Some(v.trim_matches(|ch| ch == '\'' || ch == '"').to_string());
                } else if let Some(v) = l.strip_prefix("args") {
                    let v = v.trim_start().trim_start_matches('=').trim();
                    args = v
                        .trim_matches(|ch| ch == '[' || ch == ']')
                        .split(',')
                        .map(|a| a.trim().trim_matches('"').trim_matches('\'').to_string())
                        .filter(|a| !a.is_empty())
                        .collect();
                }
            }
            Some((command?, args))
        }
    }
}

/// RENAME-001 (2026-11-20): what an agent got from the runtime before the rename. Names of that
/// time: the `umr` server entry, the `umr-runtime` instruction files, the `umr:begin` section in
/// `AGENTS.md`. (The stop hook needs nothing here: setup replaces any `agent hook` entry.)
const LEGACY_SERVER: &str = "umr";
const LEGACY_INSTR: &str = "umr-runtime";
const LEGACY_BEGIN: &str = "<!-- umr:begin";
const LEGACY_END: &str = "<!-- umr:end -->";

/// RENAME-001: takes the pre-rename pieces out of this client's files for `scope`. Returns whether
/// there were any (the caller then connects it again under the new name).
fn strip_legacy(c: &Client, scope: Scope, project: &Path) -> Result<bool, String> {
    let mut found = false;
    let Ok(place) = config_place(c, scope) else {
        return Ok(false);
    };
    let Some(path) = place.resolve(Some(project)) else {
        return Ok(false);
    };
    if let Some(text) = read(&path) {
        let new = match c.format {
            Format::Json { key, .. } => {
                let mut v = parse_json(Some(&text), &path.display().to_string())?;
                let had = v
                    .get_mut(key)
                    .and_then(Value::as_object_mut)
                    .is_some_and(|o| o.remove(LEGACY_SERVER).is_some());
                had.then(|| pretty(&v))
            }
            Format::CodexToml => {
                let lines: Vec<&str> = text.lines().collect();
                let header = format!("[mcp_servers.{LEGACY_SERVER}]");
                lines.iter().position(|l| l.trim() == header).map(|start| {
                    let end = lines[start + 1..]
                        .iter()
                        .position(|l| l.trim_start().starts_with('['))
                        .map_or(lines.len(), |j| start + 1 + j);
                    let mut kept: Vec<&str> = lines[..start].to_vec();
                    kept.extend_from_slice(&lines[end..]);
                    kept.join("\n").trim_end().to_string() + "\n"
                })
            }
        };
        if let Some(n) = new {
            std::fs::write(&path, n).map_err(|e| format!("{}: {e}", path.display()))?;
            found = true;
        }
    }
    match instructions_target(c, scope) {
        Some(InstrTarget::Own(place)) => {
            if let Some(now) = place.resolve(Some(project)) {
                let old = PathBuf::from(
                    now.display()
                        .to_string()
                        .replace("tumr-runtime", LEGACY_INSTR),
                );
                if old != now && old.is_file() {
                    let _ = std::fs::remove_file(&old);
                    if let Some(dir) = old.parent() {
                        if dir.file_name().is_some_and(|n| n == LEGACY_INSTR) {
                            let _ = std::fs::remove_dir(dir);
                        }
                    }
                    found = true;
                }
            }
        }
        Some(InstrTarget::Section(place)) => {
            if let Some(md) = place.resolve(Some(project)) {
                if let Some(text) = read(&md) {
                    if let (Some(a), Some(b)) = (text.find(LEGACY_BEGIN), text.find(LEGACY_END)) {
                        if b > a {
                            let rest = format!(
                                "{}{}",
                                &text[..a],
                                text[b + LEGACY_END.len()..].trim_start_matches('\n')
                            );
                            if rest.trim().is_empty() {
                                let _ = std::fs::remove_file(&md);
                            } else {
                                let _ = std::fs::write(&md, rest.trim_end().to_string() + "\n");
                            }
                            found = true;
                        }
                    }
                }
            }
        }
        None => {}
    }
    Ok(found)
}

/// USB-601: the changes that point an agent's entry at `exe`, as setup writes them (config,
/// instructions, stop hook — DEC-055), but for the all-projects scope never a file inside
/// `project`: the installer runs a repoint from any folder, and Codex's setup would otherwise
/// drop an `AGENTS.md` there.
fn repoint_plan(
    c: &Client,
    scope: Scope,
    project: &Path,
    exe: &str,
) -> Result<Vec<Change>, String> {
    Ok(plan(c, scope, project, exe, false)?
        .into_iter()
        .filter(|ch| scope != Scope::User || !ch.path.starts_with(project))
        .collect())
}

/// DEC-055 (owner, 2026-11-19): agent configs hold the absolute path of `tumr.exe`. After an
/// install (the installer runs `tumr agent repoint`), every all-projects entry that starts another
/// `tumr.exe` is rewritten for this one: config, instructions and stop hook, as setup writes them.
/// RENAME-001: an agent still set up under the old name (`umr`) is set up again as `tumr`, for
/// all projects and for the current folder. Clients that are not connected are left alone.
#[must_use]
pub fn repoint() -> ExitCode {
    // STORE-004: the Store copy's entries use its alias already (STORE-003); repointing from it
    // would also take over the entries of a normal install next to it
    if tumr_platform::package::store_install() {
        println!("{} Nothing to repoint.", tumr_platform::package::STORE_NOTE);
        return ExitCode::SUCCESS;
    }
    let exe = match current_exe() {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    let project = std::env::current_dir().unwrap_or_default();
    let mut changed = 0;
    for c in agent_clients::CLIENTS.iter().filter(|c| c.setup) {
        for scope in [Scope::User, Scope::Project] {
            match strip_legacy(c, scope, &project) {
                Ok(true) => match plan(c, scope, &project, &exe, false)
                    .and_then(|ch| apply_backed(&ch, &project))
                {
                    Ok(()) => {
                        changed += 1;
                        println!(
                            "{} ({} scope): moved from umr to tumr",
                            c.name,
                            scope.word()
                        );
                    }
                    Err(e) => eprintln!("{}: {e}", c.name),
                },
                Ok(false) => {}
                Err(e) => eprintln!("{}: {e}", c.name),
            }
        }
        let Ok(place) = config_place(c, Scope::User) else {
            continue;
        };
        let Some(path) = place.resolve(Some(&project)) else {
            continue;
        };
        let Some((command, _)) = entry_in(c, Scope::User, &path, &project) else {
            continue; // not connected for all projects
        };
        if command.eq_ignore_ascii_case(&exe) {
            continue;
        }
        match repoint_plan(c, Scope::User, &project, &exe)
            .and_then(|ch| apply_backed(&ch, &project))
        {
            Ok(()) => {
                changed += 1;
                println!("{}: now runs {exe} (was {command})", c.name);
            }
            Err(e) => eprintln!("{}: {e}", c.name),
        }
    }
    // DEC-031: entries for single projects
    let repair = crate::agent_repair::plan_here(&exe);
    match apply_backed(&repair.changes, &project) {
        Ok(()) => {
            changed += repair.changes.len();
            for ch in &repair.changes {
                println!(
                    "{}: now runs {exe} (its tumr.exe was gone)",
                    ch.path.display()
                );
            }
        }
        Err(e) => eprintln!("{e}"),
    }
    for p in &repair.shared {
        println!(
            "{} starts a tumr.exe that is not on this PC; git shares the file, so it was left as it is. Connect this PC privately: tumr agent setup claude-code --scope local",
            p.display()
        );
    }
    if changed == 0 && repair.shared.is_empty() {
        println!("Every connected agent already runs {exe}.");
    }
    ExitCode::SUCCESS
}

/// Why a config file that exists cannot be used, if it cannot.
fn config_problem(c: &Client, path: &Path) -> Option<String> {
    let text = read(path)?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return None; // an empty file is a config without servers
    }
    match c.format {
        Format::Json { .. } => serde_json::from_str::<Value>(text).err().map(|e| {
            format!(
                "{} is not plain JSON ({e}); comments and trailing commas are not supported, edit it by hand",
                path.display()
            )
        }),
        Format::CodexToml => None,
    }
}

fn client_name_in(args: &[String]) -> Option<String> {
    args.iter()
        .position(|a| a == "--client")
        .and_then(|i| args.get(i + 1).cloned())
}

/// Starts `command args…` the way the agent would and runs `initialize` + `tools/list`.
/// Returns the number of tools.
fn handshake(command: &str, args: &[String], timeout: Duration) -> Result<usize, String> {
    let mut cmd = std::process::Command::new(command);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        // no console window flashing up when the desktop app runs the doctor
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start it: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let err_text = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let err_sink = err_text.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Ok(mut s) = err_sink.lock() {
                s.push_str(&line);
                s.push('\n');
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, v: &Value| -> Result<(), String> {
        writeln!(stdin, "{v}")
            .and_then(|()| stdin.flush())
            .map_err(|e| e.to_string())
    };
    let result = (|| {
        send(
            &mut stdin,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "tumr-agent-doctor", "version": env!("CARGO_PKG_VERSION") } } }),
        )?;
        let deadline = std::time::Instant::now() + timeout;
        let wait = |id: i64| -> Result<Value, String> {
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let v = rx
                    .recv_timeout(left)
                    .map_err(|_| "no answer in time".to_string())?;
                if v["id"] == id {
                    return match v.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("error").to_string()),
                        None => Ok(v["result"].clone()),
                    };
                }
            }
        };
        wait(1)?;
        send(
            &mut stdin,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )?;
        send(
            &mut stdin,
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )?;
        let tools = wait(2)?;
        Ok(tools["tools"].as_array().map_or(0, Vec::len))
    })();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    result.map_err(|e| {
        let stderr = err_text
            .lock()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if stderr.is_empty() {
            e
        } else {
            format!("{e} ({})", stderr.lines().last().unwrap_or_default())
        }
    })
}

/// AUD-P1-32: Claude Code also reports problems after each edit, during its turn; an older
/// setup has only the stop hook.
fn after_edit_check(c: &Client, stop_hook: bool, hook: &Path) -> Option<Check> {
    (stop_hook
        && c.id == "claude-code"
        && !read(hook).is_some_and(|t| crate::agent_hook::has_after_edit_hook(&t)))
    .then(|| {
        check(
            Mark::Warn,
            "no after-edit hook: Claude Code hears about problems only at the end of its turn",
            Some(format!("tumr agent setup {}", c.argument())),
        )
    })
}

/// DEC-031: which entry counts when Claude Code has the server in several scopes.
fn scopes_check(c: &Client, used: Scope, scopes: usize) -> Option<Check> {
    c.local_config()?;
    let what = format!(
        "connected in {scopes} scopes; {} uses the {} entry",
        c.name,
        used.word()
    );
    Some(check(Mark::Ok, what, None))
}

/// TB-72: an app that was open while TUMR was installed or updated has lost its connection.
fn restart_check(c: &Client) -> Option<Check> {
    crate::agent_restart::needed(c).then(|| {
        check(
            Mark::Warn,
            format!(
                "{} has been open since before TUMR was installed or updated: its chats cannot reach TUMR yet",
                c.name
            ),
            Some(crate::agent_restart::FIX.into()),
        )
    })
}

/// Checks for one client. `None` when it is not connected anywhere and was not asked for.
async fn doctor_client(
    target: &CoreTarget,
    c: &Client,
    project: &Path,
    exe: &str,
    asked: bool,
    core_up: bool,
) -> Option<(Vec<Check>, Vec<Scope>)> {
    let mut found = Vec::new();
    let mut broken = Vec::new();
    for scope in BY_PRECEDENCE {
        let Ok(place) = config_place(c, scope) else {
            continue;
        };
        let Ok(path) = resolve(place, project) else {
            continue;
        };
        if let Some(problem) = config_problem(c, &path) {
            // Claude Code's local and user entries are in one file
            if !broken.contains(&problem) {
                broken.push(problem);
            }
        } else if let Some(entry) = entry_in(c, scope, &path, project) {
            found.push((scope, path, entry));
        }
    }
    let mut checks: Vec<Check> = broken
        .into_iter()
        .map(|p| {
            check(
                Mark::Fail,
                p,
                Some("fix the file by hand, then run setup again".into()),
            )
        })
        .collect();
    if found.is_empty() && !checks.is_empty() {
        return Some((checks, Vec::new()));
    }
    if found.is_empty() {
        if !asked {
            return None;
        }
        checks.push(check(
            Mark::Fail,
            format!(
                "no `tumr` server in its config ({})",
                if c.installed() {
                    "installed"
                } else {
                    "not found on this PC"
                }
            ),
            Some(format!("tumr agent setup {}", c.argument())),
        ));
        return Some((checks, Vec::new()));
    }
    if let Some((used, ..)) = found.first().filter(|_| found.len() > 1) {
        checks.extend(scopes_check(c, *used, found.len()));
    }
    checks.extend(restart_check(c));
    let mut stale = Vec::new();
    for (scope, path, (command, args)) in &found {
        let (more, is_stale) =
            check_entry(target, c, *scope, path, command, args, exe, core_up).await;
        checks.extend(more);
        if is_stale {
            stale.push(*scope);
        }
        // HOOK-001: the stop hook that reports build errors and crashes back to the agent
        if let Some(hook) = hook_place(c, *scope).and_then(|p| resolve(p, project).ok()) {
            let on = read(&hook).is_some_and(|t| crate::agent_hook::has_hook(&t));
            checks.extend(after_edit_check(c, on, &hook));
            checks.push(if on {
                check(Mark::Ok, format!("stop hook in {}", hook.display()), None)
            } else {
                check(
                    Mark::Warn,
                    format!(
                        "no stop hook in {} (problems are not reported back by themselves)",
                        hook.display()
                    ),
                    Some(format!("tumr agent setup {}", c.argument())),
                )
            });
            // AUD-P1-14: a real round trip, as the hook makes it at the end of a task
            if on && core_up {
                if let Some(name) = client_name_in(args) {
                    checks.push(match hook_round_trip(target, &name, project).await {
                        Ok(what) => check(
                            Mark::Ok,
                            format!("stop hook reaches the runtime: {what}"),
                            None,
                        ),
                        Err(e) => check(
                            Mark::Fail,
                            format!("stop hook cannot reach the runtime: {e}"),
                            Some("tumr status; tumr start".into()),
                        ),
                    });
                }
            }
        }
    }
    Some((checks, stale))
}

/// Checks for one `tumr` entry: program path, token, last call, MCP handshake.
/// The flag says whether the entry's program path should be rewritten (`--fix`).
#[allow(clippy::too_many_arguments)]
async fn check_entry(
    target: &CoreTarget,
    c: &Client,
    scope: Scope,
    path: &Path,
    command: &str,
    args: &[String],
    exe: &str,
    core_up: bool,
) -> (Vec<Check>, bool) {
    let mut checks = vec![check(
        Mark::Ok,
        format!("{} scope: {}", scope.word(), path.display()),
        None,
    )];
    if !Path::new(command).is_file() {
        checks.push(check(
            Mark::Fail,
            format!("program not found: {command}"),
            Some(format!("tumr agent doctor {} --fix", c.argument())),
        ));
        return (checks, true);
    }
    // STORE-003: the Store's App Execution Alias cannot be resolved like a file, so equal
    // paths count as the same program before both are resolved
    let same = command.eq_ignore_ascii_case(exe)
        || Path::new(command)
            .canonicalize()
            .ok()
            .zip(Path::new(exe).canonicalize().ok())
            .is_some_and(|(a, b)| a == b);
    if !same {
        checks.push(check(
            Mark::Warn,
            format!("points at another tumr.exe: {command}"),
            Some(format!("tumr agent doctor {} --fix", c.argument())),
        ));
    }
    let Some(name) = client_name_in(args) else {
        checks.push(check(
            Mark::Fail,
            "entry has no `--client <name>` argument",
            Some(format!(
                "tumr agent setup {} --scope {}",
                c.argument(),
                scope.word()
            )),
        ));
        return (checks, !same);
    };
    if token_path(target, &name).is_file() {
        checks.push(check(Mark::Ok, format!("token for client '{name}'"), None));
    } else {
        checks.push(check(
            Mark::Fail,
            format!("no token for client '{name}'"),
            Some(format!("tumr agent add {name}")),
        ));
        return (checks, !same);
    }
    if core_up {
        // read before the handshake, which logs in itself
        checks.push(match last_call(target, &name).await {
            Some(t) => check(Mark::Ok, format!("last call {t}"), None),
            None => check(Mark::Ok, "no tool calls from this agent yet", None),
        });
    }
    match handshake(command, args, Duration::from_secs(30)) {
        Ok(n) => checks.push(check(Mark::Ok, format!("MCP handshake: {n} tools"), None)),
        Err(e) => checks.push(check(
            Mark::Fail,
            format!("MCP handshake failed: {e}"),
            Some("tumr status; tumr start".into()),
        )),
    }
    (checks, !same)
}

/// AUD-P1-14: what the stop hook would get now for `project`, with the agent's own token.
async fn hook_round_trip(
    target: &CoreTarget,
    name: &str,
    project: &Path,
) -> Result<String, String> {
    let token = std::fs::read_to_string(crate::mcp_cmd::token_path(target, name))
        .map_err(|e| format!("no token: {e}"))?;
    let Some(mut core) = target.connect_as(token.trim()).await? else {
        return Err("the Runtime Core is not running".into());
    };
    let r = core
        .call_raw(
            tumr_api::methods::AGENT_CHECK,
            serde_json::json!({ "project": project.display().to_string(), "timeout_ms": 3000, "probe": true }),
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(match r["status"].as_str() {
        Some("ok") => {
            let n = r["problems"].as_array().map_or(0, Vec::len);
            if n == 0 {
                "the app of this project runs and has no problems to report".into()
            } else {
                format!("the app of this project runs; {n} problem(s) would be reported")
            }
        }
        Some("not_running") => "it answers; no app of this project runs right now".into(),
        Some("busy") => "it answers; the app is rebuilding".into(),
        other => format!("answer {}", other.unwrap_or("?")),
    })
}

async fn last_call(target: &CoreTarget, name: &str) -> Option<String> {
    let id = find_client(target, name).await.ok()??["id"]
        .as_str()?
        .to_string();
    let v = call(
        target,
        methods::AUDIT_LIST,
        json!({ "client": id, "limit": 50 }),
    )
    .await
    .ok()?;
    // a log-in is only the connection (doctor's own handshake makes one too): skip it
    let at = v["entries"]
        .as_array()?
        .iter()
        .find(|e| e["action"] != "auth.login")?["at_unix"]
        .as_i64()?;
    let ago = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
    .ok()?
        - at;
    Some(match ago {
        a if a < 120 => format!("{a} s ago"),
        a if a < 7200 => format!("{} min ago", a / 60),
        a if a < 172_800 => format!("{} h ago", a / 3600),
        a => format!("{} days ago", a / 86400),
    })
}

/// `tumr agent doctor [client] [--project] [--fix] [--json]`.
pub async fn doctor(
    target: &CoreTarget,
    agent: Option<String>,
    project: Option<PathBuf>,
    fix: bool,
    json_out: bool,
) -> ExitCode {
    let clients: Vec<&Client> = match &agent {
        Some(a) => match agent_clients::find(a) {
            Some(c) => vec![c],
            None => {
                return fail(&format!(
                    "unknown agent '{a}'; known: {}",
                    agent_clients::ids(false)
                ))
            }
        },
        None => CLIENTS.iter().collect(),
    };
    let project = match project_dir(project) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let exe = match current_exe() {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    let core_up = matches!(target.connect().await, Ok(Some(_)));
    let mut report = Vec::new();
    let mut failed = false;
    if !json_out {
        println!(
            "Runtime Core: {}",
            if core_up {
                "running"
            } else {
                "not running (each agent starts it when it connects)"
            }
        );
    }
    for c in clients {
        let Some((checks, stale)) =
            doctor_client(target, c, &project, &exe, agent.is_some(), core_up).await
        else {
            continue;
        };
        let mut fixed = Vec::new();
        if fix {
            for scope in &stale {
                match repoint_plan(c, *scope, &project, &exe)
                    .and_then(|ch| apply_backed(&ch, &project))
                {
                    Ok(()) => fixed.push(scope.word()),
                    Err(e) => return fail(&e),
                }
            }
        }
        failed |= checks.iter().any(|k| k.mark == Mark::Fail) && fixed.is_empty();
        if json_out {
            report.push(json!({
                "client": c.id,
                "checks": checks.iter().map(|k| json!({ "result": format!("{:?}", k.mark).to_lowercase(), "what": k.what, "fix": k.fix })).collect::<Vec<_>>(),
                "fixed": fixed,
            }));
            continue;
        }
        println!("\n{}", c.name);
        for k in &checks {
            println!("  [{}] {}", k.mark.word(), k.what);
            if let (Some(f), Mark::Warn | Mark::Fail) = (&k.fix, k.mark) {
                println!("         fix: {f}");
            }
        }
        for s in &fixed {
            println!("  fixed: {s}-scope entry now points at {exe}");
        }
    }
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else if report.is_empty()
        && agent.is_none()
        && !CLIENTS.iter().any(|c| {
            BY_PRECEDENCE
                .iter()
                .any(|s| connected(c, *s, &project).is_some())
        })
    {
        println!("\nNo agent is connected yet. See the agents on this PC: tumr agent clients");
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_packaged_tumr_points_entries_at_its_alias() {
        // STORE-003: the Store's MSIX folder changes with every version; the alias does not
        let local = Path::new(r"C:\Users\u\AppData\Local");
        let alias = local.join("Microsoft").join("WindowsApps").join("tumr.exe");
        let packaged = Path::new(r"C:\Program Files\WindowsApps\TUMR_0.1.40.0_x64__abc\tumr.exe");
        assert_eq!(super::stable_exe(packaged, Some(local), |_| true), alias);
        // no alias registered: the real path, as before
        assert_eq!(
            super::stable_exe(packaged, Some(local), |_| false),
            packaged
        );
        // the normal install is left alone
        let installed =
            Path::new(r"C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime\tumr.exe");
        assert_eq!(
            super::stable_exe(installed, Some(local), |_| true),
            installed
        );
    }

    /// USB-601: a repoint for all projects never writes into the folder it runs from (Codex's
    /// full setup would create `AGENTS.md` there).
    #[test]
    fn user_scope_repoint_writes_nothing_into_the_current_folder() {
        let dir = std::env::temp_dir().join("tumr-repoint-test");
        let _ = std::fs::create_dir_all(&dir);
        for c in agent_clients::CLIENTS.iter().filter(|c| c.setup) {
            if let Ok(ch) = repoint_plan(c, Scope::User, &dir, "C:/x/tumr.exe") {
                assert!(
                    ch.iter().all(|x| !x.path.starts_with(&dir)),
                    "{}: {:?}",
                    c.name,
                    ch.iter().map(|x| &x.path).collect::<Vec<_>>()
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    /// PLUG-001: the plugin folders carry the same instructions `tumr agent setup` writes, and the
    /// runtime's version. `TUMR_BLESS=1 cargo test -p tumr-cli plugin_files` rewrites them.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn plugin_files_match_the_runtime() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let client = |id: &str| crate::agent_clients::find(id).unwrap();
        let skill = tumr_mcp::instructions::skill_markdown(true);
        let files = [
            ("claude/skills/tumr-runtime/SKILL.md", skill.clone()),
            ("codex/skills/tumr-runtime/SKILL.md", skill),
            (
                "cursor/rules/tumr-runtime.mdc",
                instructions_text(client("cursor")),
            ),
            (
                "antigravity/rules/tumr-runtime.md",
                instructions_text(client("antigravity")),
            ),
        ];
        let bless = std::env::var_os("TUMR_BLESS").is_some();
        for (rel, want) in &files {
            let path = root.join(rel);
            if bless {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, want).unwrap();
            }
            let have = std::fs::read_to_string(&path)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            assert_eq!(
                &have, want,
                "{rel} is out of date: run TUMR_BLESS=1 cargo test -p tumr-cli plugin_files"
            );
        }
        // PLUG-011: the marketplaces at the repository root list the plugin folders and carry
        // the runtime's version
        let repo = root.join("..");
        for (market, source) in [
            (".claude-plugin/marketplace.json", "./plugins/claude"),
            (".cursor-plugin/marketplace.json", "./plugins/cursor"),
        ] {
            let v: Value =
                serde_json::from_str(&std::fs::read_to_string(repo.join(market)).unwrap()).unwrap();
            assert_eq!(
                v["metadata"]["version"],
                env!("CARGO_PKG_VERSION"),
                "{market}"
            );
            assert_eq!(v["plugins"][0]["source"], source, "{market}");
        }
        let codex: Value = serde_json::from_str(
            &std::fs::read_to_string(repo.join(".agents/plugins/marketplace.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(codex["plugins"][0]["source"]["path"], "./plugins/codex");
        // PLUG-011: Antigravity's layout (the folder is published as the root of
        // Jishnu2608/tumr-antigravity): plugin.json, mcp_config.json and hooks.json at the root,
        // rules in rules/; files Antigravity ignores with a warning must not be there
        let agy = root.join("antigravity");
        for f in [
            "plugin.json",
            "mcp_config.json",
            "hooks.json",
            "rules/tumr-runtime.md",
            "bin/tumr.cmd",
            "README.md",
        ] {
            assert!(agy.join(f).is_file(), "antigravity: {f} missing");
        }
        // P-01: every plugin ships the same launcher and the stand-in MCP server it starts when
        // TUMR is not installed
        let launcher = std::fs::read(root.join("claude/bin/tumr.cmd")).unwrap();
        let stand_in = std::fs::read(root.join("claude/bin/not-installed-mcp.ps1")).unwrap();
        for p in ["codex", "cursor", "antigravity"] {
            assert_eq!(
                std::fs::read(root.join(p).join("bin/tumr.cmd")).unwrap(),
                launcher,
                "{p}/bin/tumr.cmd"
            );
            assert_eq!(
                std::fs::read(root.join(p).join("bin/not-installed-mcp.ps1")).unwrap(),
                stand_in,
                "{p}/bin/not-installed-mcp.ps1"
            );
        }
        for f in [".mcp.json", "mcp.json", "AGENTS.md", "hooks/hooks.json"] {
            assert!(
                !agy.join(f).exists(),
                "antigravity: {f} is ignored by Antigravity"
            );
        }
        let mcp: Value =
            serde_json::from_str(&std::fs::read_to_string(agy.join("mcp_config.json")).unwrap())
                .unwrap();
        assert!(mcp["mcpServers"]["tumr"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a.as_str().is_some_and(|a| a.starts_with("${PLUGIN_ROOT}/"))));
        for manifest in [
            "claude/.claude-plugin/plugin.json",
            "codex/plugin.json",
            "cursor/.cursor-plugin/plugin.json",
            "antigravity/plugin.json",
        ] {
            let v: Value =
                serde_json::from_str(&std::fs::read_to_string(root.join(manifest)).unwrap())
                    .unwrap();
            assert_eq!(
                v["version"],
                env!("CARGO_PKG_VERSION"),
                "{manifest}: version"
            );
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn json_set_keeps_other_servers_and_key_order() {
        let old = r#"{"zeta": 1, "mcpServers": {"other": {"command": "x"}}, "alpha": 2}"#;
        let new = json_set(Some(old), "f", "mcpServers", &json!({"command": "tumr"})).unwrap();
        let v: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["tumr"]["command"], "tumr");
        assert!(
            new.find("zeta").unwrap() < new.find("alpha").unwrap(),
            "order kept"
        );
        assert!(json_set(Some("not json"), "f", "k", &json!({})).is_err());
        // a BOM is accepted
        assert!(json_set(Some("\u{feff}{}"), "f", "servers", &json!({})).is_ok());
    }

    #[test]
    fn json_remove_takes_out_only_ours() {
        let set = json_set(None, "f", "servers", &json!({"command": "tumr"})).unwrap();
        assert_eq!(
            json_remove(&set, "f", "servers").unwrap(),
            None,
            "file was ours"
        );
        let shared = r#"{"servers": {"tumr": {}, "other": {}}, "inputs": []}"#;
        let left: Value =
            serde_json::from_str(&json_remove(shared, "f", "servers").unwrap().unwrap()).unwrap();
        assert!(left["servers"].get("tumr").is_none());
        assert!(left["servers"].get("other").is_some());
        let only_ours = r#"{"keep": true, "mcpServers": {"tumr": {}}}"#;
        let left: Value =
            serde_json::from_str(&json_remove(only_ours, "f", "mcpServers").unwrap().unwrap())
                .unwrap();
        assert_eq!(left, json!({"keep": true}));
    }

    #[test]
    fn codex_table_is_added_replaced_and_removed() {
        let fresh = codex_toml(None, r"C:\u\tumr.exe", "codex");
        assert!(fresh.starts_with("[mcp_servers.tumr]\ncommand = 'C:\\u\\tumr.exe'\n"));
        let old = "model = \"o3\"\n\n[mcp_servers.tumr]\ncommand = 'old'\nargs = []\n\n[mcp_servers.other]\ncommand = 'x'\n";
        let new = codex_toml(Some(old), "new", "codex");
        assert!(new.starts_with("model = \"o3\"\n\n[mcp_servers.tumr]\ncommand = 'new'\n"));
        assert!(new.contains("[mcp_servers.other]\ncommand = 'x'"));
        assert_eq!(new.matches("[mcp_servers.tumr]").count(), 1);
        assert_eq!(codex_toml(Some(&new), "new", "codex"), new, "idempotent");
        let removed = codex_toml_remove(&new).unwrap();
        assert_eq!(
            removed,
            "model = \"o3\"\n\n[mcp_servers.other]\ncommand = 'x'\n"
        );
        let before = "model = \"o3\"\n";
        assert_eq!(
            codex_toml_remove(&codex_toml(Some(before), "e", "codex")).unwrap(),
            before,
            "round trip"
        );
        assert_eq!(codex_toml_remove(&fresh), None);
    }

    #[test]
    fn agents_section_round_trip() {
        let before = "# My project\nRules.\n";
        let once = agents_md(Some(before));
        assert!(once.starts_with("# My project\nRules.\n\n<!-- tumr:begin"));
        assert_eq!(agents_md(Some(&once)), once, "idempotent");
        assert_eq!(agents_md_remove(&once).unwrap(), before);
        assert_eq!(agents_md_remove(&agents_md(None)), None);
    }

    #[test]
    fn diff_shows_only_changed_lines() {
        assert_eq!(diff("a\nb\nc\n", "a\nx\nc\n"), "- b\n+ x\n");
        assert_eq!(diff("", "new\n"), "+ new\n");
    }

    #[test]
    fn every_client_sets_up_and_removes_cleanly_in_a_project() {
        for id in ["claude-code", "cursor", "vscode", "antigravity"] {
            let dir = temp(id);
            let c = agent_clients::find(id).unwrap();
            let plan1 = plan(c, Scope::Project, &dir, r"C:\tumr\tumr.exe", false).unwrap();
            let hooked = crate::agent_hook::HOOK_CLIENTS.contains(&id);
            assert_eq!(
                plan1.len(),
                if hooked { 3 } else { 2 },
                "{id}: config + instructions (+ stop hook)"
            );
            if hooked {
                let hook = std::fs::read_to_string(&plan1[2].path).ok();
                assert!(hook.is_none(), "{id}: hook file is new");
                assert!(plan1[2]
                    .new
                    .as_deref()
                    .is_some_and(crate::agent_hook::has_hook));
            }
            apply(&plan1, &dir).unwrap();
            let cfg = &plan1[0].path;
            assert_eq!(
                entry_in(c, Scope::Project, cfg, &dir).unwrap().1,
                vec!["mcp", "--client", id]
            );
            assert!(
                plan(c, Scope::Project, &dir, r"C:\tumr\tumr.exe", false)
                    .unwrap()
                    .is_empty(),
                "{id}: idempotent"
            );
            let undo = plan(c, Scope::Project, &dir, r"C:\tumr\tumr.exe", true).unwrap();
            apply(&undo, &dir).unwrap();
            assert!(
                plan1.iter().all(|ch| !ch.path.exists()),
                "{id}: files removed"
            );
            assert_eq!(
                std::fs::read_dir(&dir).unwrap().count(),
                0,
                "{id}: no empty folders left"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_project_set_up_before_the_rename_moves_to_tumr() {
        let dir = temp("legacy");
        let old_exe = r"C:\old\umr.exe";
        std::fs::create_dir_all(dir.join(".cursor").join("rules")).unwrap();
        std::fs::write(
            dir.join(".cursor").join("mcp.json"),
            format!(
                r#"{{"mcpServers":{{"other":{{"command":"x"}},"umr":{{"type":"stdio","command":{},"args":["mcp","--client","cursor"]}}}}}}"#,
                serde_json::to_string(old_exe).unwrap()
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join(".cursor").join("rules").join("umr-runtime.mdc"),
            "old",
        )
        .unwrap();
        std::fs::write(
            dir.join(".cursor").join("hooks.json"),
            serde_json::json!({ "version": 1, "hooks": { "stop": [
                { "command": format!("& '{old_exe}' agent hook cursor") } ] } })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("AGENTS.md"),
            "# Mine\n\n<!-- umr:begin (written by `umr agent setup`) -->\nold\n<!-- umr:end -->\n",
        )
        .unwrap();
        let c = agent_clients::find("cursor").unwrap();
        assert!(strip_legacy(c, Scope::Project, &dir).unwrap());
        apply(
            &plan(c, Scope::Project, &dir, r"C:\new\tumr.exe", false).unwrap(),
            &dir,
        )
        .unwrap();
        let mcp = std::fs::read_to_string(dir.join(".cursor").join("mcp.json")).unwrap();
        assert!(mcp.contains("\"tumr\"") && !mcp.contains("\"umr\"") && mcp.contains("\"other\""));
        assert!(!dir
            .join(".cursor")
            .join("rules")
            .join("umr-runtime.mdc")
            .exists());
        assert!(dir
            .join(".cursor")
            .join("rules")
            .join("tumr-runtime.mdc")
            .is_file());
        let hooks = std::fs::read_to_string(dir.join(".cursor").join("hooks.json")).unwrap();
        assert!(
            hooks.contains("tumr.exe") && !hooks.contains(old_exe.replace('\\', "\\\\").as_str())
        );
        assert!(!strip_legacy(c, Scope::Project, &dir).unwrap(), "once");
        // Codex's AGENTS.md section (project scope): the old one goes, the user's text stays
        let codex = agent_clients::find("codex").unwrap();
        assert!(strip_legacy(codex, Scope::Project, &dir).unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(),
            "# Mine\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_token_still_in_use_by_the_other_scope_is_kept() {
        let dir = temp("keep");
        let c = agent_clients::find("cursor").unwrap();
        assert_eq!(
            other_scope(c, Scope::User, &dir).map(|x| x.1),
            None,
            "nothing in the project"
        );
        apply(
            &plan(c, Scope::Project, &dir, r"C:\tumr\tumr.exe", false).unwrap(),
            &dir,
        )
        .unwrap();
        assert_eq!(
            other_scope(c, Scope::User, &dir).map(|x| x.1),
            Some(dir.join(".cursor").join("mcp.json")),
            "removing the user entry keeps the token this project still uses"
        );
        assert_eq!(
            other_scope(
                agent_clients::find("claude-desktop").unwrap(),
                Scope::User,
                &dir
            ),
            None,
            "no project scope"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_restores_a_shared_config() {
        let dir = temp("shared");
        let cfg = dir.join(".cursor").join("mcp.json");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        let before =
            "{\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\"\n    }\n  }\n}\n";
        std::fs::write(&cfg, before).unwrap();
        let c = agent_clients::find("cursor").unwrap();
        apply(
            &plan(c, Scope::Project, &dir, "tumr.exe", false).unwrap(),
            &dir,
        )
        .unwrap();
        apply(
            &plan(c, Scope::Project, &dir, "tumr.exe", true).unwrap(),
            &dir,
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instruction_files_have_their_client_header() {
        let cursor = instructions_text(agent_clients::find("cursor").unwrap());
        assert!(
            cursor.starts_with("---\ndescription: ") && cursor.contains("alwaysApply: true\n---\n")
        );
        let vscode = instructions_text(agent_clients::find("vscode").unwrap());
        assert!(vscode.contains("applyTo: '**'"));
        let antigravity = instructions_text(agent_clients::find("antigravity").unwrap());
        assert!(antigravity.starts_with("---\ntrigger: always_on\ndescription: "));
        assert!(
            instructions_target(agent_clients::find("antigravity").unwrap(), Scope::User).is_some()
        );
        assert!(
            instructions_target(agent_clients::find("claude-desktop").unwrap(), Scope::User)
                .is_none()
        );
    }

    #[test]
    fn scopes_have_their_defaults() {
        assert_eq!(
            default_scope(agent_clients::find("claude-code").unwrap()),
            Scope::Local
        );
        assert_eq!(
            default_scope(agent_clients::find("codex").unwrap()),
            Scope::User
        );
        assert_eq!(
            default_scope(agent_clients::find("claude-desktop").unwrap()),
            Scope::User
        );
        assert_eq!(
            default_scope(agent_clients::find("antigravity").unwrap()),
            Scope::User
        );
        assert!(config_place(
            agent_clients::find("claude-desktop").unwrap(),
            Scope::Project
        )
        .is_err());
        assert!(Scope::parse("global").is_err());
    }

    #[test]
    fn codex_entry_is_read_back() {
        let dir = temp("codex-read");
        let p = dir.join("config.toml");
        std::fs::write(
            &p,
            codex_toml(Some("model = \"x\"\n"), r"C:\a b\tumr.exe", "codex"),
        )
        .unwrap();
        let (cmd, args) = entry_in(
            agent_clients::find("codex").unwrap(),
            Scope::User,
            &p,
            Path::new("."),
        )
        .unwrap();
        assert_eq!(cmd, r"C:\a b\tumr.exe");
        assert_eq!(client_name_in(&args).as_deref(), Some("codex"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_configs_are_fine_and_comments_are_reported() {
        let dir = temp("problems");
        let c = agent_clients::find("vscode").unwrap();
        let p = dir.join("mcp.json");
        std::fs::write(&p, "").unwrap();
        assert_eq!(config_problem(c, &p), None);
        std::fs::write(
            &p,
            "{ // note
 \"servers\": {} }",
        )
        .unwrap();
        assert!(config_problem(c, &p).unwrap().contains("comments"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_links_encode_the_entry() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(url_encode("a b/=+"), "a%20b%2F%3D%2B");
        let exe = r"C:\Users\me\tumr.exe";
        let cursor = install_link(agent_clients::find("cursor").unwrap(), exe).unwrap();
        assert!(
            cursor.starts_with("cursor://anysphere.cursor-deeplink/mcp/install?name=tumr&config=")
        );
        let vscode = install_link(agent_clients::find("vscode").unwrap(), exe).unwrap();
        assert!(vscode.starts_with("vscode:mcp/install?%7B"));
        assert!(vscode.contains("%22name%22%3A%22tumr%22"));
        assert!(install_link(agent_clients::find("codex").unwrap(), exe).is_none());
    }

    /// The entry behind the website's buttons: the default install folder, without a user name.
    fn site_entry(c: &Client) -> Value {
        let mut v = c.server_entry("cmd");
        v["args"] = json!([
            "/d",
            "/c",
            "call",
            r"%LOCALAPPDATA%\Toolchain Universal Mobile Runtime\tumr.exe",
            "mcp",
            "--client",
            c.id
        ]);
        v
    }

    /// CON-006: the website's links are the ones this code makes; `TUMR_BLESS=1` writes them.
    #[test]
    fn site_install_links_are_current() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../webapp/frontend/content/agent-links.json");
        let mut links = serde_json::Map::new();
        for id in ["vscode", "cursor"] {
            let c = agent_clients::find(id).unwrap();
            links.insert(id.into(), json!(link_with(c, site_entry(c)).unwrap()));
        }
        let want = serde_json::to_string_pretty(&links).unwrap() + "\n";
        if std::env::var_os("TUMR_BLESS").is_some() {
            std::fs::write(&file, &want).unwrap();
        }
        let have = std::fs::read_to_string(&file).unwrap_or_default();
        assert_eq!(have.replace("\r\n", "\n"), want);
    }

    #[test]
    fn an_entry_from_the_website_counts_as_the_installed_program() {
        let c = agent_clients::find("vscode").unwrap();
        let entry = site_entry(c);
        let dir = std::env::temp_dir().join(format!("tumr-site-entry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mcp.json");
        std::fs::write(&file, json!({ "servers": { "tumr": entry } }).to_string()).unwrap();
        let (command, args) = entry_in(c, Scope::User, &file, &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let folder = std::env::var("LOCALAPPDATA").unwrap();
        assert_eq!(
            command,
            format!(r"{folder}\Toolchain Universal Mobile Runtime\tumr.exe")
        );
        assert_eq!(args, ["mcp", "--client", "vscode"]);
        // other programs behind cmd, and unknown variables, stay as they are
        let other = ("cmd".to_string(), vec!["/c".to_string(), "npx".to_string()]);
        assert_eq!(unwrap_cmd(other.0.clone(), other.1.clone()), other);
        assert_eq!(expand_vars("100% %NO_SUCH_VAR_1%"), "100% %NO_SUCH_VAR_1%");
    }

    #[test]
    fn handshake_reports_a_program_that_cannot_start() {
        let e = handshake(r"C:\nowhere\tumr.exe", &[], Duration::from_secs(1)).unwrap_err();
        assert!(e.starts_with("cannot start it"), "{e}");
    }
    #[test]
    fn backups_copy_only_files_that_exist_and_name_the_originals() {
        let dir = std::env::temp_dir().join(format!("tumr-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("mcp.json");
        std::fs::write(&cfg, "{\"mcpServers\":{\"other\":{}}}").unwrap();
        let changes = vec![
            Change {
                path: cfg.clone(),
                old: Some("{\"mcpServers\":{\"other\":{}}}".into()),
                new: Some("x".into()),
            },
            Change {
                path: dir.join("new.md"),
                old: None,
                new: Some("y".into()),
            },
        ];
        let root = dir.join("data");
        let b = backup_to(&changes, &root).unwrap().unwrap();
        assert!(b.starts_with(root.join("backups").join("agent-config")));
        assert_eq!(
            std::fs::read_to_string(b.join("1-mcp.json")).unwrap(),
            std::fs::read_to_string(&cfg).unwrap()
        );
        let index = std::fs::read_to_string(b.join("index.txt")).unwrap();
        assert!(
            index.contains("1-mcp.json <- ")
                && index.contains("mcp.json")
                && !index.contains("new.md")
        );
        // nothing existing changes: no backup folder
        assert!(backup_to(&changes[1..], &dir.join("data2"))
            .unwrap()
            .is_none());
        assert!(!dir.join("data2").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backups_of_one_second_do_not_overwrite_each_other() {
        let dir = temp("backups-twice");
        let file = dir.join("mcp.json");
        let mut made = Vec::new();
        for text in ["one", "two", "three"] {
            std::fs::write(&file, text).unwrap();
            let ch = Change {
                path: file.clone(),
                old: Some(text.into()),
                new: None,
            };
            let d = backup_to(&[ch], &dir).unwrap().unwrap();
            made.push(std::fs::read_to_string(d.join("1-mcp.json")).unwrap());
            made.push(d.display().to_string());
        }
        assert_eq!([&made[0], &made[2], &made[4]], ["one", "two", "three"]);
        assert!(made[1] != made[3] && made[3] != made[5]);
        let first = std::fs::read_to_string(Path::new(&made[1]).join("1-mcp.json")).unwrap();
        assert_eq!(first, "one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_instructions_plan_writes_no_server_entry_or_hook() {
        let dir = std::env::temp_dir().join(format!("tumr-instr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for id in ["claude-code", "codex", "cursor", "vscode", "antigravity"] {
            let c = agent_clients::find(id).unwrap();
            let ch = project_instructions_plan(c, &dir).unwrap();
            assert_eq!(ch.len(), 1, "{id}");
            let p = ch[0].path.display().to_string();
            assert!(
                !p.ends_with("mcp.json")
                    && !p.ends_with("config.toml")
                    && !p.contains("hooks")
                    && !p.contains("settings"),
                "{id}: {p}"
            );
            apply(&ch, &dir).unwrap();
            assert_eq!(
                project_instructions_plan(c, &dir).unwrap().len(),
                0,
                "{id}: a re-run changes nothing"
            );
        }
        // Claude Desktop has no project instructions
        assert_eq!(
            project_instructions_plan(agent_clients::find("claude-desktop").unwrap(), &dir)
                .unwrap()
                .len(),
            0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
