//! DEV-007: the product's own adb server on a private port.
//!
//! The port is chosen once per Core start: the configured port (default [`DEFAULT_PORT`]) if it
//! is free or already runs a compatible adb server (ours from an earlier start), otherwise the
//! next such port. Port 5037 is never used. The server is started with `adb -P <port>
//! start-server` in the isolated environment (adb keys go to the managed Android user home) and
//! stopped with `host:kill` on that port only.

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::adb::{self, AdbError};
use crate::PUBLIC_ADB_PORT;

/// Default private port (5037 + 100).
pub const DEFAULT_PORT: u16 = 5137;
/// adb protocol version of current platform-tools.
pub const PROTOCOL: u32 = 41;

/// TB-105: only one part of TUMR ends or starts the server at a time.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A PC this busy lets a healthy server wait for its turn.
const BUSY: f64 = 0.85;

/// What listens on a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Free,
    Adb(u32),
    /// Some other program (or an adb we cannot talk to).
    Other,
}

#[must_use]
pub fn probe(port: u16) -> Probe {
    // Binding is instant; a connect to a closed port takes ~2 s on Windows.
    if TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
        return Probe::Free;
    }
    match adb::server_version(port) {
        Ok(v) => Probe::Adb(v),
        Err(_) => Probe::Other,
    }
}

/// TB-87: whether the adb server still holds its port but has not answered `tries` questions in a
/// row, `pause` apart. A healthy one answers within milliseconds, also while it copies files.
#[must_use]
pub fn is_stuck(port: u16, tries: u32, pause: Duration) -> bool {
    for i in 0..tries {
        if i > 0 {
            std::thread::sleep(pause);
        }
        if adb::server_version(port).is_ok() {
            return false;
        }
    }
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err()
}

/// The process that listens on the local `port`, in the answer of `netstat -ano -p TCP`. The words
/// are translated on some PCs; the foreign address `0.0.0.0:0` marks a listener everywhere.
fn listener(netstat: &str, port: u16) -> Option<u32> {
    netstat.lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let here = w.get(1)?.rsplit(':').next()? == port.to_string();
        (here && w.get(2)?.ends_with(":0")).then(|| w.last()?.parse().ok())?
    })
}

fn quiet(program: &str, args: &[&str]) -> Option<String> {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(0x0800_0000); // no console window
    }
    let out = c.output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// First usable private port from `preferred` (up to 64 tries): free, or a compatible adb.
pub fn choose_port(preferred: u16) -> Result<u16, String> {
    let start = if preferred == PUBLIC_ADB_PORT || preferred == 0 {
        DEFAULT_PORT
    } else {
        preferred
    };
    for port in start..start.saturating_add(64) {
        if port == PUBLIC_ADB_PORT {
            continue;
        }
        match probe(port) {
            Probe::Free => return Ok(port),
            Probe::Adb(v) if v == PROTOCOL => return Ok(port),
            _ => {}
        }
    }
    Err(format!(
        "no free port for the adb server in {start}..{}",
        start.saturating_add(64)
    ))
}

/// The product's adb server.
#[derive(Debug, Clone)]
pub struct AdbServer {
    pub adb_exe: PathBuf,
    pub port: u16,
    /// Isolated child environment (tumr-env recipe, incl. `ANDROID_ADB_SERVER_PORT`).
    pub env: HashMap<String, String>,
}

impl AdbServer {
    #[must_use]
    pub fn new(adb_exe: &Path, port: u16, env: HashMap<String, String>) -> Self {
        Self {
            adb_exe: adb_exe.to_path_buf(),
            port,
            env,
        }
    }

