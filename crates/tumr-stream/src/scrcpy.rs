//! USB-302 (DEC-008, USB-D3): the phone frame source. TUMR's own client for scrcpy-server, an
//! Apache-2.0 helper that runs on the phone (pushed through adb, started with `app_process`):
//! H.264 from the phone's hardware encoder to the preview window, input back. The protocol is
//! internal to scrcpy and changes between versions, so exactly one server file is accepted
//! ([`VERSION`], [`SHA256`]) and a version mismatch reported by the server is refused.
//!
//! Audio is never forwarded (`audio=false`): the phone keeps playing its own sound (USB-D3). No
//! phone setting is changed. Stopping a [`Session`] ends the server and removes the adb forward;
//! the server deletes its own file from the phone (`cleanup=true`).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sha2::Digest;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

/// The scrcpy-server version this client speaks.
pub const VERSION: &str = "5.0.1";
/// SHA-256 of `scrcpy-server-v5.0.1` (GitHub release of Genymobile/scrcpy).
pub const SHA256: &str = "764eb6f79811d5211fe9df341120882ba9994c7a61b897d7bf3fb662e53bc536";
/// Where the file comes from (official release; checked against [`SHA256`]).
pub const URL: &str =
    "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-server-v5.0.1";
/// File name in TUMR's downloads folder.
pub const FILE_NAME: &str = "scrcpy-server-v5.0.1";
/// Longest side of the stream (the window scales it).
pub const MAX_SIZE: u32 = 1920;
const REMOTE_PATH: &str = "/data/local/tmp/tumr-scrcpy-server.jar";

/// How to reach a phone through TUMR's adb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneSource {
    pub adb_exe: PathBuf,
    pub adb_port: u16,
    /// The phone's adb serial (Core-internal; never sent to the window).
    pub serial: String,
    /// The verified scrcpy-server file on the PC.
    pub server_file: PathBuf,
}

/// Whether `path` is exactly the pinned server file.
#[must_use]
pub fn file_ok(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|b| format!("{:x}", sha2::Sha256::digest(&b)) == SHA256)
}

/// One packet of the video stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Video {
    /// The screen size changed (start, rotation): width, height of the stream.
    Size(u32, u32),
    /// H.264 (Annex B): codec config, or a frame.
    Packet {
        config: bool,
        key: bool,
        pts: u64,
        data: Vec<u8>,
    },
}

/// A running scrcpy-server with its sockets.
#[derive(Debug)]
pub struct Session {
    video: TcpStream,
    control: TcpStream,
    child: Child,
    src: PhoneSource,
    forward_port: u16,
    /// Set when the server said its version does not match.
    pub mismatch: Arc<AtomicBool>,
    /// USB-304: set when the phone refused injected input (e.g. Xiaomi without "USB debugging
    /// (Security settings)": `INJECT_EVENTS`).
    pub input_blocked: Arc<AtomicBool>,
}

fn adb(src: &PhoneSource) -> Command {
    let mut c = Command::new(&src.adb_exe);
    c.args(["-P", &src.adb_port.to_string(), "-s", &src.serial]);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        // no console window flashes up
        c.creation_flags(0x0800_0000);
    }
    c
}

async fn adb_out(src: &PhoneSource, args: &[&str]) -> Result<String, String> {
    let out = adb(src)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("adb: {e}"))?;
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// A free local port for the adb forward.
fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| e.to_string())
}

/// 8 hex characters for the socket name.
fn scid() -> String {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    let v = u32::from_be_bytes(b) & 0x7fff_ffff;
    format!("{v:08x}")
}

/// The server's command line (exact version; audio off; no settings changed).
#[must_use]
pub fn server_command(version: &str, scid: &str, max_size: u32) -> String {
    format!(
        "CLASSPATH={REMOTE_PATH} app_process / com.genymobile.scrcpy.Server {version} \
         scid={scid} log_level=info tunnel_forward=true audio=false control=true cleanup=true \
         video_codec=h264 max_size={max_size} video_bit_rate=8000000 max_fps=60 \
         show_touches=false stay_awake=false power_off_on_close=false"
    )
}

