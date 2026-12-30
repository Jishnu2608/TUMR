//! Chrome DevTools protocol over adb's own transport (`localabstract:chrome_devtools_remote`;
//! no local port): JavaScript errors, `console.error` calls and failed requests of the run's page
//! become problems with file and line (through source maps when the dev server serves them);
//! console output becomes log lines. Also reloads the page.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};
use tumr_adapter::{Event, Problem, Severity, Sink};

use crate::sourcemap::{map_ref, source_path, MapRef, SourceMap};

/// A plain HTTP GET to the dev server on 127.0.0.1:`port` (scripts, source maps); the body.
#[must_use]
pub fn http_get(port: u16, path: &str) -> Option<String> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    http_over(s, &format!("127.0.0.1:{port}"), path)
}

/// An HTTP GET on an open connection; the body of a 200 answer.
fn http_over(mut s: TcpStream, host: &str, path: &str) -> Option<String> {
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\n\r\n"
    )
    .ok()?;
    // Chrome's DevTools server keeps the connection open: read up to Content-Length (or until
    // the server closes, or the read times out with what arrived)
    let mut raw = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
        if raw.len() > 32 * 1024 * 1024 || complete(&raw) {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    let chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().starts_with("transfer-encoding:") && l.contains("chunked"));
    Some(if chunked {
        dechunk(body)
    } else {
        body.to_string()
    })
}

/// Chrome's DevTools socket on one device, reached through adb's own transport (TUMR's adb
/// server): no local port is opened, so nothing else on the PC can attach to the user's Chrome
/// through TUMR.
#[derive(Debug, Clone)]
pub struct DevTools {
    pub adb_port: u16,
    pub serial: String,
}

fn adb_request(s: &mut TcpStream, msg: &str) -> Option<()> {
    write!(s, "{:04x}{msg}", msg.len()).ok()?;
    let mut ok = [0u8; 4];
    s.read_exact(&mut ok).ok()?;
    (&ok == b"OKAY").then_some(())
}

impl DevTools {
    /// A stream to `localabstract:chrome_devtools_remote` on the device.
    fn socket(&self) -> Option<TcpStream> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.adb_port));
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        adb_request(&mut s, &format!("host:transport:{}", self.serial))?;
        adb_request(&mut s, "localabstract:chrome_devtools_remote")?;
        Some(s)
    }

    /// GET on Chrome's DevTools HTTP endpoint (`/json/list`, `/json/close/<id>`).
    fn get(&self, path: &str) -> Option<String> {
        http_over(self.socket()?, "localhost", path)
    }
}

/// Whether a response with a `Content-Length` (or a finished chunked body) has fully arrived.
fn complete(raw: &[u8]) -> bool {
    const END: &[u8] = b"\r\n\r\n";
    let Some(end) = raw.windows(4).position(|w| w == END) else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let body = raw.len() - end - 4;
    if let Some(n) = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        return body >= n;
    }
    head.contains("chunked") && raw.ends_with(b"0\r\n\r\n")
}

fn dechunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = body.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16) else {
            break;
        };
        if n == 0 || rest.len() < n {
            out.push_str(&rest[..n.min(rest.len())]);
            break;
        }
        out.push_str(&rest[..n]);
        body = rest[n..].trim_start_matches("\r\n");
    }
    out
}

/// One stack frame as DevTools reports it (0-based line and column).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub url: String,
    pub line: u32,
    pub col: u32,
}

/// Frames of a DevTools `stackTrace`.
#[must_use]
pub fn frames(stack: &Value) -> Vec<Frame> {
    stack["callFrames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(Frame {
                url: f["url"].as_str()?.to_string(),
                line: u32::try_from(f["lineNumber"].as_u64()?).ok()?,
                col: u32::try_from(f["columnNumber"].as_u64().unwrap_or(0)).ok()?,
            })
        })
        .filter(|f| !f.url.is_empty())
        .collect()
}

