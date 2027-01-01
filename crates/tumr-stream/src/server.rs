//! PRV-008 / PRV-010: the preview server.
//!
//! One server per Core (127.0.0.1, random port). The Core tells it which emulator to show
//! ([`PreviewServer::set_target`]); every connected window follows device switches. Each window
//! gets frames at its own canvas size (the emulator scales them) and sends input back.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::{http, Message};
use tumr_device::grpc::Emulator;

use crate::protocol::{self, ClientMsg, Hello};
use crate::stats::{Report, Stats};

/// The emulator a preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub serial: String,
    pub grpc_port: u16,
    pub grpc_token: Option<String>,
    /// Screen size in device pixels.
    pub width: u32,
    pub height: u32,
    /// AUD-P1-42/43: the part of the screen shown (x, y, width, height), when a foldable is
    /// closed on its cover screen; touches are offset into it.
    pub view: Option<(u32, u32, u32, u32)>,
    /// USB-302: a phone (scrcpy source) instead of an emulator; `serial` above is then the
    /// phone's opaque ID shown to the window.
    pub phone: Option<crate::scrcpy::PhoneSource>,
}

/// How long a handed-out token stays valid before it is used.
pub const TOKEN_TTL: Duration = Duration::from_secs(300);

/// Browser origins allowed to connect (the desktop app; Vite while developing the UI).
pub const ORIGINS: &[&str] = &[
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
    "http://127.0.0.1:27300",
    "http://localhost:27300",
];

#[derive(Debug)]
struct Inner {
    /// token → (may send input, expires)
    tokens: Mutex<HashMap<String, (bool, Instant)>>,
    target: watch::Sender<Option<Target>>,
    stats: Mutex<Stats>,
    clients: AtomicUsize,
}

/// The preview server. Cloning shares it.
#[derive(Debug, Clone)]
pub struct PreviewServer {
    port: u16,
    inner: Arc<Inner>,
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(0))
}

fn us(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// 32 hex characters from the OS random source.
fn token() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b.iter().fold(String::with_capacity(32), |mut s, x| {
        use std::fmt::Write as _;
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// Query value of `key` in `a=1&b=2`.
fn query<'a>(q: &'a str, key: &str) -> Option<&'a str> {
    q.split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// Whether a browser origin may connect (`None`: not a browser, e.g. a test client). VS Code
/// web views (the extension's Mobile Preview panel, VSC-001) have a `vscode-webview://<id>`
/// origin that no web page can claim.
#[must_use]
pub fn origin_allowed(origin: Option<&str>) -> bool {
    origin.is_none_or(|o| {
        ORIGINS.contains(&o)
            || o.strip_prefix("vscode-webview://").is_some_and(|id| {
                !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
    })
}

impl PreviewServer {
    /// Starts listening on 127.0.0.1 (random port) on the current Tokio runtime.
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let (target, _) = watch::channel(None);
        let inner = Arc::new(Inner {
            tokens: Mutex::new(HashMap::new()),
            target,
            stats: Mutex::new(Stats::default()),
            clients: AtomicUsize::new(0),
        });
        let i2 = inner.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                tokio::spawn(handle(s, i2.clone()));
            }
        });
        Ok(Self { port, inner })
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The emulator to show (`None`: no device; windows show "waiting").
    pub fn set_target(&self, t: Option<Target>) {
        self.inner.target.send_if_modified(|cur| {
            if *cur == t {
                false
            } else {
                *cur = t;
                true
            }
        });
    }

    #[must_use]
    pub fn target(&self) -> Option<Target> {
        self.inner.target.borrow().clone()
    }

    /// A single-use connection token; `interact` lets the window send input.
    #[must_use]
    pub fn grant(&self, interact: bool) -> String {
        let t = token();
        let mut tokens = self
            .inner
            .tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        tokens.retain(|_, (_, exp)| *exp > now);
        tokens.insert(t.clone(), (interact, now + TOKEN_TTL));
        t
    }

    #[must_use]
    pub fn url(&self, token: &str) -> String {
        format!("ws://127.0.0.1:{}/preview?token={token}", self.port)
    }

    #[must_use]
    pub fn clients(&self) -> usize {
        self.inner.clients.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn stats(&self) -> Report {
        self.inner
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .report()
    }
}

struct ClientGuard(Arc<Inner>);

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.clients.fetch_sub(1, Ordering::SeqCst);
    }
}