impl Session {
    /// Pushes and starts the server, connects the video and control sockets.
    ///
    /// # Errors
    /// The file is not the pinned one, adb fails, the server refuses (version mismatch) or does
    /// not answer within ~12 s.
    pub async fn start(src: PhoneSource, max_size: u32) -> Result<Self, String> {
        Self::start_as(src, max_size, VERSION).await
    }

    /// Like [`Self::start`], telling the server another client version (only to test the
    /// mismatch refusal).
    ///
    /// # Errors
    /// See [`Self::start`].
    #[allow(clippy::too_many_lines)] // push, forward, start, connect with retries, in order
    pub async fn start_as(src: PhoneSource, max_size: u32, version: &str) -> Result<Self, String> {
        if !file_ok(&src.server_file) {
            return Err(format!(
                "{} is not scrcpy-server {VERSION} (its SHA-256 differs); TUMR uses only that exact version",
                src.server_file.display()
            ));
        }
        let file = src.server_file.display().to_string();
        let pushed = adb_out(&src, &["push", &file, REMOTE_PATH]).await?;
        if !pushed.contains("pushed") && !pushed.contains("1 file") {
            return Err(format!(
                "copying the preview helper to the phone failed: {}",
                pushed.trim()
            ));
        }
        let id = scid();
        let port = free_port()?;
        let fwd = adb_out(
            &src,
            &[
                "forward",
                &format!("tcp:{port}"),
                &format!("localabstract:scrcpy_{id}"),
            ],
        )
        .await?;
        if fwd.to_lowercase().contains("error") {
            return Err(format!("adb forward failed: {}", fwd.trim()));
        }
        let mut child = adb(&src)
            .args(["shell", &server_command(version, &id, max_size)])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("cannot start the preview helper: {e}"))?;
        let mismatch = Arc::new(AtomicBool::new(false));
        let input_blocked = Arc::new(AtomicBool::new(false));
        for pipe in [
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let mm = mismatch.clone();
            let ib = input_blocked.clone();
            tokio::spawn(async move {
                let mut lines = tokio::io::BufReader::new(pipe).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    if l.contains("does not match") {
                        mm.store(true, Ordering::SeqCst);
                    }
                    if input_refused(&l) {
                        ib.store(true, Ordering::SeqCst);
                    }
                }
            });
        }
        let mut s = Self {
            // replaced below
            video: TcpStream::connect(("127.0.0.1", port))
                .await
                .map_err(|e| e.to_string())?,
            control: TcpStream::connect(("127.0.0.1", port))
                .await
                .map_err(|e| e.to_string())?,
            child,
            src,
            forward_port: port,
            mismatch,
            input_blocked,
        };
        // the forward accepts before the server listens: retry until the server's dummy byte
        for _ in 0..60 {
            if s.mismatch.load(Ordering::SeqCst) {
                return Err(format!(
                    "the phone's preview helper and TUMR are different scrcpy versions; TUMR only talks to scrcpy-server {VERSION}"
                ));
            }
            let mut b = [0u8; 1];
            if let Ok(Ok(_)) =
                tokio::time::timeout(Duration::from_millis(200), s.video.read_exact(&mut b)).await
            {
                let _ = s.video.set_nodelay(true);
                let _ = s.control.set_nodelay(true);
                let mut name = [0u8; 64];
                s.video
                    .read_exact(&mut name)
                    .await
                    .map_err(|e| e.to_string())?;
                let codec = s.video.read_u32().await.map_err(|e| e.to_string())?;
                if codec != 0x6832_3634 {
                    return Err(format!("unexpected video codec 0x{codec:08x}"));
                }
                return Ok(s);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            if let (Ok(v), Ok(c)) = (
                TcpStream::connect(("127.0.0.1", port)).await,
                TcpStream::connect(("127.0.0.1", port)).await,
            ) {
                s.video = v;
                s.control = c;
            }
        }
        if s.mismatch.load(Ordering::SeqCst) {
            return Err(format!(
                "the phone's preview helper and TUMR are different scrcpy versions; TUMR only talks to scrcpy-server {VERSION}"
            ));
        }
        Err(
            "the phone's preview helper did not answer (is the phone unlocked and connected?)"
                .into(),
        )
    }

    /// USB-304: whether the phone refused input so far (shared flag).
    #[must_use]
    pub fn input_blocked(&self) -> Arc<AtomicBool> {
        self.input_blocked.clone()
    }

    /// Splits into the video reader and the control writer; the guard ends the server on drop.
    #[must_use]
    pub fn split(self) -> (VideoReader, ControlWriter, Guard) {
        (
            VideoReader { s: self.video },
            ControlWriter { s: self.control },
            Guard {
                child: Some(self.child),
                src: self.src,
                forward_port: self.forward_port,
            },
        )
    }
}

