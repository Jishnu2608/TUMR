//! End-to-end tests of the `tumr` binary against a real `tumr-core` process.
//!
//! Needs `tumr-core.exe` built in the same target folder (the workspace test run builds it).

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const TUMR: &str = env!("CARGO_BIN_EXE_tumr");

fn core_bin() -> PathBuf {
    let p = PathBuf::from(TUMR).with_file_name("tumr-core.exe");
    assert!(
        p.is_file(),
        "build tumr-core first (cargo build --workspace): {}",
        p.display()
    );
    p
}

struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("tumr-cli-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn tumr(&self, args: &[&str]) -> Output {
        Command::new(TUMR)
            .args(args)
            .env("TUMR_HOME", &self.0)
            .env("TUMR_CORE_BIN", core_bin())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.tumr(&["stop"]); // never leave a Core running
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn full_lifecycle_status_start_doctor_stop() {
    let h = Home::new("lifecycle");

    let s = h.tumr(&["status"]);
    assert_eq!(s.status.code(), Some(1), "status when not running exits 1");
    assert!(stdout(&s).contains("not running"));

    let s = h.tumr(&["start"]);
    assert!(
        s.status.success(),
        "start: {}",
        String::from_utf8_lossy(&s.stderr)
    );
    assert!(
        stdout(&s).contains("Runtime Core started"),
        "{}",
        stdout(&s)
    );

    let s = h.tumr(&["start"]);
    assert!(stdout(&s).contains("already running"), "{}", stdout(&s));

    let s = h.tumr(&["status", "--json"]);
    assert!(s.status.success());
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).unwrap();
    assert_eq!(v["running"], true);
    assert_eq!(PathBuf::from(v["data_root"].as_str().unwrap()), h.0);

    let s = h.tumr(&["doctor"]);
    let out = stdout(&s);
    assert!(
        out.contains("Windows 11") && out.contains("Data folder writable"),
        "{out}"
    );

    let s = h.tumr(&["stop"]);
    assert!(s.status.success());
    assert!(stdout(&s).contains("Runtime Core stopped"));

    let s = h.tumr(&["status"]);
    assert_eq!(s.status.code(), Some(1));
}

#[test]
fn doctor_starts_the_core_when_needed() {
    let h = Home::new("doctor-autostart");
    let s = h.tumr(&["doctor", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).expect("doctor --json output");
    assert!(v["checks"].as_array().unwrap().len() >= 4);
    assert_eq!(v["environment"]["readiness"].as_array().unwrap().len(), 5);
    assert!(v["environment"]["host"]["windows_build"].as_u64().unwrap() > 10_000);
    assert!(
        h.tumr(&["status"]).status.success(),
        "Core keeps running after doctor"
    );
}

#[test]
fn plan_for_an_expo_project() {
    let h = Home::new("plan");
    let proj = h.0.join("app");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(
        proj.join("package.json"),
        r#"{"dependencies":{"expo":"~58.0.0","react-native":"0.88.1"}}"#,
    )
    .unwrap();
    let s = h.tumr(&["plan", proj.to_str().unwrap(), "--json"]);
    assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).expect("plan --json output");
    assert_eq!(v["project"]["framework"], "expo");
    assert_eq!(v["plan"]["profile"], "expo-go");
    let text = h.tumr(&["plan", proj.to_str().unwrap()]);
    let out = stdout(&text);
    assert!(
        out.contains("Expo") && out.contains("Nothing was installed"),
        "{out}"
    );
}

#[test]
fn stop_when_not_running_is_ok_and_usage_errors_exit_2() {
    let h = Home::new("misc");
    let s = h.tumr(&["stop"]);
    assert!(s.status.success());
    assert!(stdout(&s).contains("not running"));
    assert_eq!(h.tumr(&["frobnicate"]).status.code(), Some(2));
}

