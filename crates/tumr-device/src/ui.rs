//! DEV-006: UI tree (`uiautomator dump`) in a compact form for agents, plus input that works on
//! any device through adb (`input tap|swipe|text|keyevent`). Emulators use gRPC for touch and
//! text ([`crate::grpc`]); adb is the fallback.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::adb;

/// One meaningful node: it has text, a description, an id, or can be clicked / scrolled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UiNode {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub desc: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// Class without the package (`TextView`).
    pub class: String,
    /// `[left, top, right, bottom]` in device pixels.
    pub bounds: [i32; 4],
    pub center: [i32; 2],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clickable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scrollable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub focused: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub package: String,
}

/// Drops everything that does not belong to `app`; `false` when only others were there.
pub fn keep_only(nodes: &mut Vec<UiNode>, app: &str) -> bool {
    let all = nodes.len();
    nodes.retain(|n| n.package == app);
    all == 0 || !nodes.is_empty()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#10;", "\n")
        .replace("&amp;", "&")
}

/// Value of `name="…"` inside one tag.
fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let key = format!(" {name}=\"");
    let Some(at) = tag.find(&key) else { return "" };
    let start = at + key.len();
    tag[start..]
        .find('"')
        .map_or("", |end| &tag[start..start + end])
}

/// `[x1,y1][x2,y2]`
fn parse_bounds(b: &str) -> Option<[i32; 4]> {
    let nums: Vec<i32> = b
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    (nums.len() == 4).then(|| [nums[0], nums[1], nums[2], nums[3]])
}

/// Parses `uiautomator dump` XML into the meaningful nodes, in document order.
#[must_use]
pub fn parse_dump(xml: &str) -> Vec<UiNode> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<node ") {
        let tail = &rest[at..];
        let end = tail.find('>').unwrap_or(tail.len());
        let tag = &tail[..end];
        rest = &tail[end.min(tail.len())..];
        let text = unescape(attr(tag, "text"));
        let desc = unescape(attr(tag, "content-desc"));
        let id = attr(tag, "resource-id").to_string();
        let clickable = attr(tag, "clickable") == "true";
        let scrollable = attr(tag, "scrollable") == "true";
        if text.is_empty() && desc.is_empty() && id.is_empty() && !clickable && !scrollable {
            continue;
        }
        let Some(b) = parse_bounds(attr(tag, "bounds")) else {
            continue;
        };
        let class = attr(tag, "class");
        out.push(UiNode {
            text,
            desc,
            id,
            class: class.rsplit('.').next().unwrap_or(class).to_string(),
            bounds: b,
            center: [i32::midpoint(b[0], b[2]), i32::midpoint(b[1], b[3])],
            clickable,
            scrollable,
            focused: attr(tag, "focused") == "true",
            package: attr(tag, "package").to_string(),
        });
    }
    out
}

/// TB-53: where Chrome draws its page, and the page's top on the screen: the page is `height`
/// pixels high and ends with Chrome's drawing area (its toolbar above may slide away).
#[must_use]
pub fn chrome_page_origin(nodes: &[UiNode], height: i32) -> Option<[i32; 2]> {
    let area = nodes
        .iter()
        .find(|n| n.id.ends_with(":id/compositor_view_holder"))?
        .bounds;
    let top = area[3] - height;
    // a page higher than the area (its toolbar is being hidden) starts at the area's top
    Some([area[0], top.max(area[1])])
}

const DUMP_PATH: &str = "/data/local/tmp/tumr_ui.xml";

/// TB-86: TUMR's own reader (`screen/Screen.java`). Android's `uiautomator dump` gives up on a screen
/// that never stands still, such as the first page of a new Expo project.
const READER: &[u8] = include_bytes!("../screen/screen.dex");

/// Puts the reader on the device once (named after its content, so a newer TUMR brings its own) and
/// reads the screen with it.
fn read_command() -> String {
    static COMMAND: OnceLock<String> = OnceLock::new();
    COMMAND
        .get_or_init(|| {
            let name = Sha256::digest(READER)[..6]
                .iter()
                .fold(String::new(), |s, b| format!("{s}{b:02x}"));
            let dir = "/data/local/tmp";
            let file = format!("{dir}/tumr_screen_{name}.dex");
            let code = base64::engine::general_purpose::STANDARD.encode(READER);
            format!(
                "[ -s {file} ] || {{ rm -f {dir}/tumr_screen_*; echo {code} | base64 -d > {file}.new && chmod 444 {file}.new && mv {file}.new {file}; }}; \
                 CLASSPATH={file}:/system/framework/uiautomator.jar app_process / com.tumr.device.Screen {DUMP_PATH} >/dev/null 2>&1; \
                 cat {DUMP_PATH}; rm -f {DUMP_PATH}"
            )
        })
        .clone()
}