/// Reads [`Video`] packets.
#[derive(Debug)]
pub struct VideoReader {
    s: TcpStream,
}

impl VideoReader {
    /// The next packet (`Err` when the stream ended).
    ///
    /// # Errors
    /// The connection closed.
    pub async fn next(&mut self) -> Result<Video, String> {
        let mut hdr = [0u8; 12];
        self.s
            .read_exact(&mut hdr)
            .await
            .map_err(|e| e.to_string())?;
        Ok(match parse_header(&hdr) {
            Header::Size(w, h) => Video::Size(w, h),
            Header::Packet {
                config,
                key,
                pts,
                len,
            } => {
                let mut data = vec![0u8; len];
                self.s
                    .read_exact(&mut data)
                    .await
                    .map_err(|e| e.to_string())?;
                Video::Packet {
                    config,
                    key,
                    pts,
                    data,
                }
            }
        })
    }
}

/// A 12-byte scrcpy video header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    Size(u32, u32),
    Packet {
        config: bool,
        key: bool,
        pts: u64,
        len: usize,
    },
}

/// Parses a 12-byte header (session meta when the top bit is set).
#[must_use]
pub fn parse_header(hdr: &[u8; 12]) -> Header {
    if hdr[0] & 0x80 != 0 {
        let w = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
        let h = u32::from_be_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
        return Header::Size(w, h);
    }
    let ptsf = u64::from_be_bytes([
        hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7],
    ]);
    Header::Packet {
        config: ptsf & (1 << 62) != 0,
        key: ptsf & (1 << 61) != 0,
        pts: ptsf & ((1u64 << 61) - 1),
        len: u32::from_be_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize,
    }
}

/// Writes control messages.
#[derive(Debug)]
pub struct ControlWriter {
    s: TcpStream,
}

impl ControlWriter {
    /// # Errors
    /// The connection closed.
    pub async fn send(&mut self, msg: &[u8]) -> Result<(), String> {
        self.s.write_all(msg).await.map_err(|e| e.to_string())
    }
}

/// Ends the server and removes the forward when dropped (USB-303: nothing left behind).
#[derive(Debug)]
pub struct Guard {
    child: Option<Child>,
    src: PhoneSource,
    forward_port: u16,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.start_kill();
        }
        let mut cmd = std::process::Command::new(&self.src.adb_exe);
        cmd.args([
            "-P",
            &self.src.adb_port.to_string(),
            "-s",
            &self.src.serial,
            "forward",
            "--remove",
            &format!("tcp:{}", self.forward_port),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = cmd.status();
    }
}

// ---- control messages (scrcpy 5.0.1 layout, big-endian) -----------------------------------

/// USB-304: a server log line saying the phone refused injected input.
#[must_use]
pub fn input_refused(line: &str) -> bool {
    line.contains("INJECT_EVENTS")
        || (line.contains("inject") && (line.contains("Exception") || line.contains("denied")))
}

