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
                "TUMR Mate speaks version {v} of the link, this TUMR version {PROTOCOL}; update both"
            ),
            Self::Local(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// Mate's answer to `hello`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hello {
    /// Works for one transfer.
    token: String,
    pub android: Option<u64>,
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
            None => rx
                .recv()
                .map_err(|_| no("reading its answer failed".into()))?,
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
        // Mates before version 1 do not name one
        if let Some(other) = v["protocol"].as_u64().filter(|p| *p != PROTOCOL) {
            return Err(LinkError::Version(other));
        }
        let token = v["token"].as_str().unwrap_or_default().to_string();
        if token.is_empty() {
            return Err(LinkError::NoAnswer("it gave no token".into()));
        }
        Ok(Hello {
            token,
            android: v["android"].as_u64(),
        })
    }

    /// [`Self::hello`], repeated while Mate starts.
    ///
    /// # Errors
    /// As [`Self::hello`], after `wait`.
    pub fn wait_ready(&self, wait: Duration) -> Result<Hello, LinkError> {
        let start = Instant::now();
        loop {
            match self.hello() {
                Err(LinkError::NoAnswer(_)) if start.elapsed() < wait => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                other => return other,
            }
        }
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
        if project.engine.needs_file() != file.is_some() {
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
                "entry": if project.engine == Engine::ReactNative { "index" } else { &project.id },
                "component": project.component.as_deref().unwrap_or(&project.name),
                "url": project.url.as_deref().unwrap_or_default(),
            },
        });
        let Some(path) = file else {
            return self.ask(&request, None, OPEN).map(|_| 0);
        };
        let open = || std::fs::File::open(path).map_err(|e| local(path, e));
        let mut hash = Sha256::new();
        let size = std::io::copy(&mut open()?, &mut hash).map_err(|e| local(path, e))?;
        if size == 0 {
            return Err(LinkError::Local(format!("{} is empty", path.display())));
        }
        request["size"] = size.into();
        request["sha256"] = hex(&hash.finalize()).into();
        // never more than announced, also when a build writes the file at this moment; the hash
        // then differs and Mate refuses it
        let mut body = open()?.take(size);
        self.ask(&request, Some(&mut body), OPEN).map(|_| size)
    }

    /// Closes the open project.
    ///
    /// # Errors
    /// Mate does not answer.
    pub fn close(&self) -> Result<(), LinkError> {
        self.ask(&json!({ "cmd": "close" }), None, OPEN).map(|_| ())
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
        assert!(old.hello().is_ok(), "a Mate from before version 1");
        let nobody = Link { adb_port: 1, ..old };
        assert!(matches!(
            nobody.wait_ready(Duration::from_millis(10)),
            Err(LinkError::NoAnswer(_))
        ));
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
