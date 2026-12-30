//! Shared parsers that turn tool output lines into [`Problem`]s with file and line.
//!
//! | Tool | Example |
//! |---|---|
//! | kotlinc (K2) | `e: file:///C:/p/app/src/main/java/x/Main.kt:12:5 Unresolved reference 'foo'.` |
//! | kotlinc (old) | `e: C:\p\app\src\main\java\x\Main.kt: (12, 5): Unresolved reference: foo` |
//! | javac | `C:\p\app\src\main\java\x\Main.java:12: error: cannot find symbol` |
//! | AAPT | `ERROR: C:\p\app\src\main\res\layout\a.xml:12: AAPT: error: ...` |
//! | Dart / Flutter | `lib/main.dart:12:5: Error: Expected ';' after this.` |
//! | Metro / Babel | `ERROR  SyntaxError: C:\p\App.js: Unexpected token (12:5)` |
//! | React Native runtime | `ERROR  ReferenceError: Property 'x' doesn't exist` (no location) |
//!
//! Paths inside the project are reported relative to it (forward slashes).

use std::path::Path;

use crate::{Problem, Severity};

/// `%20` and other `%XX` escapes of a file URI → the characters (Kotlin and Flutter report
/// `file:///D:/My%20Projects/…`, which is neither a real path nor inside the project).
#[must_use]
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| char::from(c).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(u8::try_from(h * 16 + l).unwrap_or(b'%'));
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// `file:///C:/a/b` or `C:\a\b` → path relative to `root` when inside it.
#[must_use]
pub fn relative(path: &str, root: &Path) -> String {
    let p = percent_decode(path.strip_prefix("file:///").unwrap_or(path)).replace('\\', "/");
    let r = root.display().to_string().replace('\\', "/");
    let r = r.trim_end_matches('/');
    if p.len() > r.len() && p[..r.len()].eq_ignore_ascii_case(r) && p.as_bytes()[r.len()] == b'/' {
        p[r.len() + 1..].to_string()
    } else {
        p
    }
}

fn num(s: &str) -> Option<u32> {
    s.trim().parse().ok()
}

/// Splits `path:line:col rest` where `path` may contain a drive colon (`C:/...`).
fn split_location(s: &str) -> Option<(&str, u32, Option<u32>, &str)> {
    // skip a drive letter so its colon is not taken as the line separator
    let skip = if s.len() > 2 && s.as_bytes()[1] == b':' {
        2
    } else {
        0
    };
    let first = s[skip..].find(':')? + skip;
    let path = &s[..first];
    let rest = &s[first + 1..];
    let line_end = rest.find(|c: char| !c.is_ascii_digit())?;
    let line = num(&rest[..line_end])?;
    let mut rest = &rest[line_end..];
    let mut col = None;
    if let Some(r) = rest.strip_prefix(':') {
        let end = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
        if end > 0 {
            col = num(&r[..end]);
            rest = &r[end..];
        } else {
            rest = r;
        }
    }
    Some((path, line, col, rest.trim_start_matches(':').trim()))
}

fn problem(
    sev: Severity,
    msg: &str,
    file: Option<String>,
    line: Option<u32>,
    col: Option<u32>,
    src: &str,
) -> Problem {
    Problem {
        severity: sev,
        message: msg.trim().to_string(),
        file,
        line,
        column: col,
        source: src.to_string(),
    }
}

/// Kotlin compiler line.
fn kotlin(line: &str, root: &Path) -> Option<Problem> {
    let (sev, rest) = if let Some(r) = line.strip_prefix("e: ") {
        (Severity::Error, r)
    } else {
        (Severity::Warning, line.strip_prefix("w: ")?)
    };
    // old format: `path: (12, 5): message`
    if let Some(at) = rest.find(": (") {
        let (path, tail) = (&rest[..at], &rest[at + 3..]);
        if let Some(close) = tail.find("): ") {
            let mut lc = tail[..close].split(',');
            let line_no = lc.next().and_then(num);
            let col = lc.next().and_then(num);
            return Some(problem(
                sev,
                &tail[close + 3..],
                Some(relative(path, root)),
                line_no,
                col,
                "kotlinc",
            ));
        }
    }
    let rest = rest.strip_prefix("file:///").unwrap_or(rest);
    match split_location(rest) {
        Some((path, l, c, msg)) => Some(problem(
            sev,
            msg,
            Some(relative(path, root)),
            Some(l),
            c,
            "kotlinc",
        )),
        None => Some(problem(sev, rest, None, None, None, "kotlinc")),
    }
}