fn forbidden(why: &str) -> ErrorResponse {
    let mut r = http::Response::new(Some(why.to_string()));
    *r.status_mut() = http::StatusCode::FORBIDDEN;
    r
}

/// How long the emulator may stay away before the window says so, and how often it is tried.
const AWAY: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(1);
/// Shown instead of the picture until the next one comes. The technical reason ("emulator gRPC on
/// port 8554: transport error") goes to the Core's log only.
const AWAY_TEXT: &str =
    "The emulator does not answer yet. The picture comes by itself when it does.";

/// What part of the screen the window shows: the whole screen, or the cover screen of a closed
/// foldable (`screen` size, `view` rectangle).
#[derive(Debug, Clone, Copy)]
struct Crop {
    screen: (u32, u32),
    view: (u32, u32, u32, u32),
}

/// OPT-108: the newest picture of the emulator and nothing else. A picture that comes while the
/// window is still busy takes the place of the one before it, so the last one of a movement always
/// arrives, and only a picture that is really sent is copied.
#[derive(Debug, Default)]
struct Newest {
    /// The stream the slot belongs to now, and its picture.
    slot: Mutex<(u64, Option<Picture>)>,
    /// TB-154: how the newest picture is turned (`Rotation` of the emulator).
    turned: std::sync::atomic::AtomicI32,
    came: tokio::sync::Notify,
}

#[derive(Debug)]
struct Picture {
    img: tumr_device::grpc::Image,
    request: (u32, u32),
    crop: Option<Crop>,
    seq: u32,
    /// When it came from the emulator.
    at_us: u64,
}

impl Newest {
    /// Forgets the picture there is and every later one of the stream before; the number of the
    /// new stream.
    fn begin(&self) -> u64 {
        let mut s = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        *s = (s.0 + 1, None);
        s.0
    }

    /// Whether an older picture went that nobody had taken; `None` when the stream is over.
    fn put(&self, stream: u64, p: Picture) -> Option<bool> {
        let mut s = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if s.0 != stream {
            return None;
        }
        let turned = p.img.format.as_ref().and_then(|f| f.rotation.as_ref());
        self.turned.store(
            turned.map_or(0, |r| r.rotation),
            std::sync::atomic::Ordering::Relaxed,
        );
        let late = s.1.replace(p).is_some();
        drop(s);
        self.came.notify_one();
        Some(late)
    }

    async fn next(&self) -> Picture {
        loop {
            let p = self
                .slot
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .1
                .take();
            if let Some(p) = p {
                return p;
            }
            self.came.notified().await;
        }
    }
}

impl Picture {
    fn message(&self) -> Message {
        let img = &self.img;
        let (w, h) = img
            .format
            .as_ref()
            .map_or(self.request, |f| (f.width, f.height));
        // the emulator sent the whole screen: cut out the cover screen here
        let cut = self
            .crop
            .and_then(|c| protocol::crop_view(&img.image, (w, h), c.screen, c.view));
        Message::Binary(match &cut {
            Some((rgb, cw, ch)) => protocol::frame(*cw, *ch, self.seq, self.at_us, rgb),
            None => protocol::frame(w, h, self.seq, self.at_us, &img.image),
        })
    }
}

/// Sends messages and pictures to the window until all senders are gone. Messages go first: what
/// "hello" says about the device is known before its first picture.
async fn write(
    mut sink: impl futures_util::Sink<Message> + Unpin,
    mut messages: mpsc::Receiver<Message>,
    pictures: Arc<Newest>,
    inner: Arc<Inner>,
) {
    loop {
        let m = tokio::select! {
            biased;
            m = messages.recv() => match m {
                Some(m) => m,
                None => break,
            },
            p = pictures.next() => {
                let t0 = Instant::now();
                let m = p.message();
                inner
                    .stats
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .frame(us(t0.elapsed()));
                m
            }
        };
        if sink.send(m).await.is_err() {
            break;
        }
    }
    let _ = sink.close().await;
}