/// `%5B` → `[`; what is no valid encoding stays.
fn decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| {
                s.get(i + 1..i + 3)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Maps frames to the project's files.
#[derive(Debug)]
pub struct Locator {
    project: PathBuf,
    dev_port: u16,
    maps: HashMap<String, Option<SourceMap>>,
}

/// The path part of a URL on the dev server (`http://localhost:5173/src/a.js?t=1` → `/src/a.js?t=1`).
fn dev_path(url: &str, port: u16) -> Option<&str> {
    for host in [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    ] {
        if let Some(rest) = url.strip_prefix(&host) {
            return Some(if rest.is_empty() { "/" } else { rest });
        }
    }
    None
}

impl Locator {
    #[must_use]
    pub fn new(project: &Path, dev_port: u16) -> Self {
        Self {
            project: project.to_path_buf(),
            dev_port,
            maps: HashMap::new(),
        }
    }

    fn project_file(&self, rel: &str) -> Option<String> {
        let rel = rel.trim_start_matches('/');
        (!rel.is_empty()
            && !rel.split('/').any(|s| s == ".." || s == "node_modules")
            && self.project.join(rel).is_file())
        .then(|| rel.to_string())
    }

    fn source_map(&mut self, path_and_query: &str) -> Option<&SourceMap> {
        let port = self.dev_port;
        self.maps
            .entry(path_and_query.to_string())
            .or_insert_with(|| {
                let script = http_get(port, path_and_query)?;
                let path = path_and_query.split('?').next().unwrap_or(path_and_query);
                let text = match map_ref(&script, path)? {
                    MapRef::Inline(t) => t,
                    MapRef::Url(u) => http_get(port, &u)?,
                };
                SourceMap::parse(&serde_json::from_str(&text).ok()?)
            })
            .as_ref()
    }

    /// TB-126: an error of a component that ran on Next.js' server reaches the browser with the
    /// server's own script: `about://React/Prerender/file:///D:/app/.next/…/x.js?id=…`. The script
    /// lies in the project, with its map beside it. A name that is new after each change is read
    /// again, so the map is never an old one.
    fn server_script(&self, url: &str) -> Option<(String, Option<SourceMap>)> {
        let (_, rest) = url.strip_prefix("about://React/")?.split_once("file:///")?;
        // encoded once by the server and once more by React
        let path = decoded(&decoded(rest.split('?').next()?));
        let inside = path
            .strip_prefix(&self.project.display().to_string().replace('\\', "/"))?
            .starts_with('/');
        if !inside || path.split('/').any(|s| s == "..") {
            return None;
        }
        let map = format!("{path}.map");
        let meta = std::fs::metadata(&map)
            .ok()
            .filter(|m| m.len() < 32 << 20)?;
        let key = format!("{path}@{:?}", meta.modified().ok());
        if self.maps.contains_key(&key) {
            return Some((key, None));
        }
        let text = std::fs::read_to_string(&map).ok()?;
        Some((key, SourceMap::parse(&serde_json::from_str(&text).ok()?)))
    }

    /// TB-126: after a save Next.js runs the changed module by itself, `…/x.js?id=[project]/app/page.js
    /// [app-rsc] (ecmascript)`, and counts its lines from the module's own start. The line (0-based)
    /// of that start in the script; `None` for a script that was loaded whole.
    fn module_start(&self, url: &str) -> Option<u32> {
        let (_, rest) = url.strip_prefix("about://React/")?.split_once("file:///")?;
        let (path, id) = rest.split_once("?id=")?;
        let path = decoded(&decoded(path));
        let inside = path
            .strip_prefix(&self.project.display().to_string().replace('\\', "/"))?
            .starts_with('/');
        if !inside || path.split('/').any(|s| s == "..") {
            return None;
        }
        // React adds a number of its own: `?14`
        let id = id.rsplit_once('?').map_or(id, |(id, _)| id);
        let name = format!("\"{}\",(", decoded(&decoded(id)).replace('+', " "));
        std::fs::metadata(&path)
            .ok()
            .filter(|m| m.len() < 32 << 20)?;
        let script = std::fs::read_to_string(&path).ok()?;
        let at = script.lines().position(|l| l.contains(&name))?;
        u32::try_from(at).ok()
    }

    /// The project file, line and column (1-based) of a frame, when it is the project's code.
    pub fn locate(&mut self, f: &Frame) -> Option<(String, u32, u32)> {
        if let Some(rest) = f.url.strip_prefix("webpack-internal:///") {
            let file = self.project_file(
                rest.trim_start_matches("(app-pages-browser)/")
                    .trim_start_matches("./"),
            )?;
            return Some((file, f.line + 1, f.col + 1));
        }
        if let Some((script, map)) = self.server_script(&f.url) {
            let line = f.line + self.module_start(&f.url).unwrap_or(0);
            let found = self
                .maps
                .entry(script)
                .or_insert(map)
                .as_ref()
                .and_then(|m| m.lookup(line, f.col))
                .and_then(|(s, l, c)| Some((source_path(s)?, l, c)))?;
            let project = self.project.display().to_string().replace('\\', "/");
            let rel = found.0.strip_prefix(&project).unwrap_or(&found.0);
            return Some((self.project_file(rel)?, found.1 + 1, found.2 + 1));
        }
        let pq = dev_path(&f.url, self.dev_port)?.to_string();
        if self.maps.len() < 200 || self.maps.contains_key(&pq) {
            let project = self.project.clone();
            if let Some((src, line, col)) = self
                .source_map(&pq)
                .and_then(|m| m.lookup(f.line, f.col))
                .and_then(|(s, l, c)| Some((source_path(s)?, l, c)))
            {
                // TB-111: Vite names the source beside the script: `App.jsx` for `/src/App.jsx`
                let folder = pq.split(['?', '#']).next().unwrap_or("");
                let folder = folder.rsplit_once('/').map_or("", |(d, _)| d);
                if let Some(file) = self.project_file(&format!("{folder}/{src}")) {
                    return Some((file, line + 1, col + 1));
                }
                let rel = src
                    .strip_prefix(&project.display().to_string().replace('\\', "/"))
                    .map_or(src.clone(), |r| r.trim_start_matches('/').to_string());
                if let Some(file) = self.project_file(&rel) {
                    return Some((file, line + 1, col + 1));
                }
            }
        }
        let path = pq.split(['?', '#']).next().unwrap_or("");
        let file = self.project_file(path)?;
        Some((file, f.line + 1, f.col + 1))
    }

    /// The first frame in the project's code; otherwise the top frame's URL.
    pub fn place(&mut self, frames: &[Frame]) -> (Option<String>, Option<u32>, Option<u32>) {
        for f in frames.iter().take(12) {
            if let Some((file, l, c)) = self.locate(f) {
                // the line of a server script is only sure when its module's start is known; the
                // dev server's own log has it otherwise
                if f.url.starts_with("about://React/") && self.module_start(&f.url).is_none() {
                    return (Some(file), None, None);
                }
                return (Some(file), Some(l), Some(c));
            }
        }
        frames.first().map_or((None, None, None), |f| {
            (Some(f.url.clone()), Some(f.line + 1), Some(f.col + 1))
        })
    }
}

fn first_line(s: &str, max: usize) -> String {
    let l = s.lines().next().unwrap_or("").trim();
    if l.chars().count() > max {
        let cut: String = l.chars().take(max).collect();
        format!("{cut}…")
    } else {
        l.to_string()
    }
}

/// The message of a `Runtime.exceptionThrown`.
#[must_use]
pub fn exception_message(d: &Value) -> String {
    let text = d["text"].as_str().unwrap_or("Uncaught");
    match d["exception"]["description"]
        .as_str()
        .or_else(|| d["exception"]["value"].as_str())
    {
        Some(desc) if text.starts_with("Uncaught") && !desc.is_empty() => {
            format!("Uncaught {}", first_line(desc, 300))
        }
        _ => first_line(text, 300),
    }
}

/// The text of a `console.*` call.
#[must_use]
pub fn console_text(p: &Value) -> String {
    let parts: Vec<String> = p["args"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| match &a["value"] {
            Value::String(s) => s.clone(),
            Value::Null => a["description"].as_str().unwrap_or("").to_string(),
            v => v.to_string(),
        })
        .collect();
    first_line(&parts.join(" "), 400)
}

/// Request URLs and initiator frames by request id.
pub type Requests = HashMap<String, (String, Vec<Frame>)>;

/// Turns one DevTools event into problems and log lines. `requests` keeps request URLs and
/// initiator frames by id.
#[allow(clippy::too_many_lines)] // one match over the event kinds
pub fn handle(msg: &Value, loc: &mut Locator, requests: &mut Requests, sink: &Sink) {
    let p = &msg["params"];
    let problem = |severity,
                   message: String,
                   place: (Option<String>, Option<u32>, Option<u32>),
                   source: &str| {
        Event::Problem(Problem {
            severity,
            message,
            file: place.0,
            line: place.1,
            column: place.2,
            source: source.into(),
        })
    };
    match msg["method"].as_str().unwrap_or("") {
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let mut fr = frames(&d["stackTrace"]);
            if fr.is_empty() {
                if let (Some(url), Some(line)) = (d["url"].as_str(), d["lineNumber"].as_u64()) {
                    fr.push(Frame {
                        url: url.into(),
                        line: u32::try_from(line).unwrap_or(0),
                        col: u32::try_from(d["columnNumber"].as_u64().unwrap_or(0)).unwrap_or(0),
                    });
                }
            }
            let message = exception_message(d);
            sink(Event::Log {
                line: format!("page error: {message}"),
            });
            sink(problem(Severity::Error, message, loc.place(&fr), "web"));
        }
        "Runtime.consoleAPICalled" => {
            let kind = p["type"].as_str().unwrap_or("log");
            let text = console_text(p);
            sink(Event::Log {
                line: format!("console.{kind}: {text}"),
            });
            if kind == "error" && !text.is_empty() {
                let fr = frames(&p["stackTrace"]);
                sink(problem(
                    Severity::Error,
                    text,
                    loc.place(&fr),
                    "web-console",
                ));
            }
        }
        "Network.requestWillBeSent" => {
            if requests.len() > 500 {
                requests.clear();
            }
            if let (Some(id), Some(url)) = (p["requestId"].as_str(), p["request"]["url"].as_str()) {
                requests.insert(id.into(), (url.into(), frames(&p["initiator"]["stack"])));
            }
        }
        "Network.responseReceived" => {
            let status = p["response"]["status"].as_u64().unwrap_or(0);
            let url = p["response"]["url"].as_str().unwrap_or("");
            if status >= 400 && !url.ends_with("/favicon.ico") && !url.starts_with("data:") {
                let fr = p["requestId"]
                    .as_str()
                    .and_then(|i| requests.get(i))
                    .map(|(_, f)| f.clone())
                    .unwrap_or_default();
                let sev = if status >= 500 {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                sink(problem(
                    sev,
                    format!("HTTP {status} for {}", first_line(url, 200)),
                    loc.place(&fr),
                    "web-network",
                ));
            }
        }
        "Network.loadingFailed" => {
            let err = p["errorText"].as_str().unwrap_or("");
            if p["canceled"] == true || err == "net::ERR_ABORTED" {
                return;
            }
            let (url, fr) = p["requestId"]
                .as_str()
                .and_then(|i| requests.get(i))
                .cloned()
                .unwrap_or_default();
            if url.ends_with("/favicon.ico") {
                return;
            }
            sink(problem(
                Severity::Error,
                format!("request failed ({err}): {}", first_line(&url, 200)),
                loc.place(&fr),
                "web-network",
            ));
        }
        _ => {}
    }
}

/// Commands for the DevTools thread.
#[derive(Debug)]
pub enum Cmd {
    Reload,
    /// Asks whether the run's page is the visible tab.
    Visible(Sender<bool>),
    /// TB-121: asks whether that tab has painted the page ([`DRAWN_JS`]).
    Drawn(Sender<bool>),
    /// TB-53: asks the page for its visible elements ([`PAGE_JS`]).
    Page(Sender<Value>),
}

/// The DevTools connection for one run (a thread that reconnects when the page or Chrome
/// restarts).
#[derive(Debug)]
pub struct Cdp {
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    tx: Sender<Cmd>,
    handle: Option<JoinHandle<()>>,
    devtools: DevTools,
    page: Arc<std::sync::Mutex<Option<String>>>,
}

/// The run's page among DevTools targets: its id and its `WebSocket` path.
#[must_use]
pub fn find_page(targets: &Value, prefix: &str) -> Option<(String, String)> {
    targets.as_array()?.iter().find_map(|t| {
        if t["type"] != "page" || !t["url"].as_str()?.starts_with(prefix) {
            return None;
        }
        let ws = t["webSocketDebuggerUrl"].as_str()?;
        let path = ws.split_once("/devtools/")?.1;
        Some((t["id"].as_str()?.to_string(), format!("/devtools/{path}")))
    })
}

type Socket = tungstenite::WebSocket<TcpStream>;

fn connect(devtools: &DevTools, ws_path: &str) -> Option<Socket> {
    let s = devtools.socket()?;
    let (mut ws, _) = tungstenite::client::client(format!("ws://localhost{ws_path}"), s).ok()?;
    ws.get_mut()
        .set_read_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    for (id, m) in ["Runtime.enable", "Network.enable", "Page.enable"]
        .iter()
        .enumerate()
    {
        ws.send(tungstenite::Message::text(
            json!({ "id": id + 1, "method": m }).to_string(),
        ))
        .ok()?;
    }
    Some(ws)
}

/// Id of the visibility question (answers are matched by it).
const VISIBLE_ID: u64 = 98;
/// Id of the question for the page's elements.
const PAGE_ID: u64 = 97;
const DRAWN_ID: u64 = 96;
/// A page without any content paints nothing: loaded for three seconds is enough then.
const DRAWN_JS: &str = "document.visibilityState === 'visible' && (performance.getEntriesByName('first-contentful-paint').length > 0 || (document.readyState === 'complete' && performance.now() > performance.timing.loadEventEnd - performance.timeOrigin + 3000))";

/// TB-53: the page's visible elements in device pixels: what can be used, and text that stands
/// by itself. A password field gives no text.
const PAGE_JS: &str = r"(() => {
  const v = window.visualViewport, s = (v ? v.scale : 1) * devicePixelRatio;
  const ox = v ? v.offsetLeft : 0, oy = v ? v.offsetTop : 0, W = innerWidth, H = innerHeight, out = [];
  const usable = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=tab],[role=checkbox],[role=switch],[role=menuitem],[onclick],[contenteditable=true]';
  for (const e of document.querySelectorAll('body *')) {
    if (out.length >= 300) break;
    const use = e.matches(usable), field = /^(INPUT|TEXTAREA|SELECT)$/.test(e.tagName), img = e.tagName === 'IMG';
    if (!use && e.parentElement && e.parentElement.closest(usable)) continue;
    const own = [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim());
    if (!use && !own && !img && !e.id) continue;
    if (/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test(e.tagName)) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.right <= ox || r.bottom <= oy || r.left >= W || r.top >= H) continue;
    if (e.checkVisibility && !e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    let t = e.getAttribute('aria-label') || (field ? (e.type === 'password' ? '' : e.value) || e.placeholder : img ? e.alt : own || use ? e.innerText : '') || '';
    t = String(t).trim().replace(/\s+/g, ' ').slice(0, 200);
    if (!t && !use && !img && !e.id) continue;
    out.push({ t, i: e.id || '', k: field && !/^(button|submit|reset|checkbox|radio)$/.test(e.type) ? 'EditText' : use ? 'Button' : img ? 'Image' : 'TextView',
      b: [r.left - ox, r.top - oy, r.right - ox, r.bottom - oy].map(n => Math.round(n * s)), c: use, f: e === document.activeElement });
  }
  return { h: Math.round(H * devicePixelRatio), e: out };
})()";

