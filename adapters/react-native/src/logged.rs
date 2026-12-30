//! TB-49: the errors an app logged, with their own stacks. The device log has only the message (and
//! for a render error the component's place), so two bugs with one message looked like one, and
//! the place was not the line that threw. React Native keeps the newest console messages and
//! hands them to every debugger that connects through Metro: TUMR connects for a moment, reads
//! them and leaves.
//!
//! Only where Metro says that the app takes several debuggers: before, a second one would have
//! ended the developer's own.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// The whole visit; the messages arrive within about 0.1 s.
const VISIT: Duration = Duration::from_secs(3);
/// An app that logs without end must not keep TUMR reading.
const MOST_MESSAGES: usize = 5000;

/// One error the app logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// Device time in ms, as in the device log.
    pub at_ms: u64,
    /// `TypeError: x is not a function`; for `console.error("text")` the text's first line.
    pub message: String,
    /// Where it was thrown (or logged), innermost first.
    pub frames: Vec<Frame>,
}

/// A position in a Metro bundle (1-based line, 0-based column, as Metro's `/symbolicate` asks).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Frame {
    pub method: String,
    pub url: String,
    pub line: u32,
    pub column: u32,
}

/// The errors `package` logged on the device; empty when nobody can tell.
#[must_use]
pub fn errors(port: u16, package: &str) -> Vec<Logged> {
    let start = Instant::now();
    let Some(list) = get(port, "/json/list") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for path in pages(&list, package) {
        read_page(port, &path, start, &mut out);
    }
    out
}

/// The debugger addresses (path and query) of the app's pages that take several debuggers.
pub(crate) fn pages(list: &Value, package: &str) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            p["appId"] == package
                && p["reactNative"]["capabilities"]["supportsMultipleDebuggers"] == true
        })
        .filter_map(|p| {
            let url = p["webSocketDebuggerUrl"].as_str()?;
            let at = url.find("/inspector/")?;
            Some(url[at..].to_string())
        })
        .collect()
}

fn connect(port: u16) -> Option<TcpStream> {
    let s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1));
    let s = s.ok()?;
    s.set_read_timeout(Some(VISIT)).ok()?;
    s.set_write_timeout(Some(VISIT)).ok()?;
    Some(s)
}

pub(crate) fn get(port: u16, path: &str) -> Option<Value> {
    serde_json::from_str(&text(port, path, 1 << 20, VISIT)?).ok()
}

/// What Metro serves at `path`, at most `most` bytes.
pub(crate) fn text(port: u16, path: &str, most: u64, wait: Duration) -> Option<String> {
    use std::io::{Read, Write};
    let mut s = connect(port)?;
    s.set_read_timeout(Some(wait)).ok()?;
    // HTTP/1.0: the answer ends with the connection and comes in one piece
    write!(s, "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n").ok()?;
    let mut raw = Vec::new();
    let _ = s.take(most).read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (_, body) = text.split_once("\r\n\r\n")?;
    Some(body.to_string())
}

type Debugger = tungstenite::WebSocket<TcpStream>;

/// A debugger's connection to one page.
fn debugger(port: u16, path: &str) -> Option<Debugger> {
    use tungstenite::client::IntoClientRequest;
    use tungstenite::http::HeaderValue;
    let mut request = format!("ws://127.0.0.1:{port}{path}")
        .into_client_request()
        .ok()?;
    // Metro takes debuggers of its own address only (no web page of someone else); Expo's hangs
    // up on `localhost`
    let own = HeaderValue::from_str(&format!("http://127.0.0.1:{port}")).ok()?;
    request.headers_mut().insert("Origin", own);
    let (ws, _) = tungstenite::client::client(request, connect(port)?).ok()?;
    Some(ws)
}

/// Both sides say goodbye, so the app does not wait for a debugger that is gone.
fn leave(mut ws: Debugger) {
    let _ = ws.close(None);
    let _ = ws.flush();
}

/// Reads the kept messages of one page into `out`.
fn read_page(port: u16, path: &str, start: Instant, out: &mut Vec<Logged>) -> Option<()> {
    use tungstenite::Message;
    let mut ws = debugger(port, path)?;
    let ask = json!({ "id": 1, "method": "Runtime.enable" });
    ws.send(Message::text(ask.to_string())).ok()?;
    for _ in 0..MOST_MESSAGES {
        if start.elapsed() > VISIT {
            break;
        }
        let Ok(m) = ws.read() else { break };
        let Message::Text(t) = m else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            continue;
        };
        // the answer comes after everything the app had kept
        if v["id"] == 1 {
            break;
        }
        out.extend(logged(&v));
    }
    leave(ws);
    Some(())
}