/// javac line: `path.java:12: error: message`.
fn javac(line: &str, root: &Path) -> Option<Problem> {
    let (path, l, _, rest) = split_location(line)?;
    if !path.to_ascii_lowercase().ends_with(".java") {
        return None;
    }
    let (sev, msg) = if let Some(m) = rest.strip_prefix("error:") {
        (Severity::Error, m)
    } else {
        (Severity::Warning, rest.strip_prefix("warning:")?)
    };
    Some(problem(
        sev,
        msg,
        Some(relative(path, root)),
        Some(l),
        None,
        "javac",
    ))
}

/// AAPT resource error.
fn aapt(line: &str, root: &Path) -> Option<Problem> {
    let rest = line
        .strip_prefix("ERROR: ")
        .or_else(|| line.strip_prefix("ERROR:"))?;
    let at = rest.find(": AAPT: ")?;
    let (loc, msg) = (&rest[..at], &rest[at + 8..]);
    let with_colon = format!("{loc}:");
    let (path, l, c, _) = split_location(&with_colon).unwrap_or((loc, 0, None, ""));
    let msg = msg.strip_prefix("error:").unwrap_or(msg);
    Some(problem(
        Severity::Error,
        msg,
        Some(relative(path, root)),
        (l > 0).then_some(l),
        c,
        "aapt",
    ))
}

/// Dart / Flutter front-end line: `lib/main.dart:12:5: Error: message`.
fn dart(line: &str, root: &Path) -> Option<Problem> {
    let (path, l, c, rest) = split_location(line.trim())?;
    if !path.to_ascii_lowercase().ends_with(".dart") {
        return None;
    }
    let (sev, msg) = if let Some(m) = rest.strip_prefix("Error:") {
        (Severity::Error, m)
    } else {
        (Severity::Warning, rest.strip_prefix("Warning:")?)
    };
    Some(problem(
        sev,
        msg,
        Some(relative(path, root)),
        Some(l),
        c,
        "dart",
    ))
}

/// Metro / Babel: `[ERROR  ]SyntaxError: <path>: <message> (<line>:<col>)` and JS runtime errors
/// forwarded by Metro (`ERROR  TypeError: ...`).
fn metro(line: &str, root: &Path) -> Option<Problem> {
    let t = line.trim();
    // `error: Error: Unable to resolve module ./x from C:\p\App.js: …` (no line in this line)
    if let Some(at) = t.find("Unable to resolve module ") {
        let rest = &t[at..];
        let from = rest.find(" from ")?;
        let path = rest[from + 6..].trim_end().trim_end_matches(':');
        let msg = rest[..from].trim();
        return Some(problem(
            Severity::Error,
            msg,
            Some(relative(path, root)),
            None,
            None,
            "metro",
        ));
    }
    // TB-95: Expo's words for the same: `Unable to resolve "x" from "app\index.tsx"`
    if let Some((wanted, from)) = t
        .strip_prefix("Unable to resolve \"")
        .and_then(|r| r.split_once("\" from \""))
    {
        let from = from.trim_end_matches('"');
        // a package that is not there: say how to get it (`@scope/name/file` → `@scope/name`)
        let parts = if wanted.starts_with('@') { 2 } else { 1 };
        let package: Vec<&str> = wanted.split('/').take(parts).collect();
        let package = package.join("/");
        let own = wanted.starts_with(['.', '/', '\\', '#']) || wanted.contains(':');
        let fix = if !own && !root.join("node_modules").join(&package).is_dir() {
            format!(": the package is not installed; run `npx expo install {package}` in the project's folder")
        } else {
            String::new()
        };
        return Some(problem(
            Severity::Error,
            &format!("Unable to resolve \"{wanted}\"{fix}"),
            Some(relative(from, root)),
            None,
            None,
            "metro",
        ));
    }
    let t = t.strip_prefix("ERROR").map_or(t, str::trim_start);
    // React Native's invariant errors at run time: `ERROR  Invariant Violation: …`
    if let Some(rest) = t.strip_prefix("Invariant Violation: ") {
        return line.trim_start().starts_with("ERROR").then(|| {
            problem(
                Severity::Error,
                &format!("Invariant Violation: {rest}"),
                None,
                None,
                None,
                "react-native",
            )
        });
    }
    let kind_end = t.find(": ")?;
    let kind = &t[..kind_end];
    if !kind.ends_with("Error") || kind.contains(' ') {
        return None;
    }
    let rest = &t[kind_end + 2..];
    // with a location: `<path>.(js|jsx|ts|tsx): message (12:5)`
    for ext in [".tsx: ", ".ts: ", ".jsx: ", ".js: "] {
        if let Some(at) = rest.find(ext) {
            let path = &rest[..at + ext.len() - 2];
            let msg = &rest[at + ext.len()..];
            let (msg, l, c) = match (msg.rfind(" ("), msg.ends_with(')')) {
                (Some(open), true) => {
                    let mut lc = msg[open + 2..msg.len() - 1].split(':');
                    (
                        &msg[..open],
                        lc.next().and_then(num),
                        lc.next().and_then(num),
                    )
                }
                _ => (msg, None, None),
            };
            return Some(problem(
                Severity::Error,
                &format!("{kind}: {msg}"),
                Some(relative(path, root)),
                l,
                c,
                "metro",
            ));
        }
    }
    // runtime errors only when Metro marked them as errors
    line.trim_start().starts_with("ERROR").then(|| {
        problem(
            Severity::Error,
            &format!("{kind}: {rest}"),
            None,
            None,
            None,
            "react-native",
        )
    })
}