/// One dump at a time per device: Android runs a single `uiautomator`, and a second one ends with
/// no file. TUMR's own checks (dialogs over the app, phone health) read the screen too.
fn turn(serial: &str) -> Arc<Mutex<()>> {
    static TURNS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    TURNS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(serial.to_string())
        .or_default()
        .clone()
}

/// TB-10: whether a web page on the screen gave no content. A `WebView` fills in its tree only
/// once something reads the screen, so the first reading after an app started finds it empty.
#[must_use]
pub fn has_empty_web_view(xml: &str) -> bool {
    xml.split("<node ").skip(1).any(|n| {
        let tag = n.split('>').next().unwrap_or("");
        tag.ends_with('/')
            && attr(&format!(" {tag}"), "class") == "android.webkit.WebView"
            && parse_bounds(attr(&format!(" {tag}"), "bounds"))
                .is_some_and(|b| b[2] > b[0] && b[3] > b[1])
    })
}

/// Dumps the current UI tree (1–3 s; a screen that keeps moving is read as it is after 3 s).
pub fn dump(port: u16, serial: &str) -> Result<Vec<UiNode>, String> {
    dump_xml(port, serial).map(|xml| parse_dump(&xml))
}

/// The current UI tree as Android gives it ([`parse_dump`], [`has_empty_web_view`]).
pub fn dump_xml(port: u16, serial: &str) -> Result<String, String> {
    let turn = turn(serial);
    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    let mut last = String::new();
    // Android's own tool second, for a device on which TUMR's reader does not run
    let androids =
        format!("uiautomator dump {DUMP_PATH} >/dev/null 2>&1; cat {DUMP_PATH}; rm -f {DUMP_PATH}");
    for command in [&read_command(), &androids] {
        let out = adb::shell_bytes(port, serial, command, Duration::from_secs(30))
            .map_err(|e| e.to_string())?;
        let xml = String::from_utf8_lossy(&out).into_owned();
        if xml.contains("<hierarchy") {
            return Ok(xml);
        }
        last = xml;
        std::thread::sleep(Duration::from_millis(500));
    }
    if last.trim().is_empty() || last.contains("No such file") {
        return Err(
            "the device did not describe its screen: it is busy or the screen keeps moving; try again in a moment".into(),
        );
    }
    Err(format!(
        "the device could not describe its screen: {}",
        last.trim().chars().take(200).collect::<String>()
    ))
}

/// Android keys by friendly name → `KEYCODE_*`.
#[must_use]
pub fn keycode(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "home" => "KEYCODE_HOME",
        "back" => "KEYCODE_BACK",
        "recents" | "app_switch" => "KEYCODE_APP_SWITCH",
        "enter" => "KEYCODE_ENTER",
        "delete" | "backspace" => "KEYCODE_DEL",
        "tab" => "KEYCODE_TAB",
        "escape" | "esc" => "KEYCODE_ESCAPE",
        "menu" => "KEYCODE_MENU",
        "power" => "KEYCODE_POWER",
        "volume_up" => "KEYCODE_VOLUME_UP",
        "volume_down" => "KEYCODE_VOLUME_DOWN",
        "up" => "KEYCODE_DPAD_UP",
        "down" => "KEYCODE_DPAD_DOWN",
        "left" => "KEYCODE_DPAD_LEFT",
        "right" => "KEYCODE_DPAD_RIGHT",
        "wakeup" => "KEYCODE_WAKEUP",
        _ => return None,
    })
}