/// MATE-115: what React Native does itself with every change it takes (`HMRClient.js`), for the
/// screen that opened a moment after that.
const CLEAR: &str = "(() => { for (const [id, m] of __r.getModules()) if (m.isInitialized && /LogBox[\\\\/]LogBox\\.js$/.test(m.verboseName || '')) { __r.importDefault(id).clearAllLogs(); return true; } return false; })()";

/// Errors within this time before a save can still be opening their screen.
const OPENS_LATE: Duration = Duration::from_secs(15);
/// Metro needs longer than this to make the code of a save, so an error that comes sooner belongs
/// to the code before.
const OLD_CODE: u64 = 200;
/// By then the app has run the saved code.
const HAS_RUN: Duration = Duration::from_millis(1800);
/// How long an error in the log needs at most until it is in the problem list.
const LISTED: Duration = Duration::from_millis(1500);

/// MATE-115: a repair that is saved in the moment in which the error appears. React Native clears
/// its error screen when the repair arrives, but that screen opens a little later and then stays
/// over an app that is fine. Clears it when the newest error is from before the save, and says so,
/// as the error may have reached the problem list after the repair too (TB-110).
pub(crate) fn clear_late_screen(
    ctx: &tumr_adapter::AdapterContext,
    port: u16,
    package: &str,
    files: &[String],
    sink: &tumr_adapter::Sink,
) {
    let (sink, files) = (sink.clone(), files.to_vec());
    let saved = files
        .iter()
        .filter_map(|f| {
            let at = std::fs::metadata(ctx.project.join(f))
                .ok()?
                .modified()
                .ok()?;
            at.duration_since(std::time::UNIX_EPOCH).ok()
        })
        .max();
    let Some(saved) = saved else { return };
    let (adb, serial) = (ctx.device.adb.port, ctx.device.serial.clone());
    let package = package.to_string();
    std::thread::spawn(move || {
        let now = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
        };
        std::thread::sleep((saved + HAS_RUN).saturating_sub(now()));
        let shell = |cmd: &str| tumr_device::adb::shell(adb, &serial, cmd).unwrap_or_default();
        // the save in the device's time
        let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
        let Ok(theirs) = shell("date +%s%3N").trim().parse::<u64>() else {
            return;
        };
        let saved = theirs.saturating_sub(ms(now()).saturating_sub(ms(saved)));
        let from = saved.saturating_sub(ms(OPENS_LATE));
        let errors = || {
            shell(&format!(
                "logcat -d -v epoch -T {}.{:03} -s ReactNativeJS:E",
                from / 1000,
                from % 1000
            ))
        };
        if late(&errors(), saved) {
            for path in pages(&get(port, "/json/list").unwrap_or_default(), &package) {
                let _ = run(port, &path, CLEAR);
            }
            // the error's last lines are read by now; and no newer error has come
            std::thread::sleep(LISTED);
            if late(&errors(), saved) {
                sink(tumr_adapter::Event::Repaired { files });
            }
        }
    });
}

/// Whether the newest error in the device's log (`-v epoch`) is of the code before the save.
fn late(log: &str, saved: u64) -> bool {
    let times = log.lines().filter_map(|l| {
        let (s, ms) = l.split_whitespace().next()?.split_once('.')?;
        Some(s.parse::<u64>().ok()? * 1000 + ms.get(..3)?.parse::<u64>().ok()?)
    });
    times.max().is_some_and(|t| t < saved + OLD_CODE)
}

/// Runs `code` in the app.
pub(crate) fn run(port: u16, path: &str, code: &str) -> Option<Value> {
    use tungstenite::Message;
    let start = Instant::now();
    let mut ws = debugger(port, path)?;
    let ask = json!({ "id": 1, "method": "Runtime.evaluate",
        "params": { "expression": code, "returnByValue": true } });
    ws.send(Message::text(ask.to_string())).ok()?;
    let mut answer = None;
    while start.elapsed() < VISIT && answer.is_none() {
        let Ok(m) = ws.read() else { break };
        let Message::Text(t) = m else { continue };
        answer = serde_json::from_str::<Value>(&t)
            .ok()
            .filter(|v| v["id"] == 1);
    }
    leave(ws);
    answer
}

/// A debugger message → the error in it.
fn logged(v: &Value) -> Option<Logged> {
    let p = &v["params"];
    let (thrown, calls) = match v["method"].as_str()? {
        "Runtime.consoleAPICalled" if p["type"] == "error" => {
            let args = p["args"].as_array()?;
            let e = args.iter().find(|a| a["subtype"] == "error");
            (e.or_else(|| args.first())?, &p["stackTrace"])
        }
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            (&d["exception"], &d["stackTrace"])
        }
        _ => return None,
    };
    let text = thrown["description"]
        .as_str()
        .or_else(|| thrown["value"].as_str())?;
    let mut frames: Vec<Frame> = text.lines().filter_map(frame).collect();
    if frames.is_empty() {
        frames = call_frames(calls);
    }
    Some(Logged {
        // JavaScript's time is a float with parts of a ms
        at_ms: whole(&p["timestamp"])?,
        message: text.lines().next()?.trim().to_string(),
        frames,
    })
}