/// USB-304: what the phone is told for a window touch: the first contact of a finger is a down,
/// further ones are moves, pressure 0 is the up. `pressed` holds the fingers that are down.
pub fn touch_action<S: std::hash::BuildHasher>(
    pressed: &mut std::collections::HashSet<i32, S>,
    id: i32,
    pressure: i32,
) -> u8 {
    if pressure > 0 {
        if pressed.insert(id) {
            ACTION_DOWN
        } else {
            ACTION_MOVE
        }
    } else {
        pressed.remove(&id);
        ACTION_UP
    }
}

/// USB-306: why the phone's picture is black, when the phone says so: a protected (secure)
/// window, a biometric prompt, or the screen is off. `None`: nothing found (DRM video, or a
/// really black screen). TUMR never works around a protection.
pub async fn black_reason(src: &PhoneSource) -> Option<String> {
    let out = adb_out(
        src,
        &["shell", "dumpsys power | grep -m1 mWakefulness=; dumpsys window | grep mCurrentFocus=; dumpsys window windows | grep -E 'Window #|fl='"],
    )
    .await
    .ok()?;
    protection_from_dumpsys(&out)
}

/// The text behind [`black_reason`] (testable without a phone).
#[must_use]
pub fn protection_from_dumpsys(out: &str) -> Option<String> {
    if out.lines().any(|l| {
        let t = l.trim();
        t.starts_with("mWakefulness=") && !t.ends_with("Awake")
    }) {
        return Some("The phone's screen is off: wake the phone to see it here.".into());
    }
    // one focus line per display (Android 14+): the first one that is not `null`
    let focus = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("mCurrentFocus="))
        .find(|f| *f != "null")
        .unwrap_or("")
        .to_string();
    if focus.contains("BiometricPrompt")
        || focus.contains("AuthContainer")
        || focus.contains("Biometric")
    {
        return Some(
            "A fingerprint or face prompt is open: Android hides it from screen capture. Answer it on the phone."
                .into(),
        );
    }
    // the focused window's flags: the `fl=` line after its `Window #` header
    let name = tumr_device::anr::window_name(&focus).unwrap_or("");
    if !name.is_empty() {
        let mut in_focus = false;
        for l in out.lines() {
            let t = l.trim();
            if t.starts_with("Window #") {
                in_focus = t.contains(name);
            } else if in_focus && t.contains("fl=") {
                if t.split_whitespace()
                    .any(|w| w == "SECURE" || w.ends_with("|SECURE") || w.contains("SECURE|"))
                {
                    return Some(format!(
                        "This screen is protected by its app ({}): Android shows it black in any screen capture, so the preview cannot show it. Use the phone itself here; TUMR does not get around this.",
                        name.split('/').next().unwrap_or(name)
                    ));
                }
                break;
            }
        }
    }
    None
}

/// Android touch actions.
pub const ACTION_DOWN: u8 = 0;
pub const ACTION_UP: u8 = 1;
pub const ACTION_MOVE: u8 = 2;

/// A touch at stream coordinates (`size` = the stream size the coordinates refer to).
#[must_use]
pub fn touch(action: u8, pointer: u64, x: i32, y: i32, size: (u32, u32)) -> Vec<u8> {
    let mut m = Vec::with_capacity(32);
    m.push(2);
    m.push(action);
    m.extend_from_slice(&pointer.to_be_bytes());
    m.extend_from_slice(&x.to_be_bytes());
    m.extend_from_slice(&y.to_be_bytes());
    m.extend_from_slice(&u16::try_from(size.0).unwrap_or(u16::MAX).to_be_bytes());
    m.extend_from_slice(&u16::try_from(size.1).unwrap_or(u16::MAX).to_be_bytes());
    let pressure: u16 = if action == ACTION_UP { 0 } else { 0xffff };
    m.extend_from_slice(&pressure.to_be_bytes());
    m.extend_from_slice(&0i32.to_be_bytes()); // action button
    m.extend_from_slice(&0i32.to_be_bytes()); // buttons
    m
}

/// An Android key event (`down` then `up` for a press).
#[must_use]
pub fn key(code: i32, down: bool) -> Vec<u8> {
    let mut m = Vec::with_capacity(14);
    m.push(0);
    m.push(u8::from(!down));
    m.extend_from_slice(&code.to_be_bytes());
    m.extend_from_slice(&0i32.to_be_bytes()); // repeat
    m.extend_from_slice(&0i32.to_be_bytes()); // meta state
    m
}