/// The answer to [`PAGE_JS`].
fn page_of(v: &Value) -> Option<tumr_adapter::Page> {
    let int = |v: &Value| i32::try_from(v.as_i64()?).ok();
    let elements = v["e"]
        .as_array()?
        .iter()
        .filter_map(|e| {
            let b = e["b"].as_array()?;
            Some(tumr_adapter::PageElement {
                text: e["t"].as_str()?.to_string(),
                class: match e["k"].as_str()? {
                    "Button" => "Button",
                    "EditText" => "EditText",
                    "Image" => "Image",
                    _ => "TextView",
                },
                id: e["i"].as_str().unwrap_or("").to_string(),
                bounds: [
                    int(b.first()?)?,
                    int(b.get(1)?)?,
                    int(b.get(2)?)?,
                    int(b.get(3)?)?,
                ],
                clickable: e["c"] == true,
                focused: e["f"] == true,
            })
        })
        .collect();
    Some(tumr_adapter::Page {
        height: int(&v["h"])?,
        elements,
    })
}

impl Cdp {
    /// Starts watching the page whose URL starts with `prefix`.
    #[must_use]
    pub fn start(
        project: &Path,
        dev_port: u16,
        devtools: DevTools,
        prefix: String,
        sink: Sink,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let page = Arc::new(std::sync::Mutex::new(None));
        let (tx, rx) = std::sync::mpsc::channel();
        let (st, cn, pg, dt) = (
            stop.clone(),
            connected.clone(),
            page.clone(),
            devtools.clone(),
        );
        let mut loc = Locator::new(project, dev_port);
        let handle = std::thread::spawn(move || {
            let mut w = Watch {
                stop: &st,
                connected: &cn,
                page: &pg,
                rx: &rx,
                devtools: &dt,
                sink: &sink,
            };
            w.run(&mut loc, &prefix);
        });
        Self {
            stop,
            connected,
            tx,
            handle: Some(handle),
            devtools,
            page,
        }
    }