/// One output line → a problem, if it is one.
#[must_use]
pub fn parse_line(line: &str, root: &Path) -> Option<Problem> {
    let t = line.trim_end();
    kotlin(t, root)
        .or_else(|| javac(t, root))
        .or_else(|| aapt(t, root))
        .or_else(|| dart(t, root))
        .or_else(|| metro(t, root))
}

/// Packages whose stack frames are never the app's own code.
const FLUTTER_FRAMEWORK_PACKAGES: &[&str] = &[
    "flutter",
    "flutter_test",
    "flutter_web_plugins",
    "stack_trace",
];

/// Strips logcat's `E/flutter ( 4321): ` and flutter's `I/flutter` prefixes.
fn flutter_line(line: &str) -> &str {
    let t = line.trim_end();
    if let Some(at) = t.find("/flutter (") {
        if let Some(close) = t[at..].find("): ") {
            return &t[at + close + 3..];
        }
    }
    t
}

/// `file:///C:/p/lib/main.dart:58:14` or `(package:demo/home.dart:45:22)` in a line → path
/// relative to the project and line. Framework packages and `dart:` frames are skipped.
pub(crate) fn dart_location(line: &str, root: &Path) -> Option<(String, u32, Option<u32>)> {
    if let Some(at) = line.find("file:///") {
        let rest = line[at + 8..].trim_end_matches(')');
        let rest = rest.split_whitespace().next()?;
        let (path, l, c, _) = split_location(&format!("{rest}:"))
            .map(|(p, l, c, r)| (p.to_string(), l, c, r.to_string()))?;
        if path.to_ascii_lowercase().ends_with(".dart") {
            return Some((relative(&path, root), l, c));
        }
    }
    let at = line.find("(package:")?;
    let inner = line[at + 9..].trim_end().trim_end_matches(')');
    let (pkg, rest) = inner.split_once('/')?;
    if FLUTTER_FRAMEWORK_PACKAGES.contains(&pkg) {
        return None;
    }
    let with_colon = format!("{rest}:");
    let (path, l, c, _) = split_location(&with_colon)?;
    Some((format!("lib/{path}"), l, c))
}

