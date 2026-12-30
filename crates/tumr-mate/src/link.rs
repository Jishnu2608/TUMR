//! TB-13: how TUMR hands a project to TUMR Mate (plan §14.3, proven in POC-13).
//!
//! Mate listens on a local socket inside the phone, `<package>.link`, so that a standard and a
//! custom Mate can be on one phone. TUMR reaches it through its adb server; no port is opened on
//! the PC. One request per connection: a line of JSON, then the file if there is one, then one
//! line of JSON back. Mate lets in only adb, gives a token that works for one transfer, and
//! checks the file's SHA-256 before anything is loaded.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The link's version this TUMR speaks.
pub const PROTOCOL: u64 = 1;
const ANSWER: Duration = Duration::from_secs(10);
/// How long a refusal may take before the file follows the request.
const REFUSAL: Duration = Duration::from_millis(300);
/// Sending the file, and Mate closing one project and opening the next.
const OPEN: Duration = Duration::from_secs(90);
/// Closing one takes a moment. Whoever waits longer waits for a Mate that hangs.
const CLOSE: Duration = Duration::from_secs(15);
/// A start that is faster needs no word.
const NOTICED: Duration = Duration::from_secs(1);
/// Mate sends at least an empty line every 15 s while events are read; after this it is gone.
const SILENT: Duration = Duration::from_secs(40);

/// What Mate has to know to open a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// `a-z`, `0-9` and `-`, at most 60 characters ([`project_id`]).
    pub id: String,
    pub name: String,
    pub engine: Engine,
    /// The project's dev server as the phone reaches it (React Native, Expo, web).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// React Native and Expo: the registered component; Kotlin and Java: nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// React Native and Expo: the entry's path on the dev server; default `index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Expo: the project's own app config, JSON as text (MATE-017).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    /// Kotlin and Java: the screen to open, its class name or the last part of it (MATE-117).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// MATE-050: a finished copy that runs without this PC; `entry` is its first file.
    #[serde(default)]
    pub demo: bool,
    /// MATE-139: the engine inside Mate that opens it, [`crate::check::Contents::engine`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sdk: String,
    /// MATE-170: the project's own icon for Mate's list, a small PNG as base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Where the card of a limit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// Over the open project.
    Shown,
    /// The project has ended: on Mate's own screen.
    Ended,
    /// The project is still being opened: ask again.
    Opening,
    /// A person chose to stay before, or another project is open.
    None,
}

/// A project that TUMR installed as its own app (TMW-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnApp {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    pub package: String,
    /// The activity that opens it: `com.x/.MainActivity` or a full class name.
    pub activity: String,
}

/// What runs the project inside Mate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Engine {
    /// Kotlin and Java: the project's debug APK.
    Apk,
    /// Flutter: a ZIP of `build/flutter_assets`.
    Flutter,
    /// React Native and Expo: from the dev server.
    ReactNative,
    /// Web: from the dev server.
    Web,
}

impl Engine {
    /// The name in the link's messages.
    fn wire(self) -> &'static str {
        match self {
            Self::Apk => "apk",
            Self::Flutter => "dart",
            Self::ReactNative => "rn",
            Self::Web => "web",
        }
    }

    /// Whether the project comes as a file (else from its dev server).
    #[must_use]
    pub fn needs_file(self) -> bool {
        matches!(self, Self::Apk | Self::Flutter)
    }
}