pub fn key(port: u16, serial: &str, name: &str) -> Result<(), String> {
    let code = keycode(name).ok_or_else(|| format!("unknown key '{name}'"))?;
    adb::shell(port, serial, &format!("input keyevent {code}"))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn tap(port: u16, serial: &str, x: i32, y: i32) -> Result<(), String> {
    adb::shell(port, serial, &format!("input tap {x} {y}"))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn swipe(
    port: u16,
    serial: &str,
    from: (i32, i32),
    to: (i32, i32),
    ms: u64,
) -> Result<(), String> {
    adb::shell(
        port,
        serial,
        &format!("input swipe {} {} {} {} {ms}", from.0, from.1, to.0, to.1),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// `input text` needs spaces as `%s` and shell metacharacters escaped.
#[must_use]
pub fn shell_text(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        match c {
            ' ' => s.push_str("%s"),
            c if c.is_ascii_alphanumeric() || "._-,@:/".contains(c) => s.push(c),
            c => {
                s.push('\\');
                s.push(c);
            }
        }
    }
    s
}

pub fn text(port: u16, serial: &str, text: &str) -> Result<(), String> {
    if text.chars().any(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Err(
            "adb input supports printable ASCII only; use an emulator (gRPC) for other text".into(),
        );
    }
    adb::shell(port, serial, &format!("input text {}", shell_text(text)))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.x" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]"><node index="0" text="Hello &amp; welcome" resource-id="com.x:id/title" class="android.widget.TextView" package="com.x" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[42,200][1038,290]" /><node index="1" text="" resource-id="" class="android.widget.Button" package="com.x" content-desc="Increment" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[900,2100][1040,2240]" /></node></hierarchy>"#;

    /// TB-117: a notification over the app was handed to an agent, with its sender and text.
    #[test]
    fn a_notification_over_the_app_is_not_read() {
        let note = DUMP
            .replace("com.x", "com.android.systemui")
            .replace("Hello &amp; welcome", "a private message");
        let mut nodes = parse_dump(&note);
        assert_ne!(nodes.len(), 0);
        assert!(
            !keep_only(&mut nodes, "com.x"),
            "only the notification was there"
        );
        assert_eq!(nodes.len(), 0);
        assert!(
            keep_only(&mut Vec::new(), "com.x"),
            "an app without parts is no reason to refuse"
        );
        let mut both = parse_dump(DUMP);
        let mine = both.len();
        both.extend(parse_dump(&note));
        assert!(keep_only(&mut both, "com.x"));
        assert_eq!(both.len(), mine);
        assert!(both.iter().all(|n| n.text != "a private message"));
    }

    /// TB-53: numbers of the vivo X200T, 2026-12-23.
    #[test]
    fn where_chromes_page_starts() {
        let xml = r#"<hierarchy><node class="android.widget.FrameLayout" resource-id="com.android.chrome:id/compositor_view_holder" bounds="[0,132][1080,2284]" /></hierarchy>"#;
        let nodes = parse_dump(xml);
        assert_eq!(chrome_page_origin(&nodes, 1995), Some([0, 289]));
        assert_eq!(chrome_page_origin(&nodes, 2300), Some([0, 132]));
        assert_eq!(chrome_page_origin(&[], 1995), None);
    }

    #[test]
    fn an_empty_web_view_is_seen() {
        // TB-10: the two readings of one page, shortened (emulator, API 36)
        let first = r#"<hierarchy rotation="0"><node index="0" class="android.widget.FrameLayout" bounds="[0,0][1080,2400]"><node NAF="true" index="0" text="" class="android.webkit.WebView" clickable="true" bounds="[0,0][1080,2400]" hint="" /></node></hierarchy>"#;
        let second = r#"<hierarchy rotation="0"><node index="0" class="android.webkit.WebView" bounds="[0,0][1080,2400]"><node index="0" class="android.webkit.WebView" bounds="[0,0][1080,2400]"><node text="PAGE" class="android.widget.TextView" bounds="[20,120][900,200]" /></node></node></hierarchy>"#;
        assert!(has_empty_web_view(first));
        assert!(!has_empty_web_view(second));
        let hidden = first.replace("[0,0][1080,2400]", "[0,0][0,0]");
        assert!(!has_empty_web_view(&hidden));
        assert!(!has_empty_web_view("<hierarchy></hierarchy>"));
    }

    #[test]
    fn dumps_of_one_device_take_turns() {
        let first = turn("emulator-1");
        let held = first.lock().unwrap();
        assert!(turn("emulator-1").try_lock().is_err());
        assert!(turn("emulator-2").try_lock().is_ok(), "other devices go on");
        drop(held);
        assert!(turn("emulator-1").try_lock().is_ok());
    }

    #[test]
    fn compact_tree_keeps_meaningful_nodes() {
        let n = parse_dump(DUMP);
        assert_eq!(n.len(), 2, "plain layout containers are dropped");
        assert_eq!(n[0].text, "Hello & welcome");
        assert_eq!(n[0].id, "com.x:id/title");
        assert_eq!(n[0].class, "TextView");
        assert_eq!(n[0].center, [540, 245]);
        assert!(n[1].clickable && n[1].focused);
        assert_eq!(n[1].desc, "Increment");
        let json = serde_json::to_string(&n[0]).unwrap();
        assert!(
            !json.contains("clickable"),
            "false flags are left out: {json}"
        );
    }

    #[test]
    fn keys_and_text_escaping() {
        assert_eq!(keycode("Home"), Some("KEYCODE_HOME"));
        assert_eq!(keycode("recents"), Some("KEYCODE_APP_SWITCH"));
        assert_eq!(keycode("reboot"), None);
        assert_eq!(shell_text("hi there"), "hi%sthere");
        assert_eq!(shell_text("a;b&c"), "a\\;b\\&c");
        assert_eq!(shell_text("me@x.io"), "me@x.io");
    }

    #[test]
    fn bounds() {
        assert_eq!(parse_bounds("[0,10][20,30]"), Some([0, 10, 20, 30]));
        assert_eq!(parse_bounds("bogus"), None);
    }
}
