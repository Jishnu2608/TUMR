//! P-03: installs the Antigravity plugin without a separate repository. Antigravity loads user
//! plugins from `%USERPROFILE%\.gemini\config\plugins\<name>`; `agy plugin install <GitHub URL>`
//! only takes a plugin at a repository root, so `tumr agent setup antigravity --plugin` writes the
//! plugin (built into tumr.exe from `plugins/antigravity`) into that folder instead. Only the
//! plugin's own files are written, and `--remove` deletes only those files.
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::fail;

/// The plugin's files (path inside the plugin folder, content), from `plugins/antigravity`.
pub const FILES: [(&str, &[u8]); 8] = [
    (
        "plugin.json",
        include_bytes!("../../../plugins/antigravity/plugin.json"),
    ),
    (
        "mcp_config.json",
        include_bytes!("../../../plugins/antigravity/mcp_config.json"),
    ),
    (
        "hooks.json",
        include_bytes!("../../../plugins/antigravity/hooks.json"),
    ),
    (
        "rules/tumr-runtime.md",
        include_bytes!("../../../plugins/antigravity/rules/tumr-runtime.md"),
    ),
    (
        "bin/tumr.cmd",
        include_bytes!("../../../plugins/antigravity/bin/tumr.cmd"),
    ),
    (
        "bin/not-installed-mcp.ps1",
        include_bytes!("../../../plugins/antigravity/bin/not-installed-mcp.ps1"),
    ),
    (
        "assets/icon.png",
        include_bytes!("../../../plugins/antigravity/assets/icon.png"),
    ),
    (
        "README.md",
        include_bytes!("../../../plugins/antigravity/README.md"),
    ),
];

/// `%USERPROFILE%\.gemini\config\plugins\tumr`.
#[must_use]
pub fn target() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map(|h| {
            PathBuf::from(h)
                .join(".gemini")
                .join("config")
                .join("plugins")
                .join("tumr")
        })
}

/// A plugin file's path inside `dir`, with Windows separators.
fn at(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(dir.to_path_buf(), |p, part| p.join(part))
}

/// What installing into `dir` would do: (path, "create" | "replace" | "same").
#[must_use]
pub fn plan(dir: &Path) -> Vec<(PathBuf, &'static str)> {
    FILES
        .iter()
        .map(|(rel, bytes)| {
            let p = at(dir, rel);
            let what = match std::fs::read(&p) {
                Ok(have) if have == *bytes => "same",
                Ok(_) => "replace",
                Err(_) => "create",
            };
            (p, what)
        })
        .collect()
}

/// Writes the plugin's files into `dir` (folders as needed).
pub fn install(dir: &Path) -> std::io::Result<()> {
    for (rel, bytes) in FILES {
        let p = at(dir, rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&p, bytes)?;
    }
    Ok(())
}

/// Deletes the plugin's own files from `dir`, then its folders when they are empty (anything
/// else the user put there stays).
pub fn remove(dir: &Path) -> std::io::Result<()> {
    for (rel, _) in FILES {
        match std::fs::remove_file(at(dir, rel)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    for sub in ["rules", "bin", "assets", ""] {
        let _ = std::fs::remove_dir(dir.join(sub)); // only succeeds when empty
    }
    Ok(())
}

/// `tumr agent setup antigravity --plugin [--remove] [--yes] [--dry-run]`.
pub fn run(remove_it: bool, yes: bool, dry_run: bool, ask: impl Fn(&str) -> bool) -> ExitCode {
    let Some(dir) = target() else {
        return fail("cannot find your user folder (USERPROFILE)");
    };
    if remove_it {
        let present: Vec<_> = FILES
            .iter()
            .map(|(r, _)| at(&dir, r))
            .filter(|p| p.exists())
            .collect();
        if present.is_empty() {
            println!(
                "The Antigravity plugin is not installed in {}.",
                dir.display()
            );
            return ExitCode::SUCCESS;
        }
        println!("Removing the Antigravity plugin from {}:", dir.display());
        for p in &present {
            println!("  delete {}", p.display());
        }
        if dry_run {
            println!("\n(dry run: nothing deleted)");
            return ExitCode::SUCCESS;
        }
        if !yes && !ask("Delete these files?") {
            println!("Nothing deleted.");
            return ExitCode::SUCCESS;
        }
        return match remove(&dir) {
            Ok(()) => {
                println!("Removed. Restart Antigravity.");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&format!("could not delete the plugin: {e}")),
        };
    }
    let steps = plan(&dir);
    if steps.iter().all(|(_, w)| *w == "same") {
        println!("The Antigravity plugin in {} is up to date.", dir.display());
        return ExitCode::SUCCESS;
    }
    println!("Installing the Antigravity plugin into {}:", dir.display());
    for (p, what) in steps.iter().filter(|(_, w)| *w != "same") {
        println!("  {what} {}", p.display());
    }
    if dry_run {
        println!("\n(dry run: nothing written)");
        return ExitCode::SUCCESS;
    }
    if !yes && !ask("Write these files?") {
        println!("Nothing written.");
        return ExitCode::SUCCESS;
    }
    match install(&dir) {
        Ok(()) => {
            println!(
                "Installed. Restart Antigravity: it loads the plugin, which connects to the runtime by itself."
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("could not write the plugin: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_files_are_the_plugin_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/antigravity");
        for (rel, bytes) in FILES {
            assert_eq!(std::fs::read(root.join(rel)).unwrap(), bytes, "{rel}");
        }
        // every file of the plugin folder is embedded
        let mut on_disk = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                if e.path().is_dir() {
                    stack.push(e.path());
                } else {
                    on_disk.push(
                        e.path()
                            .strip_prefix(&root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
        on_disk.sort();
        let mut embedded: Vec<String> = FILES.iter().map(|(r, _)| (*r).to_string()).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded);
    }

    #[test]
    fn install_then_remove_leaves_other_files() {
        let dir = std::env::temp_dir().join(format!("tumr-agy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(plan(&dir).iter().all(|(_, w)| *w == "create"));
        install(&dir).unwrap();
        assert!(plan(&dir).iter().all(|(_, w)| *w == "same"));
        std::fs::write(dir.join("rules").join("mine.md"), "the user's own").unwrap();
        remove(&dir).unwrap();
        assert!(!dir.join("plugin.json").exists());
        assert!(
            dir.join("rules").join("mine.md").exists(),
            "a file the user added stays"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