/// The same id for the same folder, readable and unique: `my-app-1a2b3c`.
#[must_use]
pub fn project_id(folder: &Path) -> String {
    let name = folder
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().to_lowercase());
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(40).collect();
    let slug = if slug.is_empty() { "project" } else { &slug };
    let hash = hex(&Sha256::digest(
        folder.display().to_string().to_lowercase().as_bytes(),
    ));
    format!("{}-{}", slug.trim_end_matches('-'), &hash[..6])
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Why a request did not work.
#[derive(Debug, PartialEq, Eq)]
pub enum LinkError {
    /// Mate does not listen (not started, or not installed).
    NoAnswer(String),
    /// Mate said no, in its own words.
    Refused(String),
    /// This TUMR and this Mate speak different versions of the link.
    Version(u64),
    /// Something on this PC, such as the file.
    Local(String),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAnswer(e) => write!(f, "TUMR Mate does not answer: {e}"),
            Self::Refused(e) => write!(f, "TUMR Mate: {e}"),
            Self::Version(v) => write!(
                f,
                "{} (it speaks version {v} of the link, TUMR version {PROTOCOL})",
                if *v < PROTOCOL {
                    "the TUMR Mate on this device is older than this TUMR needs: update TUMR Mate"
                } else {
                    "the TUMR Mate on this device is newer than this TUMR: update TUMR"
                }
            ),
            Self::Local(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// What Mate says when a token is not the newest one.
const WRONG_TOKEN: &str = "refused: wrong token";

/// Mate's answer to `hello`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hello {
    /// Works for one transfer.
    token: String,
    /// Mate's own version, such as `0.1.0`.
    pub mate: Option<String>,
    pub android: Option<u64>,
    /// MATE-056: the files of projects Mate has: project id → SHA-256.
    files: std::collections::HashMap<String, String>,
}

/// What happened to the open project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// Its screen exists.
    Opened,
    /// It has drawn its first picture.
    Drawn,
    /// It ended without an error; `text` says why when nobody asked for it.
    Closed,
    /// It ended with an error: `text` is the exception with its stack, or Android's reason.
    Crashed,
    /// It goes on after an error the device's log does not show elsewhere.
    Error,
    /// The user chose on a card.
    Choice,
    /// MATE-140: the user tapped a project whose dev server is off.
    Start,
    /// From a newer Mate.
    #[serde(other)]
    Unknown,
}

/// One line of [`Link::events`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Counts up while Mate runs.
    pub seq: u64,
    /// The device's clock, milliseconds since 1970.
    #[serde(default)]
    pub at: u64,
    #[serde(rename = "event")]
    pub kind: EventKind,
    pub project: String,
    #[serde(default)]
    pub text: String,
}

/// Up to where the events are read. The numbers belong to one `run` of Mate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub run: String,
    pub seq: u64,
}

/// The Mate app of one device.
#[derive(Debug, Clone)]
pub struct Link {
    pub adb_port: u16,
    pub serial: String,
    /// `com.tumr.mate`, or another Mate's package.
    pub package: String,
}