    /// Whether the page is connected (a reload can go through DevTools).
    #[must_use]
    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Reloads the page (when connected).
    pub fn reload(&self) {
        let _ = self.tx.send(Cmd::Reload);
    }

    /// Whether the run's page is the tab Chrome shows (`document.visibilityState`); `false`
    /// when that cannot be told within two seconds.
    #[must_use]
    pub fn page_visible(&self) -> bool {
        if !self.connected() {
            return false;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        if self.tx.send(Cmd::Visible(tx)).is_err() {
            return false;
        }
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }

    /// TB-121: whether the run's page can be seen: its tab is in front and has painted.
    #[must_use]
    pub fn page_drawn(&self) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        self.connected()
            && self.tx.send(Cmd::Drawn(tx)).is_ok()
            && rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }

    /// TB-53: what the run's page shows now; `None` when it does not answer within two seconds.
    #[must_use]
    pub fn page(&self) -> Option<tumr_adapter::Page> {
        if !self.connected() {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Page(tx)).ok()?;
        page_of(&rx.recv_timeout(Duration::from_secs(2)).ok()?)
    }

    /// Stops watching and closes the run's tab.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let id = self
            .page
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(id) = id {
            let _ = self.devtools.get(&format!("/json/close/{id}"));
        }
    }
}