/// Streams frames of `emu` at `size` into `pictures` until aborted. An emulator that is stopped, starts
/// or restarts ends the stream: it is opened again until it works.
fn spawn_frames(
    emu: Emulator,
    size: (u32, u32),
    crop: Option<Crop>,
    out: mpsc::Sender<Message>,
    pictures: &Arc<Newest>,
    inner: Arc<Inner>,
) -> tokio::task::JoinHandle<()> {
    let pictures = pictures.clone();
    let stream = pictures.begin();
    // with a cover screen, ask for the whole screen large enough that its cover part has `size`
    // (the emulator may send only the cover part; then it is just scaled)
    let request = crop.map_or(size, |c| {
        let scale = |v: u32, num: u32, den: u32| {
            u32::try_from(
                (u64::from(v) * u64::from(num) / u64::from(den.max(1))).min(u64::from(num)),
            )
            .unwrap_or(num)
        };
        (
            scale(size.0, c.screen.0, c.view.2)
                .min(c.screen.0)
                .max(size.0),
            scale(size.1, c.screen.1, c.view.3)
                .min(c.screen.1)
                .max(size.1),
        )
    });
    tokio::spawn(async move {
        let mut seq = 0u32;
        let (mut away, mut told) = (None::<Instant>, false);
        loop {
            let end = match emu.stream_screenshots(true, request.0, request.1).await {
                Ok(mut s) => {
                    while let Ok(Some(img)) = s.message().await {
                        (away, told) = (None, false);
                        let p = Picture {
                            img,
                            request,
                            crop,
                            seq,
                            at_us: now_us(),
                        };
                        seq = seq.wrapping_add(1);
                        match pictures.put(stream, p) {
                            None => return,
                            Some(true) => {
                                inner
                                    .stats
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .dropped += 1;
                            }
                            Some(false) => {}
                        }
                        if out.is_closed() {
                            return;
                        }
                    }
                    "the picture stream ended".to_string()
                }
                Err(e) => e,
            };
            if !told && away.get_or_insert_with(Instant::now).elapsed() >= AWAY {
                told = true;
                tracing::info!(reason = %end, "preview: the emulator does not answer");
                note(&out, "paused", AWAY_TEXT).await;
            }
            if out.is_closed() {
                return;
            }
            tokio::time::sleep(AGAIN).await;
        }
    })
}

