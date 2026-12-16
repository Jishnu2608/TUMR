//! TB-09: errors of a web page in a `WebView` and of Flutter code inside an Android app, read from
//! the app's device log (Android writes both there), so they become problems with file and line.

/// An error a `WebView`'s page logged: `chromium: [INFO:CONSOLE(21)] "Uncaught Error: boom",
/// source: http://localhost:5301/src/main.ts (21)`. Only uncaught errors and `console.error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageError {
    pub message: String,
    pub url: String,
    pub line: u32,
}

#[must_use]
pub fn parse_page_error(tag: &str, msg: &str) -> Option<PageError> {
    if tag != "chromium" {
        return None;
    }
    // `CONSOLE(21)]` (older WebView, the emulator) or `CONSOLE:21]` (newer WebView, POC phone)
    let rest = msg.split("CONSOLE").nth(1)?;
    let rest = rest.strip_prefix('(').or_else(|| rest.strip_prefix(':'))?;
    let (line, rest) = rest.split_once(']')?;
    let line = line.trim_end_matches(')');
    let level_error = msg.contains(":ERROR:") || msg.starts_with("[ERROR");
    let rest = rest.trim().strip_prefix('"')?;
    let (message, source) = rest.rsplit_once("\", source: ")?;
    if !(level_error || message.starts_with("Uncaught")) {
        return None;
    }
    let url = source
        .rsplit_once(" (")
        .map_or(source, |(u, _)| u)
        .trim()
        .to_string();
    Some(PageError {
        message: message.to_string(),
        url,
        line: line.trim().parse().ok()?,
    })
}

/// The dev server port of a page URL (`http://localhost:5301/…`, `http://10.0.2.2:5301/…`).
#[must_use]
pub fn dev_port(url: &str) -> Option<u16> {
    let rest = url.strip_prefix("http://")?;
    let host = rest.split('/').next()?;
    host.rsplit_once(':')?.1.parse().ok()
}

/// A Flutter error with the first frame in the app's own code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlutterError {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub stack: Vec<String>,
}

/// Groups `flutter` log lines (`(time, level, tag, message)`) into errors: an `Unhandled
/// Exception:` or an `EXCEPTION CAUGHT BY …` block, with the frames that follow it.
#[must_use]
pub fn flutter_errors(lines: &[(u64, char, String, String)]) -> Vec<FlutterError> {
    let mut out: Vec<FlutterError> = Vec::new();
    let mut open = false;
    for (_, _, tag, msg) in lines {
        if tag != "flutter" {
            continue;
        }
        let m = msg.trim();
        if let Some(i) = m.find("Unhandled Exception: ") {
            out.push(FlutterError {
                message: m[i + "Unhandled Exception: ".len()..].to_string(),
                file: None,
                line: None,
                column: None,
                stack: Vec::new(),
            });
            open = true;
        } else if m.contains("EXCEPTION CAUGHT BY") {
            out.push(FlutterError {
                message: String::new(),
                file: None,
                line: None,
                column: None,
                stack: Vec::new(),
            });
            open = true;
        } else if open {
            let Some(e) = out.last_mut() else { continue };
            if m.starts_with('#') {
                e.stack.push(m.to_string());
                if e.file.is_none() {
                    if let Some(loc) = app_frame(m) {
                        (e.file, e.line, e.column) = (Some(loc.0), Some(loc.1), loc.2);
                    }
                }
            } else if e.message.is_empty() && !m.is_empty() && !m.starts_with('═') {
                // `The following StateError was thrown …:` then the message
                if !m.starts_with("The following") {
                    e.message = m.to_string();
                }
            } else if m.starts_with('═') || m.is_empty() {
                open = !e.stack.is_empty() || e.message.is_empty();
            }
        }
    }
    out.retain(|e| !e.message.is_empty());
    out
}

/// `#0 main (package:demo/main.dart:12:5)` → `lib/main.dart`, 12, 5; not Flutter's own packages.
fn app_frame(frame: &str) -> Option<(String, u32, Option<u32>)> {
    let inner = frame.rsplit_once('(')?.1.trim_end_matches(')');
    let path = inner.strip_prefix("package:")?;
    let (pkg, rest) = path.split_once('/')?;
    if pkg == "flutter" || pkg.starts_with("flutter_") || pkg == "dart" {
        return None;
    }
    let mut it = rest.rsplitn(3, ':');
    let (c, l, file) = (it.next()?, it.next()?, it.next()?);
    Some((format!("lib/{file}"), l.parse().ok()?, c.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_error_from_the_webview_log() {
        let e = parse_page_error(
            "chromium",
            r#"[INFO:CONSOLE(21)] "Uncaught Error: boom", source: http://localhost:5301/src/main.ts (21)"#,
        )
        .unwrap();
        assert_eq!(e.message, "Uncaught Error: boom");
        assert_eq!(e.url, "http://localhost:5301/src/main.ts");
        assert_eq!(e.line, 21);
        assert_eq!(dev_port(&e.url), Some(5301));
        assert_eq!(dev_port("http://10.0.2.2:5302/src/a.ts"), Some(5302));
        // newer WebView (seen on the phone): a colon instead of brackets
        let n = parse_page_error(
            "chromium",
            r#"[INFO:CONSOLE:21] "Uncaught Error: boom", source: http://localhost:64436/src/main.ts (21)"#,
        )
        .unwrap();
        assert_eq!(
            (n.line, n.url.as_str()),
            (21, "http://localhost:64436/src/main.ts")
        );
        assert!(
            parse_page_error(
                "chromium",
                r#"[INFO:CONSOLE(3)] "hello", source: http://x/a.js (3)"#
            )
            .is_none(),
            "plain log"
        );
        assert!(parse_page_error(
            "MateWeb",
            r#"[INFO:CONSOLE(3)] "Uncaught x", source: http://x/a.js (3)"#
        )
        .is_none());
    }

    #[test]
    fn a_flutter_error_with_the_app_frame() {
        let l = |m: &str| (0u64, 'E', "flutter".to_string(), m.to_string());
        let lines = vec![
            l("[ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: Bad state: boom"),
            l("#0      throwIt (package:flutter/src/foundation/x.dart:1:1)"),
            l("#1      _CounterState.tap (package:demo/main.dart:42:7)"),
            l(""),
        ];
        let e = flutter_errors(&lines);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].message, "Bad state: boom");
        assert_eq!(
            (e[0].file.as_deref(), e[0].line, e[0].column),
            (Some("lib/main.dart"), Some(42), Some(7))
        );
        assert_eq!(flutter_errors(&[l("I/flutter: hello")]).len(), 0);
    }
}