impl Link {
    fn ask(
        &self,
        request: &Value,
        body: Option<&mut dyn Read>,
        timeout: Duration,
    ) -> Result<Value, LinkError> {
        let no = |e: String| LinkError::NoAnswer(e);
        let since = tumr_device::cancel::since_now();
        let service = format!("localabstract:{}.link", self.package);
        let mut s = tumr_device::adb::service(self.adb_port, &self.serial, &service, timeout)
            .map_err(|e| no(e.to_string()))?;
        let back = s.try_clone().map_err(|e| no(e.to_string()))?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = BufReader::new(back).read_line(&mut line).map(|_| line);
            let _ = tx.send(read);
        });
        writeln!(s, "{request}").map_err(|e| no(e.to_string()))?;
        // Mate refuses (a used token, for example) before it reads the file, and closes. Windows
        // throws such an answer away while the file is still going out, so it gets a moment first
        let mut early = None;
        if let Some(b) = body {
            early = rx.recv_timeout(REFUSAL).ok();
            if early.is_none() {
                let _ = std::io::copy(b, &mut s);
            }
        }
        let line = match early {
            Some(l) => l,
            None => loop {
                use std::sync::mpsc::RecvTimeoutError;
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(l) => break l,
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(no("reading its answer failed".into()))
                    }
                    // TB-112: opening a project may take long; Cancel ends the wait
                    Err(RecvTimeoutError::Timeout) if timeout >= OPEN && since.cancelled() => {
                        let _ = s.shutdown(std::net::Shutdown::Both);
                        return Err(no("cancelled".into()));
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
            },
        }
        .map_err(|e| no(e.to_string()))?;
        if line.trim().is_empty() {
            return Err(no("it closed the connection".into()));
        }
        let v: Value =
            serde_json::from_str(&line).map_err(|e| no(format!("unreadable answer ({e})")))?;
        match v["error"].as_str() {
            Some(e) => Err(LinkError::Refused(e.to_string())),
            None => Ok(v),
        }
    }

    /// Asks for a token; also shows that Mate is ready.
    ///
    /// # Errors
    /// Mate does not answer, or speaks another version.
    pub fn hello(&self) -> Result<Hello, LinkError> {
        let v = self.ask(
            &json!({ "cmd": "hello", "protocol": PROTOCOL }),
            None,
            ANSWER,
        )?;
        // the experiments before version 1 do not name one
        let theirs = v["protocol"].as_u64().unwrap_or(0);
        if theirs != PROTOCOL {
            return Err(LinkError::Version(theirs));
        }
        let token = v["token"].as_str().unwrap_or_default().to_string();
        if token.is_empty() {
            return Err(LinkError::NoAnswer("it gave no token".into()));
        }
        Ok(Hello {
            token,
            mate: v["mate"].as_str().map(Into::into),
            android: v["android"].as_u64(),
            files: v["files"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(id, h)| Some((id.clone(), h.as_str()?.to_string())))
                .collect(),
        })
    }

    /// MATE-170: the names and icons of projects, for those that this Mate has: `[{ id, name, icon }]`.
    ///
    /// # Errors
    /// Mate does not run there, or is older than this question ([`LinkError::Refused`]).
    pub fn looks(&self, projects: &Value) -> Result<(), LinkError> {
        let request = json!({ "cmd": "looks", "projects": projects });
        self.ask(&request, None, ANSWER).map(|_| ())
    }

    /// MATE-172: Android asks the person on the device whether Mate shall be uninstalled.
    ///
    /// # Errors
    /// Mate does not answer, is not in front, or is older than this request.
    pub fn leave(&self) -> Result<(), LinkError> {
        self.ask(&json!({ "cmd": "leave" }), None, ANSWER)
            .map(|_| ())
    }

    /// MATE-168: the device's lasting mark, the same one it is paired with over the network, so that
    /// two of the same model on two cables are told apart.
    ///
    /// # Errors
    /// Mate does not run there, or is older than this question.
    pub fn who(&self) -> Result<String, LinkError> {
        let v = self.ask(&json!({ "cmd": "who" }), None, Duration::from_secs(2))?;
        Ok(v["device"].as_str().unwrap_or_default().to_string())
    }

    /// MATE-085: [`Self::hello`], repeated while Mate starts. After a fresh install Android checks
    /// Mate's code first, which takes many seconds; the answer itself says that Mate is ready, no
    /// fixed time does. `starting` is called once when there is no answer within a second.
    ///
    /// # Errors
    /// As [`Self::hello`], after `wait`.
    pub fn wait_ready(&self, wait: Duration, starting: impl FnOnce()) -> Result<Hello, LinkError> {
        let start = Instant::now();
        let mut starting = Some(starting);
        loop {
            match self.hello() {
                Err(LinkError::NoAnswer(_)) if start.elapsed() < wait => {
                    if start.elapsed() >= NOTICED {
                        if let Some(tell) = starting.take() {
                            tell();
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                other => return other,
            }
        }
    }

    /// MATE-124: does `f` with a token. Mate knows only the newest one, so another message of TUMR
    /// (the list of own apps, held back while a phone froze Mate) can take it away in between. Mate
    /// refuses then before it does anything, so `f` is simply done again with a new token.
    ///
    /// # Errors
    /// Those of `f` and of [`Self::hello`].
    pub fn with_token<T>(
        &self,
        mut hello: Hello,
        mut f: impl FnMut(Hello) -> Result<T, LinkError>,
    ) -> Result<T, LinkError> {
        for _ in 0..3 {
            match f(hello) {
                Err(LinkError::Refused(e)) if e == WRONG_TOKEN => hello = self.hello()?,
                other => return other,
            }
        }
        f(hello)
    }

    /// Sends a project, with its file when the engine needs one, and opens it. Returns the bytes
    /// sent. `ok` from Mate means that the project's process runs.
    ///
    /// # Errors
    /// The file cannot be read, or Mate refused (its words are in the error).
    #[allow(clippy::needless_pass_by_value)] // used up: its token works once
    pub fn open(
        &self,
        hello: Hello,
        project: &Project,
        file: Option<&Path>,
    ) -> Result<u64, LinkError> {
        if (project.engine.needs_file() || project.demo) != file.is_some() {
            return Err(LinkError::Local(
                match project.engine {
                    Engine::Apk => "a Kotlin or Java project needs its APK",
                    Engine::Flutter => "a Flutter project needs a ZIP of its build/flutter_assets",
                    Engine::ReactNative | Engine::Web => {
                        "a React Native or web project comes from its dev server, not as a file"
                    }
                }
                .into(),
            ));
        }
        let local = |f: &Path, e: std::io::Error| LinkError::Local(format!("{}: {e}", f.display()));
        let mut request = json!({
            "cmd": "open", "token": hello.token, "size": 0,
            "project": {
                "id": project.id, "name": project.name, "framework": project.engine.wire(),
                // Mate names the project's files and React Native's entry with it
                "demo": project.demo, "sdk": project.sdk,
                "entry": if project.engine == Engine::ReactNative || project.demo {
                    project.entry.as_deref().unwrap_or("index")
                } else {
                    &project.id
                },
                "component": project.component.as_deref().unwrap_or(&project.name),
                "url": project.url.as_deref().unwrap_or_default(),
                "activity": project.activity.as_deref().unwrap_or_default(),
            },
        });
        if let Some(i) = &project.icon {
            request["project"]["icon"] = i.clone().into();
        }
        if let Some(c) = &project.config {
            request["project"]["config"] = c.clone().into();
        }
        let Some(path) = file else {
            return self.ask(&request, None, OPEN).map(|_| 0);
        };
        let open = || std::fs::File::open(path).map_err(|e| local(path, e));
        let mut hash = Sha256::new();
        let size = std::io::copy(&mut open()?, &mut hash).map_err(|e| local(path, e))?;
        if size == 0 {
            return Err(LinkError::Local(format!("{} is empty", path.display())));
        }
        let hash = hex(&hash.finalize());
        // MATE-056: Mate has this very file
        if hello.files.get(&project.id) == Some(&hash) {
            return self.ask(&request, None, OPEN).map(|_| 0);
        }
        request["size"] = size.into();
        request["sha256"] = hash.into();
        // never more than announced, also when a build writes the file at this moment; the hash
        // then differs and Mate refuses it
        let mut body = open()?.take(size);
        self.ask(&request, Some(&mut body), OPEN).map(|_| size)
    }

    /// Shows the card at a limit of a project.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn limit(&self, project: &str, limit: &str, text: &str) -> Result<Card, LinkError> {
        let v = self.ask(
            &json!({ "cmd": "limit", "project": project, "limit": limit, "text": text }),
            None,
            ANSWER,
        )?;
        Ok(match v["card"].as_str() {
            Some("shown") => Card::Shown,
            Some("ended") => Card::Ended,
            Some("opening") => Card::Opening,
            _ => Card::None,
        })
    }

    /// Tells Mate which projects are installed as their own app: always the whole list. `started`:
    /// the id of the project that runs as its own app now, which a tap opens again; `failed`:
    /// the name of a project whose own app was asked for and did not start.
    ///
    /// # Errors
    /// Mate does not answer, or refused.
    #[allow(clippy::needless_pass_by_value)] // used up: its token works once
    pub fn own_apps(
        &self,
        hello: Hello,
        apps: &[OwnApp],
        started: Option<&str>,
        failed: Option<&str>,
    ) -> Result<(), LinkError> {
        let apps: Vec<Value> = apps
            .iter()
            .map(|a| {
                json!({ "id": a.id, "name": a.name, "framework": a.engine.wire(),
                    "package": a.package, "activity": a.activity })
            })
            .collect();
        let request = json!({ "cmd": "full", "token": hello.token, "apps": apps, "started": started, "failed": failed });
        self.ask(&request, None, ANSWER).map(|_| ())
    }

    /// Deletes a project's files and data in Mate.
    ///
    /// # Errors
    /// Mate does not answer, or refused.
    #[allow(clippy::needless_pass_by_value)] // used up: its token works once
    pub fn forget(&self, hello: Hello, project: &str) -> Result<(), LinkError> {
        let request = json!({ "cmd": "forget", "token": hello.token, "project": project });
        self.ask(&request, None, OPEN).map(|_| ())
    }

    /// Reads what happens to the open project, until `each` returns false. `from` continues after
    /// an interruption without a gap (`None`: from now on). `open` gets the id of the project that
    /// is open at the start.
    ///
    /// # Errors
    /// The connection ended: Mate or the device is gone. The cursor says where to go on.
    pub fn events(
        &self,
        from: Option<&Cursor>,
        open: impl FnOnce(Option<&str>),
        each: impl FnMut(Event) -> bool,
    ) -> Result<Cursor, (LinkError, Option<Cursor>)> {
        self.read_events(from, false, open, each)
    }

    /// MATE-140: the same, and Mate knows that a project a person taps is started here
    /// ([`EventKind::Start`], answered with [`Self::starting`]).
    ///
    /// # Errors
    /// The connection ended: Mate or the device is gone.
    pub fn taps(&self, each: impl FnMut(Event) -> bool) -> Result<Cursor, LinkError> {
        self.read_events(None, true, |_| (), each).map_err(|e| e.0)
    }

    /// Answers [`EventKind::Start`]: the project starts, or why it does not.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn starting(&self, project: &str, error: Option<&str>) -> Result<(), LinkError> {
        let request =
            json!({ "cmd": "starting", "project": project, "error": error.unwrap_or_default() });
        self.ask(&request, None, ANSWER).map(|_| ())
    }

    fn read_events(
        &self,
        from: Option<&Cursor>,
        starts: bool,
        open: impl FnOnce(Option<&str>),
        mut each: impl FnMut(Event) -> bool,
    ) -> Result<Cursor, (LinkError, Option<Cursor>)> {
        let no = |e: String| LinkError::NoAnswer(e);
        let mut request = json!({ "cmd": "events" });
        if starts {
            request["starts"] = true.into();
        }
        if let Some(c) = from {
            request["run"] = c.run.clone().into();
            request["since"] = c.seq.into();
        }
        let mut cursor = from.cloned();
        let service = format!("localabstract:{}.link", self.package);
        let connect = || {
            let mut s = tumr_device::adb::service(self.adb_port, &self.serial, &service, SILENT)
                .map_err(|e| no(e.to_string()))?;
            writeln!(s, "{request}").map_err(|e| no(e.to_string()))?;
            Ok(BufReader::new(s))
        };
        let mut lines = connect().map_err(|e| (e, cursor.clone()))?;
        let mut open = Some(open);
        loop {
            let mut line = String::new();
            match lines.read_line(&mut line) {
                Ok(n) if n > 0 => {}
                Ok(_) => return Err((no("it closed the connection".into()), cursor)),
                Err(e) => return Err((no(e.to_string()), cursor)),
            }
            if line.trim().is_empty() {
                continue; // still there
            }
            let v: Value = serde_json::from_str(&line)
                .map_err(|e| (no(format!("unreadable answer ({e})")), cursor.clone()))?;
            if let Some(tell) = open.take() {
                if let Some(e) = v["error"].as_str() {
                    return Err((LinkError::Refused(e.into()), cursor));
                }
                cursor = Some(Cursor {
                    run: v["run"].as_str().unwrap_or_default().into(),
                    seq: v["seq"].as_u64().unwrap_or(0),
                });
                tell(v["open"].as_str());
                continue;
            }
            // a line this TUMR does not understand must not end the reading
            let Ok(e) = serde_json::from_value::<Event>(v) else {
                continue;
            };
            if let Some(c) = &mut cursor {
                c.seq = e.seq;
            }
            if !each(e) {
                break;
            }
        }
        cursor.ok_or_else(|| (no("it said nothing".into()), None))
    }

    /// The id of the project that is open now.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn open_now(&self) -> Result<Option<String>, LinkError> {
        let v = self.ask(&json!({ "cmd": "events" }), None, ANSWER)?;
        Ok(v["open"].as_str().map(str::to_string))
    }

    /// Loads the open project's code again.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn reload(&self) -> Result<(), LinkError> {
        self.ask(&json!({ "cmd": "reload" }), None, ANSWER)
            .map(|_| ())
    }

    /// Closes the open project.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn close(&self) -> Result<(), LinkError> {
        self.ask(&json!({ "cmd": "close" }), None, CLOSE)
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// An adb server with a Mate behind it, as in POC-13: one token per transfer, hash checked.
    fn fake_mate(protocol: Option<u64>) -> (Link, Arc<Mutex<Vec<Value>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link {
            adb_port: l.local_addr().unwrap().port(),
            serial: "emulator-5554".into(),
            package: "com.tumr.mate".into(),
        };
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        std::thread::spawn(move || {
            let mut token: Option<String> = None;
            let mut n = 0;
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s);
                for want in [
                    "host:transport:emulator-5554",
                    "localabstract:com.tumr.mate.link",
                ] {
                    let mut len = [0u8; 4];
                    r.read_exact(&mut len).unwrap();
                    let n = usize::from_str_radix(std::str::from_utf8(&len).unwrap(), 16).unwrap();
                    let mut cmd = vec![0; n];
                    r.read_exact(&mut cmd).unwrap();
                    assert_eq!(String::from_utf8(cmd).unwrap(), want);
                    r.get_mut().write_all(b"OKAY").unwrap();
                }
                let mut asked = String::new();
                r.read_line(&mut asked).unwrap();
                let q: Value = serde_json::from_str(&asked).unwrap();
                if q["cmd"] == "events" {
                    // seen up to 1 in this run: 2 to 4 follow; Mate goes away after them
                    assert_eq!((&q["run"], &q["since"]), (&json!("r1"), &json!(1)));
                    for l in [
                        r#"{"ok":true,"run":"r1","seq":1,"open":"my-app"}"#,
                        "",
                        r#"{"seq":2,"at":5,"event":"drawn","project":"my-app"}"#,
                        r#"{"seq":3,"event":"from-the-future","project":"my-app","more":1}"#,
                        "{}",
                        r#"{"seq":4,"event":"crashed","project":"my-app","text":"boom"}"#,
                    ] {
                        writeln!(r.get_mut(), "{l}").unwrap();
                    }
                    continue;
                }
                let answer = if q["cmd"] == "hello" {
                    n += 1;
                    token = Some(format!("t{n}"));
                    json!({ "token": token, "android": 36, "protocol": protocol })
                } else if token.take().as_deref() != q["token"].as_str() {
                    json!({ "error": "refused: wrong token" })
                } else {
                    let mut body = Vec::new();
                    let size = q["size"].as_u64().unwrap();
                    (&mut r).take(size).read_to_end(&mut body).unwrap();
                    if size > 0 && hex(&Sha256::digest(&body)) != q["sha256"].as_str().unwrap() {
                        json!({ "error": "refused: the file is not the one TUMR announced" })
                    } else {
                        seen.lock().unwrap().push(q);
                        json!({ "ok": true })
                    }
                };
                let _ = writeln!(r.get_mut(), "{answer}");
                // read what still comes, so that a slow test PC cannot lose the answer
                let _ = r.get_mut().shutdown(std::net::Shutdown::Write);
                let _ = std::io::copy(&mut r, &mut std::io::sink());
            }
        });
        (link, opened)
    }

    fn project(engine: Engine) -> Project {
        Project {
            id: "my-app-1a2b3c".into(),
            name: "My App".into(),
            engine,
            url: None,
            component: None,
            entry: None,
            config: None,
            activity: None,
            demo: false,
            sdk: String::new(),
            icon: None,
        }
    }

    #[test]
    fn a_file_is_sent_once_with_its_hash() {
        let (link, opened) = fake_mate(Some(1));
        let f = std::env::temp_dir().join(format!("tumr-link-{}.apk", std::process::id()));
        std::fs::write(&f, vec![7u8; 3_000_000]).unwrap();
        let hello = link.hello().unwrap();
        assert_eq!(hello.android, Some(36));
        let again = hello.clone();
        assert_eq!(
            link.open(hello, &project(Engine::Apk), Some(&f)).unwrap(),
            3_000_000
        );
        assert_eq!(opened.lock().unwrap()[0]["project"]["framework"], "apk");
        // the token worked once
        let e = link
            .open(again, &project(Engine::Apk), Some(&f))
            .unwrap_err();
        assert_eq!(e, LinkError::Refused("refused: wrong token".into()));
        // another message took the token away: a new one is asked for
        let stale = link.hello().unwrap();
        link.hello().unwrap();
        let sent = link.with_token(stale, |h| link.open(h, &project(Engine::Apk), Some(&f)));
        assert_eq!(sent, Ok(3_000_000));
        // no file for a dev server's project, and none missing for the others
        let h = || link.hello().unwrap();
        assert!(matches!(
            link.open(h(), &project(Engine::Web), Some(&f)),
            Err(LinkError::Local(_))
        ));
        assert!(matches!(
            link.open(h(), &project(Engine::Flutter), None),
            Err(LinkError::Local(_))
        ));
        assert_eq!(link.open(h(), &project(Engine::Web), None), Ok(0));
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn another_version_and_no_mate_are_named() {
        let (link, _) = fake_mate(Some(2));
        assert_eq!(link.hello().unwrap_err(), LinkError::Version(2));
        let (old, _) = fake_mate(None);
        assert_eq!(old.hello().unwrap_err(), LinkError::Version(0));
        let says = |v| LinkError::Version(v).to_string();
        assert!(says(0).contains("update TUMR Mate"), "{}", says(0));
        assert!(says(2).contains("update TUMR ("), "{}", says(2));
        let nobody = Link { adb_port: 1, ..old };
        assert!(matches!(
            nobody.wait_ready(Duration::from_millis(10), || panic!("too early")),
            Err(LinkError::NoAnswer(_))
        ));
    }

    /// MATE-085: nobody listens at first, as after a fresh install.
    #[test]
    fn a_mate_that_starts_slowly_is_waited_for_and_said() {
        let (ready, _) = fake_mate(Some(1));
        let front = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link {
            adb_port: front.local_addr().unwrap().port(),
            ..ready.clone()
        };
        let begun = Instant::now();
        std::thread::spawn(move || {
            for mut s in front.incoming().flatten() {
                if begun.elapsed() < Duration::from_millis(1800) {
                    continue; // hung up: Mate's socket does not exist yet
                }
                let mut to = std::net::TcpStream::connect(("127.0.0.1", ready.adb_port)).unwrap();
                let (mut s2, mut to2) = (s.try_clone().unwrap(), to.try_clone().unwrap());
                std::thread::spawn(move || std::io::copy(&mut s2, &mut to2));
                std::thread::spawn(move || std::io::copy(&mut to, &mut s));
            }
        });
        let said = std::cell::Cell::new(0);
        link.wait_ready(Duration::from_secs(20), || said.set(said.get() + 1))
            .unwrap();
        assert_eq!(said.get(), 1);
        assert!(begun.elapsed() < Duration::from_secs(10), "no fixed wait");
    }

    #[test]
    fn events_go_on_where_they_stopped() {
        let (link, _) = fake_mate(Some(1));
        let from = Cursor {
            run: "r1".into(),
            seq: 1,
        };
        let (mut open, mut got) = (None, Vec::new());
        let end = link.events(
            Some(&from),
            |p| open = p.map(str::to_string),
            |e| {
                got.push((e.seq, e.kind, e.text));
                true
            },
        );
        let (e, cursor) = end.unwrap_err();
        assert!(matches!(e, LinkError::NoAnswer(_)), "{e:?}");
        assert_eq!(cursor.unwrap().seq, 4);
        assert_eq!(open.as_deref(), Some("my-app"));
        assert_eq!(
            got,
            [
                (2, EventKind::Drawn, String::new()),
                (3, EventKind::Unknown, String::new()),
                (4, EventKind::Crashed, "boom".into()),
            ]
        );
        let last = link.events(Some(&from), |_| (), |e| e.kind != EventKind::Drawn);
        assert_eq!(last.unwrap().seq, 2);
    }

    #[test]
    fn ids_are_readable_stable_and_different() {
        let id = project_id(Path::new(r"D:\Work\My  App_2 (test)"));
        assert!(id.starts_with("my-app-2-test-") && id.len() == 20, "{id}");
        assert_eq!(id, project_id(Path::new(r"d:\work\my  app_2 (test)")));
        assert_ne!(id, project_id(Path::new(r"D:\Other\My  App_2 (test)")));
        let odd = project_id(Path::new(r"D:\приложение"));
        assert!(odd.starts_with("project-"), "{odd}");
        let long = project_id(Path::new(&format!(r"D:\{}", "a".repeat(90))));
        assert!(long.len() <= 60);
    }
}