/// The DevTools thread's shared state.
struct Watch<'a> {
    stop: &'a AtomicBool,
    connected: &'a AtomicBool,
    page: &'a std::sync::Mutex<Option<String>>,
    rx: &'a Receiver<Cmd>,
    devtools: &'a DevTools,
    sink: &'a Sink,
}

/// Who waits for which answer of the page.
#[derive(Default)]
struct Waiting {
    asking: Vec<Sender<bool>>,
    painting: Vec<Sender<bool>>,
    reading: Vec<Sender<Value>>,
    reloads: u64,
}

impl Waiting {
    /// The DevTools message for a command. A dropped sender (no connection, an error) tells the
    /// asker at once.
    fn ask(&mut self, command: Cmd) -> Value {
        let look = |id: u64, js: &str| {
            json!({ "id": id, "method": "Runtime.evaluate",
                "params": { "expression": js, "returnByValue": true } })
        };
        match command {
            Cmd::Reload => {
                self.reloads += 1;
                json!({ "id": 100 + self.reloads, "method": "Page.reload", "params": { "ignoreCache": true } })
            }
            Cmd::Visible(tx) => {
                self.asking.push(tx);
                look(VISIBLE_ID, "document.visibilityState")
            }
            Cmd::Drawn(tx) => {
                self.painting.push(tx);
                look(DRAWN_ID, DRAWN_JS)
            }
            Cmd::Page(tx) => {
                self.reading.push(tx);
                look(PAGE_ID, PAGE_JS)
            }
        }
    }
}