    /// Starts the server if it is not running yet; returns its protocol version.
    pub fn ensure_running(&self) -> Result<u32, String> {
        if self.port == PUBLIC_ADB_PORT {
            return Err("the product never runs its adb server on port 5037".into());
        }
        let _one = ONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match probe(self.port) {
            Probe::Adb(v) => return Ok(v),
            Probe::Other => return Err(format!("port {} is used by another program", self.port)),
            Probe::Free => {}
        }
        if !self.adb_exe.is_file() {
            return Err(format!("adb not found at {}", self.adb_exe.display()));
        }
        // `start-server` forks a background server and returns; its output is not needed and an
        // inherited pipe would keep the caller waiting for the long-lived server.
        let status = Command::new(&self.adb_exe)
            .args(["-P", &self.port.to_string(), "start-server"])
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("cannot start adb: {e}"))?;
        if !status.success() {
            return Err(format!("adb start-server failed ({status})"));
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Ok(v) = adb::server_version(self.port) {
                return Ok(v);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("adb server did not answer within 10 s".into())
    }

    /// TB-87: ends this server when it is stuck: it then answers nobody, `host:kill` included, and
    /// every question about a device waits for its time limit. Only an `adb.exe` on TUMR's own port.
    /// Whether one was ended.
    #[must_use]
    pub fn end_stuck(&self) -> bool {
        if self.port == PUBLIC_ADB_PORT || !is_stuck(self.port, 4, Duration::from_secs(4)) {
            return false;
        }
        // TB-105: under full load it may only be slow; ending it costs every device its connection
        if tumr_platform::process::pc_load(Duration::from_secs(1)) > BUSY
            && !is_stuck(self.port, 8, Duration::from_secs(5))
        {
            return false;
        }
        let _one = ONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(pid) = quiet("netstat", &["-ano", "-p", "TCP"])
            .and_then(|t| listener(&t, self.port))
            .map(|p| p.to_string())
        else {
            return false;
        };
        let _ = quiet(
            "taskkill",
            &["/F", "/PID", &pid, "/FI", "IMAGENAME eq adb.exe"],
        );
        std::thread::sleep(Duration::from_millis(500));
        TcpListener::bind((Ipv4Addr::LOCALHOST, self.port)).is_ok()
            || adb::server_version(self.port).is_ok()
    }

    /// Stops this server (never the one on port 5037).
    pub fn stop(&self) -> Result<(), String> {
        match adb::kill_server(self.port) {
            Ok(()) | Err(AdbError::NotRunning) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::fake::FakeAdb;

    #[test]
    fn probing_and_port_choice() {
        let fake = FakeAdb::start(PROTOCOL, "");
        assert_eq!(probe(fake.port), Probe::Adb(PROTOCOL));
        assert_eq!(
            choose_port(fake.port).unwrap(),
            fake.port,
            "reuses a compatible adb (ours from before)"
        );

        let old = FakeAdb::start(39, "");
        assert_eq!(probe(old.port), Probe::Adb(39));
        assert_ne!(
            choose_port(old.port).unwrap(),
            old.port,
            "skips an incompatible adb"
        );

        let busy = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = busy.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in busy.incoming().flatten() {
                drop(s);
            }
        });
        assert_eq!(probe(p), Probe::Other);
        assert_ne!(choose_port(p).unwrap(), p);
        assert_ne!(choose_port(PUBLIC_ADB_PORT).unwrap(), PUBLIC_ADB_PORT);
    }

    /// TB-87: seen 2026-12-25: the server accepted connections and said nothing for minutes.
    #[test]
    fn a_stuck_server_is_told_from_a_working_and_a_missing_one() {
        let fake = FakeAdb::start(PROTOCOL, "");
        let now = Duration::ZERO;
        assert!(!is_stuck(fake.port, 2, now));
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        assert!(
            is_stuck(port, 1, now),
            "it holds the port and never answers"
        );
        drop(silent);
        assert!(
            !is_stuck(port, 1, now),
            "nobody there: started again elsewhere"
        );
    }

    #[test]
    fn the_listener_on_a_port() {
        let t = "\n  Proto  Local Address  Foreign Address  State  PID\n  TCP    127.0.0.1:51370   0.0.0.0:0   LISTENING   9\n  TCP    127.0.0.1:5137   127.0.0.1:49322   CLOSE_WAIT   7\n  TCP    127.0.0.1:5137   0.0.0.0:0   ABHÖREN   31708\n";
        assert_eq!(listener(t, 5137), Some(31708));
        assert_eq!(listener(t, 5037), None);
    }

    #[test]
    fn running_server_is_reused_and_stopped_only_on_its_port() {
        let fake = FakeAdb::start(PROTOCOL, "");
        let s = AdbServer::new(Path::new("does-not-exist.exe"), fake.port, HashMap::new());
        assert_eq!(s.ensure_running().unwrap(), PROTOCOL, "no start needed");
        s.stop().unwrap();
        assert!(fake.wait_killed());
        let public = AdbServer::new(Path::new("adb.exe"), PUBLIC_ADB_PORT, HashMap::new());
        assert!(public.ensure_running().is_err());
        assert!(public.stop().is_err());
    }
}