/// Text typed into the focused field.
#[must_use]
pub fn text(t: &str) -> Vec<u8> {
    let b = t.as_bytes();
    let b = &b[..b.len().min(300)];
    let mut m = Vec::with_capacity(5 + b.len());
    m.push(1);
    m.extend_from_slice(&u32::try_from(b.len()).unwrap_or(0).to_be_bytes());
    m.extend_from_slice(b);
    m
}

/// A scroll at stream coordinates; `dy` > 0 scrolls up (content moves down).
#[must_use]
pub fn scroll(x: i32, y: i32, size: (u32, u32), dy: i32) -> Vec<u8> {
    let mut m = Vec::with_capacity(21);
    m.push(3);
    m.extend_from_slice(&x.to_be_bytes());
    m.extend_from_slice(&y.to_be_bytes());
    m.extend_from_slice(&u16::try_from(size.0).unwrap_or(u16::MAX).to_be_bytes());
    m.extend_from_slice(&u16::try_from(size.1).unwrap_or(u16::MAX).to_be_bytes());
    m.extend_from_slice(&0i16.to_be_bytes());
    let v: i16 = match dy.signum() {
        1 => 0x4000,
        -1 => -0x4000,
        _ => 0,
    };
    m.extend_from_slice(&v.to_be_bytes());
    m.extend_from_slice(&0i32.to_be_bytes()); // buttons
    m
}

/// Ask for a fresh key frame (a new window joined).
#[must_use]
pub fn reset_video() -> Vec<u8> {
    vec![17]
}

/// Android key code of a W3C key name the window sends (`None`: not a key the phone gets).
#[must_use]
pub fn keycode(name: &str) -> Option<i32> {
    Some(match name {
        "GoBack" => 4,
        "GoHome" => 3,
        "AppSwitch" => 187,
        "Power" => 26,
        "AudioVolumeUp" => 24,
        "AudioVolumeDown" => 25,
        "Enter" => 66,
        "Backspace" => 67,
        "Delete" => 112,
        "Tab" => 61,
        "Escape" => 111,
        "ArrowUp" => 19,
        "ArrowDown" => 20,
        "ArrowLeft" => 21,
        "ArrowRight" => 22,
        "Home" => 122,
        "End" => 123,
        "PageUp" => 92,
        "PageDown" => 93,
        _ => return None,
    })
}

