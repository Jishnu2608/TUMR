//! TB-47: a syntax error in a file that was just saved. Expo sends it only to the app's screen
//! and writes nothing to its log; React Native's log has it without the file. So Metro is asked
//! to translate that one file, and answers with file, line and message.

use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tumr_adapter::problems::parse_line;
use tumr_adapter::{Problem, Severity};

/// Metro translates one file in well under a second; a busy one may take longer.
const ANSWER: Duration = Duration::from_secs(10);
/// An error's answer is a few kilobytes.
const LARGEST: u64 = 256 * 1024;

/// The path to ask Metro for, or `None` for a file that is no part of the app.
fn request(rel: &str) -> Option<String> {
    let name = rel.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let code = matches!(ext, "js" | "jsx" | "ts" | "tsx");
    // tests, type declarations and tool settings never reach the app
    let outside = rel.split('/').any(|p| p == "__tests__" || p == "__mocks__")
        || [".test", ".spec", ".d", ".config"]
            .iter()
            .any(|e| stem.ends_with(e));
    if !code || outside || name.starts_with('.') {
        return None;
    }
    let file = &rel[..rel.len() - ext.len() - 1];
    let mut path = String::from("/");
    for b in file.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            path.push(char::from(b));
        } else {
            let _ = write!(path, "%{b:02X}");
        }
    }
    // only this file (`shallow`), without what it imports
    Some(format!(
        "{path}.bundle?platform=android&dev=true&minify=false&shallow=true&modulesOnly=true&runModule=false"
    ))
}

/// The error Metro finds in the saved file, if any.
pub(crate) fn error_in(port: u16, rel: &str, root: &Path) -> Option<Problem> {
    let path = request(rel)?;
    let mut s = std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        Duration::from_secs(1),
    )
    .ok()?;
    s.set_read_timeout(Some(ANSWER)).ok()?;
    write!(s, "GET {path} HTTP/1.0\r\nHost: localhost:{port}\r\n\r\n").ok()?;
    let mut head = [0u8; 12];
    s.read_exact(&mut head).ok()?;
    // a good file: its code follows, nobody needs it
    if !head.starts_with(b"HTTP/1.") || &head[9..12] != b"500" {
        return None;
    }
    let mut rest = Vec::new();
    let _ = s.take(LARGEST).read_to_end(&mut rest);
    let text = String::from_utf8_lossy(&rest);
    let (_, body) = text.split_once("\r\n\r\n")?;
    problem(&serde_json::from_str(body).ok()?, rel, root)
}

/// `{ "type": "TransformError", "lineNumber": 105, "column": 17, "message": "SyntaxError: … " }`
fn problem(v: &Value, rel: &str, root: &Path) -> Option<Problem> {
    // a file Metro cannot resolve this way says nothing about its code
    if v["type"] != "TransformError" && v["name"] != "SyntaxError" {
        return None;
    }
    // the first line; a drawing of the code follows
    let message = v["message"].as_str()?.lines().next()?.trim();
    let number = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok());
    let read = parse_line(message, root);
    let text = read
        .as_ref()
        .map_or_else(|| message.to_string(), |p| p.message.clone());
    Some(Problem {
        severity: Severity::Error,
        message: text,
        file: Some(rel.to_string()),
        line: read.as_ref().and_then(|p| p.line).or(number("lineNumber")),
        column: read.as_ref().and_then(|p| p.column).or(number("column")),
        source: "metro".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_code_is_asked_for() {
        let r = request("src/my screens/Home.tsx").unwrap();
        assert!(r.starts_with("/src/my%20screens/Home.bundle?"), "{r}");
        assert!(r.contains("shallow=true"));
        for f in [
            "README.md",
            "app.json",
            "metro.config.js",
            ".eslintrc.js",
            "types/x.d.ts",
            "src/__tests__/a.ts",
            "src/calc.test.ts",
        ] {
            assert_eq!(request(f), None, "{f}");
        }
    }
}