impl Watch<'_> {
    fn run(&mut self, loc: &mut Locator, prefix: &str) {
        let mut requests = HashMap::new();
        let mut first = true;
        let mut waiting = Waiting::default();
        while !self.stop.load(Ordering::Relaxed) {
            let found = self
                .devtools
                .get("/json/list")
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|t| find_page(&t, prefix));
            let Some((id, path)) = found else {
                while let Ok(c) = self.rx.try_recv() {
                    if let Cmd::Visible(tx) = c {
                        let _ = tx.send(false);
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            let Some(mut ws) = connect(self.devtools, &path) else {
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            *self
                .page
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(id);
            self.connected.store(true, Ordering::Relaxed);
            if std::mem::take(&mut first) {
                // the page loaded before DevTools listened: load it again so errors and failed
                // requests of the first load are seen too
                let m =
                    json!({ "id": 99, "method": "Page.reload", "params": { "ignoreCache": true } });
                let _ = ws.send(tungstenite::Message::text(m.to_string()));
            }
            while !self.stop.load(Ordering::Relaxed) {
                let m = self.rx.try_recv().ok().map(|c| waiting.ask(c));
                if let Some(m) = m {
                    if ws.send(tungstenite::Message::text(m.to_string())).is_err() {
                        break;
                    }
                }
                match ws.read() {
                    Ok(tungstenite::Message::Text(t)) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            if v["id"] == VISIBLE_ID {
                                let visible = v["result"]["result"]["value"] == "visible";
                                for tx in waiting.asking.drain(..) {
                                    let _ = tx.send(visible);
                                }
                            } else if v["id"] == DRAWN_ID {
                                let drawn = v["result"]["result"]["value"] == true;
                                for tx in waiting.painting.drain(..) {
                                    let _ = tx.send(drawn);
                                }
                            } else if v["id"] == PAGE_ID {
                                for tx in waiting.reading.drain(..) {
                                    let _ = tx.send(v["result"]["result"]["value"].clone());
                                }
                            } else {
                                handle(&v, loc, &mut requests, self.sink);
                            }
                        }
                    }
                    Ok(tungstenite::Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
            }
            for tx in waiting.asking.drain(..) {
                let _ = tx.send(false);
            }
            waiting.reading.clear();
            waiting.painting.clear();
            self.connected.store(false, Ordering::Relaxed);
            let _ = ws.close(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_pages_answer_becomes_elements() {
        let v = json!({ "h": 1995, "e": [
            { "t": "AC", "i": "", "k": "Button", "b": [44, 704, 271, 931], "c": true, "f": false },
            { "t": "0", "i": "display", "k": "TextView", "b": [950, 500, 1036, 660], "c": false, "f": false },
            { "t": "broken" } ] });
        let p = page_of(&v).unwrap();
        assert_eq!((p.height, p.elements.len()), (1995, 2));
        assert_eq!(p.elements[0].class, "Button");
        assert_eq!(p.elements[0].bounds, [44, 704, 271, 931]);
        assert!(p.elements[0].clickable && p.elements[1].id == "display");
        assert_eq!(page_of(&Value::Null), None);
    }

    fn collect() -> (Sink, Arc<Mutex<Vec<Event>>>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        (Arc::new(move |e| g.lock().unwrap().push(e)), got)
    }

    fn project() -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-cdp-{}", std::process::id()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("app.js"), "x").unwrap();
        std::fs::write(d.join("src/page.js"), "x").unwrap();
        d
    }

    #[test]
    fn an_exception_becomes_a_problem_at_the_project_file() {
        let (sink, got) = collect();
        let mut loc = Locator::new(&project(), 1); // port 1: nothing serves source maps
        let msg = json!({ "method": "Runtime.exceptionThrown", "params": { "exceptionDetails": {
            "text": "Uncaught", "exception": { "description": "Error: boom\n    at HTMLButtonElement.<anonymous>" },
            "stackTrace": { "callFrames": [
                { "url": "http://localhost:1/app.js?v=3", "lineNumber": 4, "columnNumber": 10 }
            ] } } } });
        handle(&msg, &mut loc, &mut HashMap::new(), &sink);
        let got = got.lock().unwrap();
        let Event::Problem(p) = &got[1] else {
            panic!("{got:?}")
        };
        assert_eq!(p.message, "Uncaught Error: boom");
        assert_eq!(
            (p.file.as_deref(), p.line, p.column),
            (Some("app.js"), Some(5), Some(11))
        );
        assert_eq!(p.source, "web");
    }

    /// TB-111: Vite 7 and 8 name the source beside the script, not from the project's root.
    #[test]
    fn a_source_beside_its_script_gets_the_original_line() {
        let mut loc = Locator::new(&project(), 1);
        let map = json!({ "sources": ["page.js"], "mappings": "AAAA;IAEE;AAGA" });
        loc.maps
            .insert("/src/page.js?t=1".into(), SourceMap::parse(&map));
        let f = Frame {
            url: "http://localhost:1/src/page.js?t=1".into(),
            line: 1,
            col: 10,
        };
        assert_eq!(loc.locate(&f), Some(("src/page.js".into(), 3, 3)));
    }

    #[test]
    fn a_server_component_of_next_is_placed_in_its_file() {
        let root = project();
        let at = root.display().to_string().replace('\\', "/");
        std::fs::create_dir_all(root.join(".next/ssr")).unwrap();
        let map = json!({ "sections": [{ "offset": { "line": 17, "column": 0 }, "map": {
            "sources": [format!("file:///{at}/src/page.js")], "mappings": "AAAA;IAEE" } }] });
        std::fs::write(root.join(".next/ssr/[root]_._.js.map"), map.to_string()).unwrap();
        let mut loc = Locator::new(&root, 1);
        let mut f = Frame {
            url: format!(
                "about://React/Prerender/file:///{at}/.next/ssr/%255Broot%255D_._.js?id=x?14"
            ),
            line: 18,
            col: 9,
        };
        for _ in 0..2 {
            assert_eq!(loc.locate(&f), Some(("src/page.js".into(), 3, 3)));
        }
        f.url = "about://React/Prerender/file:///C:/other/x.js?id=x?1".into();
        assert_eq!(loc.locate(&f), None, "nothing outside the project is read");
    }

    /// TB-126: the same error a second time; Next.js prints its place only once.
    #[test]
    fn a_module_that_next_ran_alone_gets_its_own_line() {
        let root = project();
        let at = root.display().to_string().replace('\\', "/");
        let dir = root.join(".next/alone");
        std::fs::create_dir_all(&dir).unwrap();
        let script = "a\nb\n}),\"[project]/src/page.js [app-rsc] (ecmascript)\",((c) => {\n\"use strict\";\n  boom();\n})";
        std::fs::write(dir.join("[root]_._.js"), script).unwrap();
        // line 5 of the script is line 3 of the source
        let map =
            json!({ "sources": [format!("file:///{at}/src/page.js")], "mappings": ";;;;AAEE" });
        std::fs::write(dir.join("[root]_._.js.map"), map.to_string()).unwrap();
        let mut loc = Locator::new(&root, 1);
        let url = format!("about://React/Prerender/file:///{at}/.next/alone/%255Broot%255D_._.js");
        let alone = Frame {
            url: format!(
                "{url}?id=%255Bproject%255D/src/page.js+%255Bapp-rsc%255D+(ecmascript)?14"
            ),
            line: 2,
            col: 2,
        };
        assert_eq!(
            loc.place(&[alone]),
            (Some("src/page.js".into()), Some(3), Some(3))
        );
        let whole = Frame {
            url: format!("{url}?3"),
            line: 4,
            col: 2,
        };
        assert_eq!(
            loc.place(&[whole]),
            (Some("src/page.js".into()), None, None)
        );
    }

    #[test]
    fn webpack_frames_and_foreign_urls() {
        let mut loc = Locator::new(&project(), 1);
        let f = Frame {
            url: "webpack-internal:///(app-pages-browser)/./src/page.js".into(),
            line: 9,
            col: 0,
        };
        assert_eq!(loc.locate(&f), Some(("src/page.js".into(), 10, 1)));
        let other = Frame {
            url: "https://cdn.example/lib.js".into(),
            line: 0,
            col: 0,
        };
        assert_eq!(loc.locate(&other), None);
        assert_eq!(
            loc.place(&[other]).0.as_deref(),
            Some("https://cdn.example/lib.js")
        );
    }

    #[test]
    fn failed_requests_and_console_errors() {
        let (sink, got) = collect();
        let mut loc = Locator::new(&project(), 1);
        let mut req = HashMap::new();
        let ev = |m: &str, p: Value| json!({ "method": m, "params": p });
        handle(
            &ev(
                "Network.requestWillBeSent",
                json!({ "requestId": "7", "request": { "url": "http://localhost:1/api/items" },
            "initiator": { "stack": { "callFrames": [{ "url": "http://localhost:1/app.js", "lineNumber": 1, "columnNumber": 2 }] } } }),
            ),
            &mut loc,
            &mut req,
            &sink,
        );
        handle(
            &ev(
                "Network.responseReceived",
                json!({ "requestId": "7", "response": { "status": 404, "url": "http://localhost:1/api/items" } }),
            ),
            &mut loc,
            &mut req,
            &sink,
        );
        handle(
            &ev(
                "Network.responseReceived",
                json!({ "requestId": "8", "response": { "status": 404, "url": "http://localhost:1/favicon.ico" } }),
            ),
            &mut loc,
            &mut req,
            &sink,
        );
        handle(
            &ev(
                "Network.loadingFailed",
                json!({ "requestId": "9", "errorText": "net::ERR_ABORTED" }),
            ),
            &mut loc,
            &mut req,
            &sink,
        );
        handle(
            &ev(
                "Runtime.consoleAPICalled",
                json!({ "type": "error", "args": [{ "type": "string", "value": "bad" }, { "type": "number", "value": 2 }] }),
            ),
            &mut loc,
            &mut req,
            &sink,
        );
        let got = got.lock().unwrap();
        let problems: Vec<&Problem> = got
            .iter()
            .filter_map(|e| match e {
                Event::Problem(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(problems.len(), 2, "{got:?}");
        assert_eq!(
            problems[0].message,
            "HTTP 404 for http://localhost:1/api/items"
        );
        assert_eq!(
            (problems[0].file.as_deref(), problems[0].line),
            (Some("app.js"), Some(2))
        );
        assert_eq!(problems[0].severity, Severity::Warning);
        assert_eq!(problems[1].message, "bad 2");
    }

    #[test]
    fn page_targets_and_chunks() {
        let t = json!([
            { "id": "A", "type": "page", "url": "https://example.com", "webSocketDebuggerUrl": "ws://localhost/devtools/page/A" },
            { "id": "B", "type": "page", "url": "http://localhost:8200/", "webSocketDebuggerUrl": "ws://localhost/devtools/page/B" }
        ]);
        assert_eq!(
            find_page(&t, "http://localhost:8200"),
            Some(("B".into(), "/devtools/page/B".into()))
        );
        assert_eq!(dechunk("4\r\nabcd\r\n2\r\nef\r\n0\r\n\r\n"), "abcdef");
        assert!(complete(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"));
        assert!(!complete(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nok"));
        assert!(complete(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n"
        ));
    }
}
