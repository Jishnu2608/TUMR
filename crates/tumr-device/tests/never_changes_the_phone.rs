//! USB-505 / USB-506 / USB-D5: TUMR's own code never sends a device command that grants or
//! revokes permissions, changes settings, records the screen or sound, or reads biometric
//! records. Scans every Rust and TypeScript source in the repository; a hit fails the build
//! unless a `tumr-guard: allow` note within three lines says why (emulator-only code, tests
//! asserting a command is absent).

use std::path::{Path, PathBuf};

/// Each forbidden command, built at run time so this file never matches itself.
fn forbidden() -> Vec<(String, &'static str)> {
    let j = |a: &str, b: &str| format!("{a} {b}");
    vec![
        (j("pm", "grant"), "USB-D5: TUMR never grants permissions"),
        (j("pm", "revoke"), "USB-D5: TUMR never revokes permissions"),
        (
            j("appops", "set"),
            "USB-D5: TUMR never changes app operations",
        ),
        (j("settings", "put"), "TUMR never changes phone settings"),
        (
            j("cmd", "sensor_privacy"),
            "TUMR never flips privacy switches",
        ),
        (j("svc", "wifi"), "TUMR never switches radios"),
        // USB-702
        (
            "setprop ".to_string(),
            "TUMR never changes system properties",
        ),
        (j("su", "-c"), "TUMR never uses root"),
        (j("adb", "root"), "TUMR never restarts adb as root"),
        (
            "remount".to_string(),
            "TUMR never remounts system partitions",
        ),
        (j("wm", "size"), "display overrides are for emulators only"),
        (
            j("wm", "density"),
            "display overrides are for emulators only",
        ),
        (j("svc", "bluetooth"), "TUMR never switches radios"),
        (j("cmd", "bluetooth_manager"), "TUMR never switches radios"),
        (
            j("dumpsys", "fingerprint"),
            "USB-506: biometric records are never read",
        ),
        (
            j("dumpsys", "face"),
            "USB-506: biometric records are never read",
        ),
        (
            "screenrecord".to_string(),
            "USB-506: the screen is never recorded",
        ),
        (
            format!("audio={}", "true"),
            "USB-D3 / USB-506: phone sound is never captured",
        ),
    ]
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if !matches!(name, "target" | "node_modules" | "dist" | "build" | ".git") {
                sources(&p, out);
            }
        } else if p
            .extension()
            .is_some_and(|x| x == "rs" || x == "ts" || x == "tsx")
        {
            out.push(p);
        }
    }
}

#[test]
fn no_code_changes_the_phone_or_reads_private_records() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut files = Vec::new();
    for top in ["crates", "apps"] {
        sources(&root.join(top), &mut files);
    }
    assert!(files.len() > 50, "scan found only {} files", files.len());
    let me = Path::new(file!()).file_name().unwrap();
    let mut hits = Vec::new();
    for f in files.iter().filter(|f| f.file_name() != Some(me)) {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            // an allowed use says why on this line, the line above or its doc comment block
            let marker = ["tumr-guard", ": allow"].concat();
            if (n.saturating_sub(3)..=n).any(|i| lines[i].contains(&marker)) {
                continue;
            }
            // comments may name what TUMR never does
            if code.starts_with("//") || code.starts_with('*') || code.starts_with("/*") {
                continue;
            }
            for (cmd, why) in forbidden() {
                // `wm size` / `wm density` alone read the screen; only a value or `reset` sets it
                let sets = |l: &str| {
                    l.match_indices(&cmd).any(|(i, _)| {
                        let rest = &l[i + cmd.len()..];
                        rest.starts_with(" reset")
                            || rest.starts_with(" {")
                            || rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
                    })
                };
                let hit = if cmd.starts_with("wm ") {
                    sets(line)
                } else {
                    line.contains(&cmd)
                };
                if hit {
                    hits.push(format!("{}:{}: `{cmd}` — {why}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "forbidden device commands:\n{}",
        hits.join("\n")
    );
}