/// TMW-01: wrong use is code 2, no device code 1, `stop` with nothing open code 0.
#[test]
fn mate_commands_end_with_their_codes() {
    let h = Home::new("mate");
    let code = |args: &[&str]| h.tumr(args).status.code();
    assert_eq!(code(&["mate", "start", "Z:/no/such/folder"]), Some(2));
    assert_eq!(code(&["mate", "fly"]), Some(2));
    assert_eq!(code(&["mate", "stop"]), Some(0));
    assert_eq!(code(&["mate", "install", "--apk", "Z:/no.apk"]), Some(2));
    // MATE-082: no code before TUMR Mate has a release
    assert_eq!(code(&["mate", "qr"]), Some(1));
    let o = h.tumr(&["mate", "status", "--json", "--device", "emulator-9998"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert!(v["device"].is_null() && v["device_note"].is_string(), "{v}");
}

/// DEC-031: Claude Code is connected privately for one project by default; nothing with this PC's
/// path reaches `.mcp.json`, other settings stay, and no scope is changed without being asked.
#[test]
fn claude_code_setup_is_local_and_leaves_other_scopes_alone() {
    let h = Home::new("scopes");
    let user = h.0.join("user");
    let (a, b) = (h.0.join("a"), h.0.join("b"));
    for d in [&user, &a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    let claude = user.join(".claude.json");
    let before = "{\n  \"numStartups\": 7,\n  \"mcpServers\": {\n    \"mine\": {\n      \"command\": \"x\"\n    }\n  },\n  \"cost\": 0.30000000000000004\n}\n";
    std::fs::write(&claude, before).unwrap();
    let tumr = |args: &[&str], dir: &PathBuf| {
        let o = Command::new(TUMR)
            .args(args)
            .args(["--project", dir.to_str().unwrap()])
            .env("TUMR_HOME", &h.0)
            .env("TUMR_CORE_BIN", core_bin())
            .env("USERPROFILE", &user)
            .env_remove("CLAUDE_CONFIG_DIR")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        stdout(&o)
    };
    let setup = ["agent", "setup", "claude-code", "--yes"];
    let with = |more: &[&'static str]| [&setup[..], more].concat();
    let read = || std::fs::read_to_string(&claude).unwrap();
    let projects = || {
        let v: serde_json::Value = serde_json::from_str(&read()).unwrap();
        v["projects"].as_object().map_or(0, serde_json::Map::len)
    };

    // default: local, twice the same
    tumr(&setup, &a);
    assert!(!a.join(".mcp.json").exists());
    assert_eq!(projects(), 1);
    assert!(read().contains("0.30000000000000004") && read().contains("\"mine\""));
    let once = read();
    tumr(&setup, &a);
    assert_eq!(read(), once, "a second setup changes nothing");
    tumr(&setup, &b);
    assert_eq!(projects(), 2);

    // project scope is asked for, warns, and leaves the local entry
    let out = tumr(&with(&["--scope", "project"]), &a);
    assert!(
        out.contains("works on no other PC") && out.contains("uses the local entry"),
        "{out}"
    );
    assert!(a.join(".mcp.json").is_file());
    assert_eq!(projects(), 2);

    // removing one of the two keeps the shared hook and the token
    let token = || h.tumr(&["agent", "list"]);
    tumr(&with(&["--remove", "--scope", "project"]), &a);
    assert!(!a.join(".mcp.json").exists());
    assert!(a.join(".claude").join("settings.local.json").is_file());
    // project b still needs the token after a is gone
    tumr(&with(&["--remove"]), &a);
    assert!(!a.join(".claude").exists());
    assert!(stdout(&token()).contains("claude-code"));
    tumr(&with(&["--remove"]), &b);
    assert_eq!(read(), before, "the file is as it was");
    tumr(&with(&["--remove"]), &b);
    assert_eq!(read(), before);

    // an existing project connection is updated where it is
    tumr(&with(&["--scope", "project"]), &b);
    let out = tumr(&setup, &b);
    assert!(out.contains("(project scope)"), "{out}");
    assert_eq!(read(), before);
}

/// TB-43: Claude Code reads everything of the user from `CLAUDE_CONFIG_DIR` when it is set.
#[test]
fn claude_code_setup_follows_its_config_folder() {
    let h = Home::new("configdir");
    let (user, cfg, app) = (h.0.join("user"), h.0.join("cfg"), h.0.join("app"));
    for d in [&user, &cfg, &app] {
        std::fs::create_dir_all(d).unwrap();
    }
    let tumr = |args: &[&str]| {
        let o = Command::new(TUMR)
            .args(["agent", "setup", "claude-code", "--yes", "--project"])
            .arg(&app)
            .args(args)
            .env("TUMR_HOME", &h.0)
            .env("TUMR_CORE_BIN", core_bin())
            .env("USERPROFILE", &user)
            .env("CLAUDE_CONFIG_DIR", &cfg)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
    };
    let user_files = ["settings.json", "skills/tumr-runtime/SKILL.md"];
    tumr(&[]);
    tumr(&["--scope", "user"]);
    let v = std::fs::read_to_string(cfg.join(".claude.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&v).unwrap();
    assert!(v["mcpServers"]["tumr"].is_object());
    assert_eq!(v["projects"].as_object().unwrap().len(), 1);
    assert!(user_files.iter().all(|f| cfg.join(f).is_file()));
    let empty = std::fs::read_dir(&user).unwrap().next().is_none();
    assert!(empty, "nothing in the user folder");
    tumr(&["--remove"]);
    tumr(&["--remove", "--scope", "user"]);
    assert!(!cfg.join(".claude.json").exists());
    assert!(user_files.iter().all(|f| !cfg.join(f).exists()));
}