/// USB-303 fallback: one PNG of the phone's screen (`adb exec-out screencap -p`).
///
/// # Errors
/// adb failed or returned no image.
pub async fn screencap(src: &PhoneSource) -> Result<Vec<u8>, String> {
    let out = adb(src)
        .args(["exec-out", "screencap", "-p"])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.stdout.starts_with(b"\x89PNG") {
        Ok(out.stdout)
    } else {
        Err("the phone returned no screenshot".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        let mut h = [0u8; 12];
        h[0] = 0x80;
        h[4..8].copy_from_slice(&586u32.to_be_bytes());
        h[8..12].copy_from_slice(&1280u32.to_be_bytes());
        assert_eq!(parse_header(&h), Header::Size(586, 1280));
        let ptsf: u64 = (1 << 62) | 0x4d2;
        let mut p = [0u8; 12];
        p[..8].copy_from_slice(&ptsf.to_be_bytes());
        p[8..].copy_from_slice(&42u32.to_be_bytes());
        assert_eq!(
            parse_header(&p),
            Header::Packet {
                config: true,
                key: false,
                pts: 0x4d2,
                len: 42
            }
        );
    }

    #[test]
    fn control_messages_match_scrcpy_5_0_1() {
        let t = touch(ACTION_DOWN, 0, 83, 734, (586, 1280));
        assert_eq!(t.len(), 32);
        assert_eq!(&t[..2], &[2, 0]);
        assert_eq!(&t[10..14], &83i32.to_be_bytes());
        assert_eq!(&t[18..20], &586u16.to_be_bytes());
        assert_eq!(&t[22..24], &0xffffu16.to_be_bytes());
        assert_eq!(&touch(ACTION_UP, 0, 0, 0, (1, 1))[22..24], &[0, 0]);
        assert_eq!(key(4, true), vec![0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(text("hi"), vec![1, 0, 0, 0, 2, b'h', b'i']);
        assert_eq!(scroll(1, 2, (10, 20), -120).len(), 21);
        assert_eq!(keycode("GoBack"), Some(4));
        assert_eq!(keycode("Shift"), None);
    }

    #[test]
    fn server_command_is_pinned_and_quiet() {
        let c = server_command(VERSION, "0badc0de", 1920);
        for want in [
            "Server 5.0.1",
            "audio=false",
            "control=true",
            "cleanup=true",
            "show_touches=false",
            "max_size=1920",
        ] {
            assert!(c.contains(want), "{want}: {c}");
        }
        // tumr-guard: allow — a test that the command is absent
        for never in ["settings put", "power_off_on_close=true"] {
            assert!(!c.contains(never));
        }
    }

    #[test]
    fn touches_become_down_move_up_per_finger() {
        let mut p = std::collections::HashSet::new();
        assert_eq!(touch_action(&mut p, 0, 1), ACTION_DOWN);
        assert_eq!(touch_action(&mut p, 0, 1), ACTION_MOVE, "a drag");
        assert_eq!(touch_action(&mut p, 1, 1), ACTION_DOWN, "a second finger");
        assert_eq!(touch_action(&mut p, 0, 0), ACTION_UP);
        assert_eq!(
            touch_action(&mut p, 0, 1),
            ACTION_DOWN,
            "a new tap after the up"
        );
        assert!(input_refused("java.lang.SecurityException: Injecting input events requires the caller (or the source of the instrumentation, if any) to have the INJECT_EVENTS permission."));
        assert!(!input_refused("INFO: Device: [OnePlus] CPH2745"));
    }

    #[test]
    fn why_the_picture_is_black() {
        let secure = "  mWakefulness=Awake\n  mCurrentFocus=null\n  mCurrentFocus=Window{3a1 u0 com.android.chrome/org.chromium.chrome.browser.ChromeTabbedActivity}\n  Window #12 Window{3a1 u0 com.android.chrome/org.chromium.chrome.browser.ChromeTabbedActivity}:\n    mAttrs={(0,0)(fillxfill) ty=BASE_APPLICATION fl=LAYOUT_IN_SCREEN SECURE HARDWARE_ACCELERATED}\n";
        let r = protection_from_dumpsys(secure).unwrap();
        assert!(
            r.contains("protected") && r.contains("com.android.chrome"),
            "{r}"
        );
        // vivo writes more behind the window's name (TB-51)
        let vivo = secure.replace("ChromeTabbedActivity}\n", "ChromeTabbedActivity type=1}\n");
        assert_eq!(protection_from_dumpsys(&vivo), Some(r));
        let bio = "  mWakefulness=Awake\n  mCurrentFocus=Window{9 u0 BiometricPrompt}\n";
        assert!(protection_from_dumpsys(bio)
            .unwrap()
            .contains("fingerprint or face"));
        let off = "  mWakefulness=Asleep\n";
        assert!(protection_from_dumpsys(off)
            .unwrap()
            .contains("screen is off"));
        let plain = "  mWakefulness=Awake\n  mCurrentFocus=Window{1 u0 com.x/.Main}\n  Window #3 Window{1 u0 com.x/.Main}:\n    mAttrs={ fl=LAYOUT_IN_SCREEN HARDWARE_ACCELERATED}\n";
        assert_eq!(protection_from_dumpsys(plain), None);
    }

    #[test]
    fn only_the_pinned_file() {
        let dir = std::env::temp_dir().join(format!("tumr-scrcpy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, b"not the server").unwrap();
        assert!(!file_ok(&f));
        assert!(!file_ok(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