/// A Flutter framework error block (`══╡ EXCEPTION CAUGHT BY … ╞══` … closing `════`) or an
/// unhandled Dart exception (`Unhandled Exception: …` and its `#n` frames) from the app log →
/// one problem: the header and what was thrown, located at the error-causing widget or the
/// first stack frame in the app's own package.
#[must_use]
pub fn flutter_exception(text: &str, root: &Path) -> Option<Problem> {
    let lines: Vec<&str> = text.lines().map(flutter_line).collect();
    let (start, message) =
        if let Some(i) = lines.iter().position(|l| l.contains("EXCEPTION CAUGHT BY")) {
            let header = lines[i]
                .trim_matches(|c: char| !c.is_alphanumeric() && c != ' ')
                .trim()
                .to_string();
            // what was thrown: the first line after "The following … was thrown …:", which
            // Flutter may wrap over several lines (`building X(dirty, state:` / `_XState#1):`)
            let what = lines[i + 1..]
                .iter()
                .position(|l| l.starts_with("The following"))
                .and_then(|f| {
                    let after = &lines[i + 1 + f..];
                    // the sentence ends at a `:` outside parentheses (`state:` inside
                    // `CalculatorScreen(dirty, state:` does not end it)
                    let mut depth = 0i32;
                    let end = after.iter().take(4).position(|l| {
                        depth += i32::try_from(l.matches('(').count()).unwrap_or(0);
                        depth -= i32::try_from(l.matches(')').count()).unwrap_or(0);
                        depth <= 0 && l.trim_end().ends_with(':')
                    })?;
                    after[end + 1..]
                        .iter()
                        .map(|l| l.trim())
                        .find(|l| !l.is_empty())
                });
            (
                i,
                what.map_or_else(|| header.clone(), |w| format!("{header}: {w}")),
            )
        } else {
            let i = lines
                .iter()
                .position(|l| l.contains("Unhandled Exception:"))?;
            let at = lines[i].find("Unhandled Exception:")?;
            (i, lines[i][at..].trim().to_string())
        };
    let tail = &lines[start..];
    // where it was thrown (the first stack frame in the app's own code), else the widget that
    // caused it (a layout overflow has only framework frames)
    let thrown = tail
        .iter()
        .filter(|l| l.trim_start().starts_with('#'))
        .find_map(|l| dart_location(l, root));
    let loc = thrown.or_else(|| {
        tail.iter()
            .position(|l| l.contains("relevant error-causing widget was"))
            .and_then(|i| {
                tail[i + 1..]
                    .iter()
                    .take(3)
                    .find_map(|l| dart_location(l, root))
            })
    });
    let (file, line, col) = match loc {
        Some((f, l, c)) => (Some(f), Some(l), c),
        None => (None, None, None),
    };
    Some(problem(
        Severity::Error,
        &message,
        file,
        line,
        col,
        "flutter",
    ))
}

/// Follows a growing log file (a tool's stdout/stderr) and hands out complete new lines.
#[derive(Debug)]
pub struct LogFollower {
    path: std::path::PathBuf,
    pos: u64,
    pending: String,
}

impl LogFollower {
    /// Starts at the current end of the file (only new output is read).
    #[must_use]
    pub fn from_end(path: &Path) -> Self {
        let pos = std::fs::metadata(path).map_or(0, |m| m.len());
        Self {
            path: path.to_path_buf(),
            pos,
            pending: String::new(),
        }
    }

    /// Complete lines written since the last call.
    pub fn new_lines(&mut self) -> Vec<String> {
        use std::io::{Read, Seek, SeekFrom};
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return Vec::new();
        };
        let len = f.metadata().map_or(0, |m| m.len());
        if len < self.pos {
            self.pos = 0; // the file was recreated
        }
        if f.seek(SeekFrom::Start(self.pos)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }
        self.pos += buf.len() as u64;
        self.pending.push_str(&String::from_utf8_lossy(&buf));
        let mut out = Vec::new();
        while let Some(nl) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=nl).collect();
            out.push(line.trim_end().to_string());
        }
        out
    }
}

/// TB-34: the SDK part a build needed and did not find (with Gradle's own downloads off):
/// `Failed to find target with hash string 'android-34'` → "Android SDK Platform 34",
/// `Failed to find Build Tools revision 35.0.0` → "Android SDK Build-Tools 35.0.0".
#[must_use]
pub fn missing_sdk_part(output: &str) -> Option<String> {
    if let Some(rest) = output
        .split("Failed to find target with hash string 'android-")
        .nth(1)
    {
        let api = rest.split('\'').next()?;
        return Some(format!("Android SDK Platform {api}"));
    }
    if let Some(rest) = output.split("Failed to find Build Tools revision ").nth(1) {
        let v = rest.split_whitespace().next()?.trim_end_matches(['.', ',']);
        return Some(format!("Android SDK Build-Tools {v}"));
    }
    None
}