#[allow(clippy::too_many_lines, clippy::result_large_err)] // one connection's life; tungstenite's handshake error type is large
async fn handle(stream: TcpStream, inner: Arc<Inner>) {
    let _ = stream.set_nodelay(true);
    let mut grant: Option<bool> = None;
    let callback = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path() != "/preview" {
            return Err(forbidden("unknown path"));
        }
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if !origin_allowed(origin) {
            return Err(forbidden("origin not allowed"));
        }
        let q = req.uri().query().unwrap_or("");
        let tok = query(q, "token").ok_or_else(|| forbidden("token missing"))?;
        let mut tokens = inner.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        match tokens.remove(tok) {
            Some((interact, exp)) if exp > Instant::now() => {
                grant = Some(interact);
                Ok(resp)
            }
            _ => Err(forbidden("token invalid or used")),
        }
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    let interact = grant.unwrap_or(false);
    inner.clients.fetch_add(1, Ordering::SeqCst);
    let _guard = ClientGuard(inner.clone());
    let (sink, mut source) = ws.split();
    // messages and a phone's video, where every packet counts; an emulator's pictures go through
    // `pictures`, where only the newest does
    let (out, out_rx) = mpsc::channel::<Message>(3);
    let pictures = Arc::new(Newest::default());
    let writer = tokio::spawn(write(sink, out_rx, pictures.clone(), inner.clone()));
    let mut target_rx = inner.target.subscribe();
    let mut canvas = (540u32, 1200u32);
    'device: loop {
        let target = target_rx.borrow_and_update().clone();
        let Some(t) = target else {
            let _ = out
                .send(Message::Text(r#"{"type":"waiting"}"#.into()))
                .await;
            tokio::select! {
                r = target_rx.changed() => if r.is_err() { break 'device; },
                m = source.next() => match m {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(ClientMsg::Resize { w, h }) = serde_json::from_str::<ClientMsg>(&txt) {
                            canvas = (w, h);
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break 'device,
                    _ => {}
                },
            }
            continue;
        };
        // USB-302: a phone streams H.264 from scrcpy-server (its own loop)
        if let Some(src) = t.phone.clone() {
            match phone_loop(
                src,
                t.serial.clone(),
                interact,
                &out,
                &mut source,
                &mut target_rx,
                &inner,
            )
            .await
            {
                Next::Target => continue 'device,
                Next::Closed => break 'device,
                // USB-303: the stream ended or did not start (unplug, reboot, adb restart):
                // start it again for the same phone, unless the target changes meanwhile
                Next::Retry => {
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(2)) => {}
                        r = target_rx.changed() => if r.is_err() { break 'device; },
                    }
                    continue 'device;
                }
            }
        }
        // AUD-P1-42/43: closed on its cover screen, the window sees only that screen
        let (vx, vy, vw, vh) = t.view.unwrap_or((0, 0, t.width, t.height));
        let device = (vw, vh);
        let offset = (vx, vy);
        let crop = t.view.map(|view| Crop {
            screen: (t.width, t.height),
            view,
        });
        let mut size = protocol::stream_size(device, canvas);
        let hello = |size: (u32, u32)| {
            serde_json::to_string(&Hello {
                kind: "hello",
                serial: t.serial.clone(),
                device_width: vw,
                device_height: vh,
                width: size.0,
                height: size.1,
                interact,
                codec: "rgb",
            })
            .unwrap_or_default()
        };
        let _ = out.send(Message::Text(hello(size))).await;
        let emu = Emulator::new(t.grpc_port, t.grpc_token.clone());
        let input = if interact {
            emu.input_stream().await.ok()
        } else {
            None
        };
        let mut frames = spawn_frames(
            emu.clone(),
            size,
            crop,
            out.clone(),
            &pictures,
            inner.clone(),
        );
        loop {
            tokio::select! {
                r = target_rx.changed() => {
                    frames.abort();
                    pictures.begin();
                    if r.is_err() { break 'device; }
                    continue 'device;
                }
                m = source.next() => match m {
                    Some(Ok(Message::Text(txt))) => {
                        let received = Instant::now();
                        let Ok(msg) = serde_json::from_str::<ClientMsg>(&txt) else { continue };
                        match &msg {
                            ClientMsg::Resize { w, h } => {
                                canvas = (*w, *h);
                                let next = protocol::stream_size(device, canvas);
                                if next != size {
                                    size = next;
                                    frames.abort();
                                    pictures.begin();
                                    let _ = out.send(Message::Text(hello(size))).await;
                                    frames = spawn_frames(emu.clone(), size, crop, out.clone(), &pictures, inner.clone());
                                }
                            }
                            ClientMsg::Stats(ui) => {
                                inner.stats.lock().unwrap_or_else(PoisonError::into_inner).ui = *ui;
                            }
                            ClientMsg::Finger { down, id } => {
                                // viewing-only windows cannot touch the sensor either
                                if interact {
                                    if let Err(e) = emu.fingerprint_async(*down, *id).await {
                                        tracing::info!(reason = %e, "preview: fingerprint");
                                        note(&out, "note", "The emulator did not take the fingerprint. Try again when its picture moves.").await;
                                    }
                                }
                            }
                            _ => {
                                let turned = pictures.turned.load(std::sync::atomic::Ordering::Relaxed);
                                let ev = protocol::to_input(&msg, protocol::turned_size(device, turned))
                                    .map(|e| protocol::offset_touch(protocol::unturned_touch(e, device, turned), offset));
                                if let (Some(tx), Some(ev)) = (&input, ev) {
                                    if tx.send(ev).await.is_ok() {
                                        inner.stats.lock().unwrap_or_else(PoisonError::into_inner).input(us(received.elapsed()));
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => {
                        frames.abort();
                        break 'device;
                    }
                    _ => {}
                },
            }
        }
    }
    drop(out);
    let _ = writer.await;
}

/// What ended a phone loop.
enum Next {
    /// The target changed: show the new one.
    Target,
    /// The window went away.
    Closed,
    /// The phone stream ended or could not start: try again.
    Retry,
}

type Source = futures_util::stream::SplitStream<tokio_tungstenite::WebSocketStream<TcpStream>>;

async fn note(out: &mpsc::Sender<Message>, kind: &str, message: &str) {
    let _ = out
        .send(Message::Text(
            serde_json::json!({ "type": kind, "message": message }).to_string(),
        ))
        .await;
}

/// USB-302 / USB-303: one window's phone preview: starts scrcpy-server, forwards H.264 (or PNG
/// screenshots after `fallback`), sends input; the server ends with the loop (target change,
/// window closed), nothing stays on the phone.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // one phone session's life; x, y, w, h, p as in the protocol
async fn phone_loop(
    src: crate::scrcpy::PhoneSource,
    shown: String,
    interact: bool,
    out: &mpsc::Sender<Message>,
    source: &mut Source,
    target_rx: &mut watch::Receiver<Option<Target>>,
    inner: &Arc<Inner>,
) -> Next {
    use crate::scrcpy;
    note(out, "note", "Starting the phone preview…").await;
    let started = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(25), scrcpy::Session::start(src.clone(), scrcpy::MAX_SIZE)) => r,
        r = target_rx.changed() => return if r.is_err() { Next::Closed } else { Next::Target },
    };
    let session = match started {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            note(
                out,
                "error",
                &format!("The phone preview could not start: {e}"),
            )
            .await;
            return wait_change(source, target_rx, Duration::from_secs(5)).await;
        }
        Err(_) => {
            note(out, "error", "The phone preview did not start within 25 s (is the phone unlocked and connected?)").await;
            return wait_change(source, target_rx, Duration::from_secs(5)).await;
        }
    };
    let input_blocked = session.input_blocked();
    let mut blocked_noted = false;
    let (mut video, mut control, _guard) = session.split();
    let size = Arc::new(Mutex::new((0u32, 0u32)));
    let fallback = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // video → window
    let mut reader = {
        let out = out.clone();
        let size = size.clone();
        let fallback = fallback.clone();
        let inner = inner.clone();
        tokio::spawn(async move {
            while let Ok(v) = video.next().await {
                match v {
                    scrcpy::Video::Size(w, h) => {
                        *size.lock().unwrap_or_else(PoisonError::into_inner) = (w, h);
                        let hello = serde_json::to_string(&Hello {
                            kind: "hello",
                            serial: shown.clone(),
                            device_width: w,
                            device_height: h,
                            width: w,
                            height: h,
                            interact,
                            codec: "h264",
                        })
                        .unwrap_or_default();
                        if out.send(Message::Text(hello)).await.is_err() {
                            return;
                        }
                    }
                    scrcpy::Video::Packet {
                        config,
                        key,
                        pts,
                        data,
                    } => {
                        if fallback.load(Ordering::SeqCst) {
                            continue;
                        }
                        let t0 = Instant::now();
                        // every H.264 packet matters to the decoder: never skipped
                        if out
                            .send(Message::Binary(protocol::h264_frame(
                                config,
                                key,
                                pts,
                                now_us(),
                                &data,
                            )))
                            .await
                            .is_err()
                        {
                            return;
                        }
                        inner
                            .stats
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .frame(us(t0.elapsed()));
                    }
                }
            }
            note(
                &out,
                "note",
                "The phone preview stopped (the phone was disconnected or locked its screen).",
            )
            .await;
        })
    };
    // a window that joined late needs a key frame
    let _ = control.send(&scrcpy::reset_video()).await;
    let mut shots: Option<tokio::task::JoinHandle<()>> = None;
    let mut pressed: std::collections::HashSet<i32> = std::collections::HashSet::new();
    let end = loop {
        tokio::select! {
            r = target_rx.changed() => break if r.is_err() { Next::Closed } else { Next::Target },
            // USB-303: the phone's stream ended (unplugged, rebooted, adb restarted)
            _ = &mut reader => break Next::Retry,
            m = source.next() => match m {
                Some(Ok(Message::Text(txt))) => {
                    let received = Instant::now();
                    let Ok(msg) = serde_json::from_str::<ClientMsg>(&txt) else { continue };
                    let (w, h) = *size.lock().unwrap_or_else(PoisonError::into_inner);
                    let bytes: Vec<Vec<u8>> = match &msg {
                        ClientMsg::Fallback => {
                            if shots.is_none() {
                                fallback.store(true, Ordering::SeqCst);
                                let out = out.clone();
                                let src = src.clone();
                                shots = Some(tokio::spawn(async move {
                                    while let Ok(png) = scrcpy::screencap(&src).await {
                                        if matches!(out.try_send(Message::Binary(protocol::png_frame(now_us(), &png))), Err(mpsc::error::TrySendError::Closed(_))) {
                                            return;
                                        }
                                    }
                                }));
                            }
                            Vec::new()
                        }
                        ClientMsg::Stats(ui) => {
                            inner.stats.lock().unwrap_or_else(PoisonError::into_inner).ui = *ui;
                            Vec::new()
                        }
                        ClientMsg::Finger { .. } => {
                            note(out, "note", "A phone's fingerprint sensor is used on the phone itself.").await;
                            Vec::new()
                        }
                        ClientMsg::Black => {
                            if let Some(why) = scrcpy::black_reason(&src).await {
                                note(out, "note", &why).await;
                            }
                            Vec::new()
                        }
                        _ if !interact || w == 0 => Vec::new(),
                        ClientMsg::Touch { x, y, p, id } => {
                            let (x, y) = ((*x).clamp(0, i32::try_from(w).unwrap_or(1) - 1), (*y).clamp(0, i32::try_from(h).unwrap_or(1) - 1));
                            let action = scrcpy::touch_action(&mut pressed, *id, *p);
                            vec![scrcpy::touch(action, u64::try_from((*id).clamp(0, 9)).unwrap_or(0), x, y, (w, h))]
                        }
                        ClientMsg::Key { key, e } => {
                            let (down, up) = match e.as_deref() {
                                Some("down") => (true, false),
                                Some("up") => (false, true),
                                _ => (true, true),
                            };
                            match scrcpy::keycode(key) {
                                Some(code) => [(down, true), (up, false)].iter().filter(|(on, _)| *on).map(|(_, d)| scrcpy::key(code, *d)).collect(),
                                None if key.chars().count() == 1 => vec![scrcpy::text(key)],
                                None => Vec::new(),
                            }
                        }
                        ClientMsg::Text { text } => vec![scrcpy::text(text)],
                        ClientMsg::Wheel { dy, .. } => {
                            let (cx, cy) = (i32::try_from(w / 2).unwrap_or(0), i32::try_from(h / 2).unwrap_or(0));
                            vec![scrcpy::scroll(cx, cy, (w, h), *dy)]
                        }
                        ClientMsg::Resize { .. } => Vec::new(),
                    };
                    for b in bytes {
                        if control.send(&b).await.is_ok() {
                            inner.stats.lock().unwrap_or_else(PoisonError::into_inner).input(us(received.elapsed()));
                        }
                    }
                    // USB-304: the phone refuses input from the PC: say how to allow it, once
                    if !blocked_noted && input_blocked.load(Ordering::SeqCst) {
                        blocked_noted = true;
                        note(out, "error", "This phone refuses touches and keys from the PC (Android INJECT_EVENTS). Xiaomi / Redmi / POCO: turn on Settings → Developer options → \"USB debugging (Security settings)\" (needs a SIM and a Mi account). Viewing still works.").await;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break Next::Closed,
                _ => {}
            },
        }
    };
    reader.abort();
    if let Some(s) = shots {
        s.abort();
    }
    end
}

/// After a failed start: wait until the target changes, the window goes away, or `retry` passes
/// (then the start is tried again: the phone may be back).
async fn wait_change(
    source: &mut Source,
    target_rx: &mut watch::Receiver<Option<Target>>,
    retry: Duration,
) -> Next {
    let deadline = tokio::time::sleep(retry);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => return Next::Retry,
            r = target_rx.changed() => return if r.is_err() { Next::Closed } else { Next::Target },
            m = source.next() => match m {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Next::Closed,
                _ => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    #[test]
    fn origins_and_query() {
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://tauri.localhost")));
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("http://127.0.0.1:8080")));
        assert!(origin_allowed(Some("vscode-webview://1a2b3c-4d5e")));
        assert!(!origin_allowed(Some("vscode-webview://")));
        assert!(!origin_allowed(Some("vscode-webview://x.evil.example/")));
        assert_eq!(query("a=1&token=abc&w=2", "token"), Some("abc"));
        assert_eq!(query("tokenx=1", "token"), None);
        assert_eq!(token().len(), 32);
        assert_ne!(token(), token());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tokens_are_single_use_and_origins_checked() {
        let srv = PreviewServer::start().await.unwrap();
        // no token
        let bad =
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/preview", srv.port()))
                .await;
        assert!(bad.is_err());
        // a valid token connects once; with no device the window is told to wait
        let tok = srv.grant(true);
        let (mut ws, _) = tokio_tungstenite::connect_async(srv.url(&tok))
            .await
            .unwrap();
        let first = ws.next().await.unwrap().unwrap();
        assert_eq!(first.to_text().unwrap(), r#"{"type":"waiting"}"#);
        assert_eq!(srv.clients(), 1);
        assert!(
            tokio_tungstenite::connect_async(srv.url(&tok))
                .await
                .is_err(),
            "used token"
        );
        // a foreign web page is refused even with a fresh token
        let tok2 = srv.grant(false);
        let mut req = srv.url(&tok2).into_client_request().unwrap();
        req.headers_mut()
            .insert("origin", "https://evil.example".parse().unwrap());
        assert!(tokio_tungstenite::connect_async(req).await.is_err());
        ws.close(None).await.unwrap();
        let start = Instant::now();
        while srv.clients() != 0 && start.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(srv.clients(), 0);
    }

    /// OPT-108: a window that reads slowly gets fewer pictures, but always the last one, and the
    /// messages before the pictures.
    #[tokio::test]
    async fn a_slow_window_still_gets_the_last_picture() {
        let picture = |seq: u32| Picture {
            img: tumr_device::grpc::Image {
                image: vec![u8::try_from(seq).unwrap(); 12],
                ..Default::default()
            },
            request: (2, 2),
            crop: None,
            seq,
            at_us: 0,
        };
        let srv = PreviewServer::start().await.unwrap();
        let newest = Arc::new(Newest::default());
        let (out, rx) = mpsc::channel(3);
        // the window's side: takes one message every 20 ms
        let (tx, mut window) = mpsc::channel::<Message>(1);
        let sink = Box::pin(futures_util::sink::unfold(tx, |tx, m| async move {
            tx.send(m).await.map(|()| tx)
        }));
        let writer = tokio::spawn(write(sink, rx, newest.clone(), srv.inner.clone()));
        let reader = tokio::spawn(async move {
            let (mut texts, mut seqs) = (Vec::new(), Vec::new());
            while let Some(m) = window.recv().await {
                match m {
                    Message::Text(t) => texts.push(t),
                    Message::Binary(b) => {
                        seqs.push(u32::from_le_bytes(b[9..13].try_into().unwrap()));
                    }
                    _ => {}
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            (texts, seqs)
        });
        let old = newest.begin();
        let stream = newest.begin();
        assert_eq!(newest.put(old, picture(1)), None, "that stream is over");
        let mut late = 0;
        for seq in 10..60 {
            late += u32::from(newest.put(stream, picture(seq)).unwrap());
            if seq % 10 == 0 {
                out.send(Message::Text(format!("m{seq}"))).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        drop(out);
        writer.await.unwrap();
        let (texts, seqs) = reader.await.unwrap();
        assert_eq!(texts, ["m10", "m20", "m30", "m40", "m50"]);
        assert_eq!(seqs.last(), Some(&59), "the last picture arrives");
        assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
        assert!(
            late > 10 && seqs.len() < 40,
            "{late} late, {} sent",
            seqs.len()
        );
    }

    /// A stopped emulator left "emulator gRPC on port 8554: transport error" in the window for good.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_emulator_that_is_away_is_said_in_plain_words() {
        let srv = PreviewServer::start().await.unwrap();
        // a port nobody listens on
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let grpc_port = free.local_addr().unwrap().port();
        drop(free);
        srv.set_target(Some(Target {
            serial: "emulator-5554".into(),
            grpc_port,
            grpc_token: None,
            width: 1080,
            height: 2400,
            view: None,
            phone: None,
        }));
        let (mut ws, _) = tokio_tungstenite::connect_async(srv.url(&srv.grant(true)))
            .await
            .unwrap();
        let mut heard = Vec::new();
        while let Ok(Some(Ok(m))) = tokio::time::timeout(Duration::from_secs(20), ws.next()).await {
            let v: serde_json::Value = serde_json::from_str(m.to_text().unwrap()).unwrap();
            heard.push(v["type"].as_str().unwrap().to_string());
            let text = v["message"].as_str().unwrap_or_default();
            assert!(!text.contains("gRPC") && !text.contains("port"), "{text}");
            if v["type"] == "paused" {
                break;
            }
        }
        assert_eq!(heard, ["hello", "paused"]);
        // the emulator was stopped by TUMR: the window waits for the next device
        srv.set_target(None);
        let next = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(next.to_text().unwrap(), r#"{"type":"waiting"}"#);
    }
}