/// A non-negative number without its fraction.
fn whole(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    let text = format!("{:.0}", v.as_f64()?.trunc());
    text.parse().ok()
}

/// `    at press (http://localhost:8081/index.bundle//&platform=android:86195:26)`; the column in
/// a stack is 1-based.
fn frame(line: &str) -> Option<Frame> {
    let rest = line.trim().strip_prefix("at ")?;
    let (method, place) = match rest.find("(http") {
        Some(i) => (rest[..i].trim(), rest[i + 1..].strip_suffix(')')?),
        None if rest.starts_with("http") => ("", rest),
        None => return None,
    };
    let (rest, column) = place.rsplit_once(':')?;
    let (url, line) = rest.rsplit_once(':')?;
    Some(Frame {
        method: method.to_string(),
        url: url.to_string(),
        line: line.parse().ok()?,
        column: column.parse::<u32>().ok()?.saturating_sub(1),
    })
}

/// The debugger's own form of a stack: line and column 0-based.
fn call_frames(stack: &Value) -> Vec<Frame> {
    let num = |v: &Value| u32::try_from(v.as_u64()?).ok();
    stack["callFrames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let url = f["url"].as_str().filter(|u| u.starts_with("http"))?;
            Some(Frame {
                method: f["functionName"].as_str().unwrap_or("").to_string(),
                url: url.to_string(),
                line: num(&f["lineNumber"])? + 1,
                column: num(&f["columnNumber"])?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from React Native 0.88.1 on 2026-12-23 (stack shortened).
    fn live() -> Value {
        json!({ "method": "Runtime.consoleAPICalled", "params": {
            "type": "error", "timestamp": 1_798_004_605_123.5, "executionContextId": 1,
            "args": [{ "className": "Error", "subtype": "error", "type": "object", "objectId": "2",
                "description": "Error: boom\n    at dot (http://localhost:8081/index.bundle//&platform=android&dev=true:86339:24)\n    at run (native)\n    at press (http://localhost:8081/index.bundle//&platform=android&dev=true:86201:19)" }],
            "stackTrace": { "callFrames": [{ "functionName": "overrideMethod", "lineNumber": 46546, "columnNumber": 38, "url": "http://localhost:8081/index.bundle" }] } } })
    }

    /// MATE-115
    #[test]
    fn only_an_error_from_before_the_save_is_cleared() {
        let log = "--------- beginning of main\n         1798392012.544  7114  7150 E ReactNativeJS: { [Error: M115]\n         1798392012.600  7114  7150 E ReactNativeJS:   isComponentError: true }\n";
        let error = 1_798_392_012_600;
        assert!(late(log, error + 40), "repaired at once");
        assert!(late(log, error - 100), "the clocks differ a little");
        assert!(!late(log, error - 500), "the saved code has an error too");
        assert!(!late("", error), "nothing to clear");
    }

    #[test]
    fn an_error_has_its_own_stack() {
        let e = logged(&live()).unwrap();
        assert_eq!(e.message, "Error: boom");
        assert_eq!(e.at_ms, 1_798_004_605_123);
        let at = e
            .frames
            .iter()
            .map(|f| (f.method.as_str(), f.line, f.column));
        assert_eq!(
            at.collect::<Vec<_>>(),
            [("dot", 86339, 23), ("press", 86201, 18)]
        );
        assert!(e.frames[0].url.ends_with("&platform=android&dev=true"));
    }

    #[test]
    fn a_logged_text_is_placed_where_it_was_logged() {
        let mut v = live();
        v["params"]["args"] = json!([{ "type": "string", "value": "no network\nretry" }]);
        let e = logged(&v).unwrap();
        assert_eq!(e.message, "no network");
        assert_eq!((e.frames[0].line, e.frames[0].column), (46547, 38));
        v["params"]["type"] = json!("log");
        assert_eq!(logged(&v), None);
        assert_eq!(logged(&json!({ "id": 1, "result": {} })), None);
    }

    #[test]
    fn only_the_app_and_only_beside_other_debuggers() {
        let page = |app: &str, many: bool| {
            json!({ "appId": app, "webSocketDebuggerUrl": format!("ws://localhost:8081/inspector/debug?device=a&page={app}"),
                "reactNative": { "capabilities": { "supportsMultipleDebuggers": many } } })
        };
        let list = json!([
            page("x.app", true),
            page("y.app", true),
            page("x.app", false)
        ]);
        assert_eq!(
            pages(&list, "x.app"),
            ["/inspector/debug?device=a&page=x.app"]
        );
        assert_eq!(pages(&json!({}), "x.app"), Vec::<String>::new());
    }
}