/// Gradle's summary after `* What went wrong:` (up to the next `* ` section).
#[must_use]
pub fn gradle_failure(output: &str) -> Option<String> {
    if let Some(why) = gradle_not_downloaded(output) {
        return Some(why);
    }
    let mut lines = output
        .lines()
        .skip_while(|l| !l.starts_with("* What went wrong:"));
    lines.next()?;
    let text: Vec<&str> = lines
        .take_while(|l| !l.starts_with("* "))
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    (!text.is_empty()).then(|| text.join(" "))
}

/// TB-128: the project's Gradle itself did not arrive. The wrapper then ends with a bare Java
/// exception, before there is any "What went wrong".
fn gradle_not_downloaded(output: &str) -> Option<String> {
    let mut last = None;
    let mut why = None;
    for l in output.lines() {
        if let Some(e) = l.strip_prefix("Exception in thread \"main\" ") {
            last = Some(e.trim());
        } else if l.contains("at org.gradle.wrapper.Download") {
            why = last;
        }
    }
    let why = why?;
    // `java.net.ConnectException: Connection timed out: connect`
    let why = why.split_once(": ").map_or(why, |(class, said)| {
        if class.ends_with("UnknownHostException") {
            why // the text is only the server's name
        } else {
            said.trim_end_matches(": connect")
        }
    });
    Some(format!(
        "could not download Gradle, which this project needs: {why}. Nothing is wrong in the project: check the internet connection and run it again"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(r"C:\work\demo")
    }

    /// TB-128: seen with Flutter 3.38.5 on 2026-12-29; TUMR said "the app stopped".
    #[test]
    fn a_gradle_that_did_not_arrive_is_named() {
        let log = |e: &str| {
            format!(
                "Downloading https://services.gradle.org/distributions/gradle-8.12-all.zip\nException in thread \"main\" {e}\n\tat java.base/sun.nio.ch.Net.connect0(Native Method)\n\tat org.gradle.wrapper.Download.downloadInternal(Download.java:58)\n\tat org.gradle.wrapper.GradleWrapperMain.main(GradleWrapperMain.java:61)\n[!] Gradle threw an error while downloading artifacts from the network.\nError: Gradle task assembleDebug failed with exit code 1"
            )
        };
        let said = gradle_failure(&log(
            "java.net.ConnectException: Connection timed out: connect",
        ))
        .unwrap();
        assert!(
            said.starts_with("could not download Gradle, which this project needs: Connection timed out. Nothing"),
            "{said}"
        );
        let said = gradle_failure(&log("java.net.UnknownHostException: services.gradle.org"));
        assert!(said
            .unwrap()
            .contains("UnknownHostException: services.gradle.org"));
        let other = "Exception in thread \"main\" java.lang.IllegalStateException: x\n\tat a.b.C.d(C.java:1)";
        assert_eq!(gradle_failure(other), None);
    }

    /// TB-95: seen with Expo SDK 57 on 2026-12-26; the run said only that Metro failed.
    #[test]
    fn expos_words_for_a_missing_module() {
        let p = parse_line(
            r#"Unable to resolve "@scope/kit/x" from "app\index.tsx""#,
            Path::new(r"C:\nowhere"),
        )
        .unwrap();
        assert_eq!(p.file.as_deref(), Some("app/index.tsx"));
        assert!(
            p.message.contains("npx expo install @scope/kit`"),
            "{}",
            p.message
        );
        let p = parse_line(
            r#"Unable to resolve "./x" from "App.tsx""#,
            Path::new(r"C:\p"),
        )
        .unwrap();
        assert_eq!(p.message, r#"Unable to resolve "./x""#);
    }

    #[test]
    fn a_missing_sdk_part_is_named() {
        // TB-34: Gradle's words with its own downloads switched off
        assert_eq!(
            missing_sdk_part(
                "> Failed to find target with hash string 'android-34' in: D:\\UMR\\android-sdk"
            )
            .as_deref(),
            Some("Android SDK Platform 34")
        );
        assert_eq!(
            missing_sdk_part("> Failed to find Build Tools revision 35.0.0").as_deref(),
            Some("Android SDK Build-Tools 35.0.0")
        );
        assert_eq!(
            missing_sdk_part("e: Main.kt:3:5 Unresolved reference"),
            None
        );
    }

    #[test]
    fn kotlin_k2_and_old_formats() {
        let p = parse_line(
            "e: file:///C:/work/demo/app/src/main/java/com/x/MainActivity.kt:12:5 Unresolved reference 'foo'.",
            root(),
        )
        .unwrap();
        assert_eq!(
            p.file.as_deref(),
            Some("app/src/main/java/com/x/MainActivity.kt")
        );
        assert_eq!((p.line, p.column), (Some(12), Some(5)));
        assert_eq!(p.message, "Unresolved reference 'foo'.");
        assert_eq!(
            (p.severity, p.source.as_str()),
            (Severity::Error, "kotlinc")
        );

        let o = parse_line(
            r"w: C:\work\demo\app\src\Main.kt: (3, 9): Variable 'x' is never used",
            root(),
        )
        .unwrap();
        assert_eq!(o.severity, Severity::Warning);
        assert_eq!(o.file.as_deref(), Some("app/src/Main.kt"));
        assert_eq!((o.line, o.column), (Some(3), Some(9)));
    }

    #[test]
    fn javac_aapt_and_dart() {
        let j = parse_line(
            r"C:\work\demo\app\src\main\java\x\Main.java:12: error: cannot find symbol",
            root(),
        )
        .unwrap();
        assert_eq!(
            (j.file.as_deref(), j.line),
            (Some("app/src/main/java/x/Main.java"), Some(12))
        );
        assert_eq!(j.message, "cannot find symbol");

        let a = parse_line(
            r"ERROR: C:\work\demo\app\src\main\res\layout\main.xml:7: AAPT: error: attribute android:texxt not found.",
            root(),
        )
        .unwrap();
        assert_eq!(
            (a.file.as_deref(), a.line),
            (Some("app/src/main/res/layout/main.xml"), Some(7))
        );
        assert!(a.message.contains("texxt"));

        let d = parse_line(
            "lib/main.dart:24:7: Error: Expected ';' after this.",
            root(),
        )
        .unwrap();
        assert_eq!(
            (d.file.as_deref(), d.line, d.column),
            (Some("lib/main.dart"), Some(24), Some(7))
        );
        assert_eq!(d.source, "dart");
    }

    #[test]
    fn metro_and_react_native_errors() {
        let p = parse_line(
            r#"ERROR  SyntaxError: C:\work\demo\App.js: Unexpected token, expected "," (12:5)"#,
            root(),
        )
        .unwrap();
        assert_eq!(
            (p.file.as_deref(), p.line, p.column),
            (Some("App.js"), Some(12), Some(5))
        );
        assert!(p.message.starts_with("SyntaxError: Unexpected token"));
        assert_eq!(p.source, "metro");
        let r = parse_line(
            "ERROR  ReferenceError: Property 'missingThing' doesn't exist",
            root(),
        )
        .unwrap();
        assert_eq!((r.file, r.source.as_str()), (None, "react-native"));
        assert!(parse_line("Android Bundled 812ms index.js (650 modules)", root()).is_none());
        assert!(parse_line("TypeError: not marked as error by Metro", root()).is_none());
    }

    #[test]
    fn follower_reads_only_new_complete_lines() {
        let f = std::env::temp_dir().join(format!("tumr-follow-{}.log", std::process::id()));
        std::fs::write(&f, "old line\n").unwrap();
        let mut fol = LogFollower::from_end(&f);
        assert_eq!(fol.new_lines(), Vec::<String>::new());
        std::fs::write(&f, "old line\nnew 1\nnew 2\npartial").unwrap();
        assert_eq!(fol.new_lines(), ["new 1", "new 2"]);
        std::fs::write(&f, "old line\nnew 1\nnew 2\npartial end\n").unwrap();
        assert_eq!(fol.new_lines(), ["partial end"]);
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn ordinary_lines_are_not_problems() {
        for l in [
            "> Task :app:compileDebugKotlin",
            "BUILD SUCCESSFUL in 7s",
            "e:",
            "Launching lib/main.dart on sdk gphone64 x86 64 in debug mode...",
            "C:\\x\\notes.txt:3: error: nope",
        ] {
            assert!(parse_line(l, root()).is_none() || l == "e:", "{l}");
        }
        let out = "FAILURE: Build failed with an exception.\n\n* What went wrong:\nExecution failed for task ':app:compileDebugKotlin'.\n> Compilation error. See log for more details\n\n* Try:\n> Run with --stacktrace";
        assert_eq!(
            gradle_failure(out).as_deref(),
            Some("Execution failed for task ':app:compileDebugKotlin'. > Compilation error. See log for more details")
        );
        assert_eq!(relative("D:/other/x.kt", root()), "D:/other/x.kt");
    }

    /// The Flutter block captured live in the 2026-11-16 audit (`throw StateError` in a
    /// `build` method, project in a folder with spaces; stack shortened).
    const LIVE_WIDGET_ERROR: &str = "══╡ EXCEPTION CAUGHT BY WIDGETS LIBRARY ╞═══════════════════════════
The following StateError was thrown building CalculatorScreen(dirty, state:
_CalculatorScreenState#bb83f):
Bad state: audit: runtime error in build
The relevant error-causing widget was:
  CalculatorScreen
  CalculatorScreen:file:///D:/Projects/Mobile%20Runtime%20Companion/sample-app/sample-dart/lib/main.dart:18:13
When the exception was thrown, this was the stack:
#0      _CalculatorScreenState.build (package:sample_calculator_dart/main.dart:79:37)
#1      StatefulElement.build (package:flutter/src/widgets/framework.dart:5949:27)
(elided 3 frames from class _Timer and dart:async-patch)
════════════════════════════════════════════════════════════════════";

    #[test]
    fn flutter_error_names_what_was_thrown_and_where() {
        let root = Path::new(r"D:\Projects\Mobile Runtime Companion\sample-app\sample-dart");
        let p = flutter_exception(LIVE_WIDGET_ERROR, root).unwrap();
        assert_eq!(
            p.message,
            "EXCEPTION CAUGHT BY WIDGETS LIBRARY: Bad state: audit: runtime error in build"
        );
        // the line that threw, not the line that created the widget
        assert_eq!(p.file.as_deref(), Some("lib/main.dart"));
        assert_eq!((p.line, p.column), (Some(79), Some(37)));
    }

    #[test]
    fn flutter_layout_error_without_app_frames_points_at_the_widget() {
        let root = Path::new(r"D:\My Apps\demo");
        let text = "══╡ EXCEPTION CAUGHT BY RENDERING LIBRARY ╞════
The following assertion was thrown during layout:
A RenderFlex overflowed by 42 pixels on the right.
The relevant error-causing widget was:
  Row Row:file:///D:/My%20Apps/demo/lib/home.dart:30:12
When the exception was thrown, this was the stack:
#0      RenderFlex.performLayout (package:flutter/src/rendering/flex.dart:1:1)
════";
        let p = flutter_exception(text, root).unwrap();
        assert_eq!(
            p.message,
            "EXCEPTION CAUGHT BY RENDERING LIBRARY: A RenderFlex overflowed by 42 pixels on the right."
        );
        assert_eq!(
            (p.file.as_deref(), p.line),
            (Some("lib/home.dart"), Some(30))
        );
    }

    #[test]
    fn escaped_paths_are_decoded_and_made_relative() {
        let root = Path::new(r"D:\Projects\Mobile Runtime Companion\sample-app\sample-kotlin");
        let p = parse_line(
            "e: file:///D:/Projects/Mobile%20Runtime%20Companion/sample-app/sample-kotlin/app/src/main/kotlin/x/MainActivity.kt:120:24 Initializer type mismatch.",
            root,
        )
        .unwrap();
        assert_eq!(
            p.file.as_deref(),
            Some("app/src/main/kotlin/x/MainActivity.kt")
        );
        assert_eq!(percent_decode("a%20b%2Fc%zz%2"), "a b/c%zz%2");
    }
}
