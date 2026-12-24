//! TB-77: `tumr test`: runs a project's own unit tests on this PC and reads the runner's report.
//!
//! | Project | Runner | Report |
//! |---|---|---|
//! | Kotlin, Java | Gradle `testDebugUnitTest` / `test` | `JUnit` XML ([`junit`]) |
//! | Flutter | `flutter test --machine` | JSON lines ([`flutter`]) |
//! | React Native, Expo, web | the `test` script: Jest or Vitest | JSON file ([`jest`]) |

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;
use tumr_supervisor::{ProcessSpec, RunState};

use crate::problems::{dart_location, parse_line, relative};
use crate::{AdapterContext, AdapterError, Event, Phase, Problem, Severity, Sink};

/// Longest time a project's tests may take.
const LIMIT: Duration = Duration::from_secs(1800);
/// Longest message of one failed test.
const MESSAGE: usize = 400;

/// What a project's tests said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tested {
    pub passed: u32,
    pub skipped: u32,
    /// One problem per failed test, and per test file that could not be loaded.
    pub failures: Vec<Problem>,
    /// The runner's report could not be read (another tool than Jest or Vitest): it passed, how
    /// many tests is not known.
    pub uncounted: bool,
}

fn failure(name: &str, message: &str, at: Option<(String, u32, Option<u32>)>) -> Problem {
    let text: Vec<&str> = message
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut message = text.join(" | ");
    if message.chars().count() > MESSAGE {
        message = message.chars().take(MESSAGE).collect::<String>() + "…";
    }
    let (file, line, column) = match at {
        Some((f, l, c)) => (Some(f), Some(l), c),
        None => (None, None, None),
    };
    Problem {
        severity: Severity::Error,
        message: match (name.is_empty(), message.is_empty()) {
            (true, _) => message,
            (_, true) => name.to_string(),
            _ => format!("{name}: {message}"),
        },
        file,
        line,
        column,
        source: "test".into(),
    }
}

/// Runs a tool of the project until it ends; its exit code.
///
/// # Errors
/// It could not start, was stopped, or took longer than half an hour.
pub fn run_to_end(ctx: &AdapterContext, spec: ProcessSpec) -> Result<Option<i32>, AdapterError> {
    let name = spec.name.clone();
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start the tests: {e}")))?;
    let begun = Instant::now();
    loop {
        let st = ctx.supervisor.status(&name);
        match st.as_ref().map(|s| s.state) {
            Some(RunState::Running | RunState::Restarting) => {}
            _ if crate::was_stopped(st.as_ref()) => return Err(AdapterError::Stopped),
            _ => return Ok(st.and_then(|s| s.exit_code)),
        }
        if begun.elapsed() > LIMIT {
            ctx.supervisor.stop(&name);
            return Err(AdapterError::Failed(format!(
                "the tests did not finish within {} min and were stopped",
                LIMIT.as_secs() / 60
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The last lines of a tool's output, for a message.
#[must_use]
pub fn tail(log: &Path, n: usize) -> String {
    let text = strip_ansi(&String::from_utf8_lossy(
        &std::fs::read(log).unwrap_or_default(),
    ));
    let mut last: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .rev()
        .take(n)
        .collect();
    last.reverse();
    last.join(" | ")
}

// ---- JUnit XML ----------------------------------------------------------------------------------

/// One `<testcase>` of a `JUnit` report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub class: String,
    pub name: String,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Skipped,
    /// The message and the stack.
    Failed(String, String),
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.find(';').filter(|e| *e < 10).and_then(|end| {
            let c = match &rest[1..end] {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                n => char::from_u32(match n.strip_prefix("#x") {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => n.strip_prefix('#')?.parse().ok()?,
                })?,
            };
            Some((c, end + 1))
        });
        let (c, used) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// The attributes of the tag whose name `s` starts after, whether it closes itself, and the rest.
fn attributes(s: &str) -> (HashMap<&str, String>, bool, &str) {
    let mut found = HashMap::new();
    let mut rest = s;
    loop {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("/>") {
            return (found, true, r);
        }
        if let Some(r) = rest.strip_prefix('>') {
            return (found, false, r);
        }
        let Some((key, r)) = rest.split_once('=') else {
            return (found, true, "");
        };
        let Some(quote) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            return (found, true, "");
        };
        let Some((value, r)) = r[1..].split_once(quote) else {
            return (found, true, "");
        };
        found.insert(key.trim(), unescape(value));
        rest = r;
    }
}

/// The test cases of one `JUnit` XML report.
#[must_use]
pub fn junit(xml: &str) -> Vec<Case> {
    // what the tests printed could look like anything: only the part before it counts
    let xml = xml.split("<system-out>").next().unwrap_or(xml);
    xml.split("<testcase ")
        .skip(1)
        .map(|part| {
            let (attrs, closed, rest) = attributes(part);
            let body = if closed {
                ""
            } else {
                rest.split("</testcase>").next().unwrap_or(rest)
            };
            let failed = ["<failure", "<error"].iter().find_map(|tag| {
                let (a, closed, text) = attributes(&body[body.find(tag)? + tag.len()..]);
                let end = text.find("</").filter(|_| !closed).unwrap_or(0);
                let text = &text[..end];
                let stack = text
                    .strip_prefix("<![CDATA[")
                    .map_or_else(|| unescape(text), |t| t.trim_end_matches("]]>").into());
                let message = a.get("message").filter(|m| !m.trim().is_empty());
                let message = message
                    .cloned()
                    .unwrap_or_else(|| stack.lines().next().unwrap_or_default().to_string());
                Some(Outcome::Failed(message, stack))
            });
            let get = |k: &str| attrs.get(k).cloned().unwrap_or_default();
            Case {
                class: get("classname"),
                name: get("name"),
                outcome: failed.unwrap_or(if body.contains("<skipped") {
                    Outcome::Skipped
                } else {
                    Outcome::Passed
                }),
            }
        })
        .collect()
}

/// `at com.x.CalcTest.adds(CalcTest.kt:14)` → (`com.x`, `CalcTest.kt`, 14).
fn jvm_frame(line: &str) -> Option<(&str, &str, u32)> {
    let t = line.trim().strip_prefix("at ")?;
    let (method, place) = t.strip_suffix(')')?.rsplit_once('(')?;
    let (file, line) = place.rsplit_once(':')?;
    // `app//com.x…`: the class loader's name
    let method = method.rsplit('/').next()?;
    // the package ends where the class (a capital letter) begins
    let class_at = method
        .split('.')
        .take_while(|p| !p.starts_with(char::is_uppercase))
        .map(|p| p.len() + 1)
        .sum::<usize>();
    let package = method.get(..class_at.checked_sub(1)?)?;
    Some((package, file, line.parse().ok()?))
}

/// Test results of the modules in `sources` (their `src` folders): the counts, and the failures
/// with the first line of the project's own code in their stack.
#[must_use]
pub fn from_junit(cases: &[Case], root: &Path, sources: &[PathBuf]) -> Tested {
    let mut by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
    if cases
        .iter()
        .any(|c| matches!(c.outcome, Outcome::Failed(..)))
    {
        for s in sources {
            index(s, 12, &mut by_name);
        }
    }
    let place = |stack: &str| {
        stack.lines().filter_map(jvm_frame).find_map(|(p, f, l)| {
            let wanted = format!("package {p}");
            let file = by_name.get(f)?.iter().find(|file| {
                std::fs::read_to_string(file).is_ok_and(|t| {
                    t.lines()
                        .any(|l| l.trim().trim_end_matches(';').trim_end() == wanted)
                })
            })?;
            Some((relative(&file.display().to_string(), root), l, None))
        })
    };
    let mut t = Tested::default();
    for c in cases {
        match &c.outcome {
            Outcome::Passed => t.passed += 1,
            Outcome::Skipped => t.skipped += 1,
            Outcome::Failed(message, stack) => {
                let class = c.class.rsplit('.').next().unwrap_or(&c.class);
                // `expected:<3> but was:<2>` says it all
                let m = message
                    .split_once(": ")
                    .filter(|(e, _)| {
                        matches!(
                            e.rsplit('.').next(),
                            Some("AssertionError" | "ComparisonFailure" | "AssertionFailedError")
                        )
                    })
                    .map_or(message.as_str(), |(_, m)| m);
                t.failures
                    .push(failure(&format!("{class}.{}", c.name), m, place(stack)));
            }
        }
    }
    t
}

fn index(dir: &Path, depth: u8, found: &mut HashMap<String, Vec<PathBuf>>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                index(&p, depth - 1, found);
            }
        } else if p
            .extension()
            .is_some_and(|x| x == "kt" || x == "java" || x == "groovy")
        {
            found
                .entry(e.file_name().to_string_lossy().into_owned())
                .or_default()
                .push(p);
        }
    }
}

// ---- Flutter --------------------------------------------------------------------------------------

/// `test\calc_test.dart 6:5   main.<fn>` or `package:app/calc.dart 3:4  add` → the project's file.
fn dart_frame(line: &str, root: &Path, package: &str) -> Option<(String, u32, Option<u32>)> {
    if line.trim_start().starts_with('#') {
        return dart_location(line, root);
    }
    // the path may have spaces: the place is the first `6:5` after `.dart `
    let (path, rest) = line.split_once(".dart ")?;
    let (l, c) = rest.split_whitespace().next()?.split_once(':')?;
    let path = path.trim().replace('\\', "/") + ".dart";
    let file = match path.strip_prefix("package:") {
        Some(p) => format!("lib/{}", p.strip_prefix(package)?.strip_prefix('/')?),
        None => relative(&path, root),
    };
    root.join(&file)
        .is_file()
        .then(|| Some((file, l.parse().ok()?, c.parse().ok())))?
}

/// What a widget test printed about its failure: the lines between "The following … :" and the
/// stack (the error itself only says "See exception logs above").
fn widget_failure(printed: &str) -> Option<String> {
    let start = printed.find("The following ")?;
    let what = &printed[start..];
    let what = &what[what.find(":\n")? + 2..];
    let end = what
        .find("\nWhen the exception was thrown")
        .unwrap_or(what.len());
    Some(what[..end].to_string())
}

/// Reads `flutter test --machine` (the Dart test runner's JSON events, one per line).
#[must_use]
pub fn flutter(output: &str, root: &Path, package: &str) -> Tested {
    struct Test {
        name: String,
        place: Option<(String, u32, Option<u32>)>,
        printed: String,
    }
    let mut known: HashMap<u64, Test> = HashMap::new();
    let (mut t, mut unloaded) = (Tested::default(), Vec::new());
    for e in output
        .lines()
        .filter(|l| l.starts_with('{'))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let field = |k: &str| e[k].as_str().unwrap_or_default();
        match field("type") {
            "testStart" => {
                let test = &e["test"];
                // a widget test's own line is in `root_…`; `url` is Flutter's `testWidgets`
                let of = |url: &str, line: &str, col: &str| {
                    let url = test[url].as_str().filter(|u| u.starts_with("file:///"))?;
                    let n = |k: &str| test[k].as_u64().and_then(|n| u32::try_from(n).ok());
                    Some((relative(url, root), n(line)?, n(col)))
                };
                if let Some(id) = test["id"].as_u64() {
                    known.insert(
                        id,
                        Test {
                            name: test["name"].as_str().unwrap_or_default().into(),
                            place: of("root_url", "root_line", "root_column")
                                .or_else(|| of("url", "line", "column")),
                            printed: String::new(),
                        },
                    );
                }
            }
            "print" => {
                if let Some(test) = e["testID"].as_u64().and_then(|id| known.get_mut(&id)) {
                    test.printed.push_str(field("message"));
                    test.printed.push('\n');
                }
            }
            "error" => {
                let Some(test) = e["testID"].as_u64().and_then(|id| known.get(&id)) else {
                    continue;
                };
                let error = field("error");
                if test.name.starts_with("loading ") {
                    unloaded.push(load_failure(&test.name, error, root));
                    continue;
                }
                let printed = widget_failure(&test.printed)
                    .filter(|_| error.starts_with("Test failed. See exception logs"));
                let stack = if printed.is_some() {
                    &test.printed
                } else {
                    field("stackTrace")
                };
                let place = stack.lines().find_map(|l| dart_frame(l, root, package));
                t.failures.push(failure(
                    &test.name,
                    printed.as_deref().unwrap_or(error),
                    place.or_else(|| test.place.clone()),
                ));
            }
            "testDone" if e["hidden"] != true => {
                if e["skipped"] == true {
                    t.skipped += 1;
                } else if e["result"] == "success" {
                    t.passed += 1;
                }
            }
            _ => {}
        }
    }
    // one file that does not compile makes the compiler give up on the others too
    let located = unloaded.iter().any(|p| p.line.is_some());
    unloaded.retain(|p| !located || p.line.is_some());
    unloaded.append(&mut t.failures);
    t.failures = unloaded;
    t
}

/// A test file that does not compile: the compiler's own first error.
fn load_failure(name: &str, error: &str, root: &Path) -> Problem {
    let file = name.strip_prefix("loading ").unwrap_or(name);
    error
        .lines()
        .find_map(|l| {
            // `Compilation failed for testPath=…: test/a_test.dart:2:11: Error: …`
            parse_line(l, root).or_else(|| {
                l.match_indices(": ")
                    .find_map(|(i, _)| parse_line(&l[i + 2..], root))
            })
        })
        .unwrap_or_else(|| {
            let mut p = failure("", error, None);
            p.file = Some(relative(file, root));
            p
        })
}

// ---- Jest and Vitest --------------------------------------------------------------------------------

/// `at Object.toBe (D:\p\__tests__\a.test.ts:2:17)` → the project's file, never a package's.
fn js_frame(line: &str, root: &Path) -> Option<(String, u32, Option<u32>)> {
    let t = line.trim().strip_prefix("at ")?;
    let t = t
        .rsplit_once('(')
        .map_or(t, |(_, p)| p)
        .trim_end_matches(')');
    let (rest, c) = t.rsplit_once(':')?;
    let (path, l) = rest.rsplit_once(':')?;
    let file = relative(path, root);
    if file.contains("node_modules/") || file.starts_with("node:") {
        return None;
    }
    let inside = !Path::new(&file).is_absolute() && !file.starts_with("../");
    (inside && root.join(&file).is_file()).then(|| Some((file, l.parse().ok()?, c.parse().ok())))?
}

/// The report of Jest (`--json`) or Vitest (`--reporter=json`, the same form).
#[must_use]
pub fn jest(report: &Value, root: &Path) -> Tested {
    // the message ends at the stack; the code Jest shows around the line is left out
    let split = |raw: &str| {
        let text = strip_ansi(raw);
        let place = text.lines().find_map(|l| js_frame(l, root));
        let message: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('●'))
            .take_while(|l| !l.starts_with("at ") && !l.contains(" | "))
            .collect();
        let message = message.join("\n");
        (
            message
                .strip_prefix("Error: ")
                .unwrap_or(&message)
                .to_string(),
            place,
        )
    };
    let mut t = Tested::default();
    for file in report["testResults"].as_array().into_iter().flatten() {
        let name = relative(file["name"].as_str().unwrap_or_default(), root);
        let before = t.failures.len();
        for a in file["assertionResults"].as_array().into_iter().flatten() {
            match a["status"].as_str() {
                Some("passed") => t.passed += 1,
                Some("failed") => {
                    let (m, place) = split(a["failureMessages"][0].as_str().unwrap_or_default());
                    let mut p =
                        failure(a["fullName"].as_str().unwrap_or_default().trim(), &m, place);
                    p.file.get_or_insert_with(|| name.clone());
                    t.failures.push(p);
                }
                _ => t.skipped += 1,
            }
        }
        // the file itself could not be loaded: a missing import, a syntax error
        if file["status"] == "failed" && t.failures.len() == before {
            let raw = file["message"].as_str().unwrap_or_default();
            let mut p = strip_ansi(raw)
                .lines()
                .find_map(|l| parse_line(l, root))
                .unwrap_or_else(|| {
                    let (m, place) = split(raw);
                    failure("", &m, place)
                });
            p.file.get_or_insert(name);
            p.source = "test".into();
            t.failures.push(p);
        }
    }
    t
}

/// Runs the `test` script of a `package.json` project; `env` and `pm` as for its other scripts.
///
/// # Errors
/// The script failed without a report TUMR can read, or could not run.
#[allow(clippy::implicit_hasher)] // always `AdapterContext::env`'s own type
pub fn run_script(
    ctx: &AdapterContext,
    mut env: HashMap<String, String>,
    pm: &str,
    sink: &Sink,
) -> Result<Tested, AdapterError> {
    let root = &ctx.project;
    let package: Value = std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let script = package["scripts"]["test"].as_str().unwrap_or_default();
    if script.is_empty() || script.contains("no test specified") {
        return Ok(Tested::default());
    }
    let file = |ext: &str| {
        ctx.log_dir
            .join(format!("test-{}.{ext}", ctx.group.replace(':', "-")))
    };
    let (log, report) = (file("log"), file("json"));
    let _ = std::fs::remove_file(&report);
    let to = format!("--outputFile={}", report.display());
    // the script's last command gets the arguments
    let last = script.rsplit("&&").next().unwrap_or(script);
    let args: Vec<String> = if last.contains("vitest") {
        vec!["--reporter=json".into(), to, "--watch=false".into()]
    } else if last.contains("jest") || last.contains("react-scripts test") {
        vec!["--json".into(), to, "--watchAll=false".into()]
    } else {
        Vec::new()
    };
    let known = !args.is_empty();
    let args = args
        .into_iter()
        .chain(known.then(|| "--passWithNoTests".into()))
        .collect::<Vec<_>>();
    // no watch mode and no colours, whatever the script asks for
    env.insert("CI".into(), "true".into());
    env.insert("FORCE_COLOR".into(), "0".into());
    let mut spec = ProcessSpec::new(&format!("test:{}", ctx.group), "cmd.exe", &log)
        .args(script_args(pm, "test", &args));
    spec.env = env;
    spec.cwd = Some(root.clone());
    spec.group = Some(ctx.group.clone());
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!("{pm} run test"),
    });
    let code = run_to_end(ctx, spec)?;
    let read = std::fs::read_to_string(&report)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let _ = std::fs::remove_file(&report);
    let failed = || AdapterError::BuildFailed {
        summary: format!("`{pm} run test` ended with {code:?}: {}", tail(&log, 8)),
        problems: Vec::new(),
    };
    match read {
        Some(r) => {
            let t = jest(&r, root);
            // the report says all is well and the script does not: a coverage limit, a later step
            if code != Some(0) && t.failures.is_empty() {
                return Err(failed());
            }
            Ok(t)
        }
        None if code == Some(0) => Ok(Tested {
            uncounted: true,
            ..Tested::default()
        }),
        None => Err(failed()),
    }
}

// ---- package.json scripts ----

/// `cmd.exe` arguments that run the script with the package manager.
#[must_use]
pub fn script_args(pm: &str, script: &str, args: &[String]) -> Vec<String> {
    let mut a: Vec<String> = ["/d", "/c", pm, "run", script]
        .into_iter()
        .map(String::from)
        .collect();
    if !args.is_empty() {
        // npm and bun need `--` before the script's own arguments; pnpm and yarn pass them on
        if matches!(pm, "npm" | "bun") {
            a.push("--".into());
        }
        a.extend(args.iter().cloned());
    }
    a
}

/// Removes ANSI colour sequences (Vite prints the port in bold).
#[must_use]
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project folder with these files.
    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tumr-tests-{name}-{}", std::process::id()));
        for (f, text) in files {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        root
    }

    fn said(p: &Problem) -> (&str, Option<&str>, Option<u32>) {
        (&p.message, p.file.as_deref(), p.line)
    }

    #[test]
    fn junit_reports() {
        let xml = r#"<testsuite name="x"><properties/>
  <testcase name="adds" classname="com.x.CalcTest" time="0.1"/>
  <testcase name="two &amp; &quot;more&quot;" classname="com.x.CalcTest">
    <failure message="org.junit.ComparisonFailure: expected:&lt;[5]&gt; but was:&lt;[0]&gt;" type="t">org.junit.ComparisonFailure: expected
	at org.junit.Assert.assertEquals(Assert.java:117)
	at com.other.CalcTest.adds(CalcTest.kt:3)
	at app//com.x.CalcTest.two &amp; more(CalcTest.kt:9)
</failure>
  </testcase>
  <testcase name="later" classname="com.x.CalcTest"><skipped/></testcase>
  <system-out><![CDATA[<testcase name="printed" classname="p"/>]]></system-out></testsuite>"#;
        let cases = junit(xml);
        assert_eq!(cases.len(), 3);
        assert_eq!(cases[1].name, "two & \"more\"");
        let root = project("junit", &[("app/src/test/CalcTest.kt", "package com.x\n")]);
        let t = from_junit(&cases, &root, &[root.join("app/src")]);
        assert_eq!((t.passed, t.skipped), (1, 1));
        assert_eq!(
            said(&t.failures[0]),
            (
                "CalcTest.two & \"more\": expected:<[5]> but was:<[0]>",
                Some("app/src/test/CalcTest.kt"),
                Some(9)
            )
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn flutter_events() {
        let root = project(
            "flutter",
            &[("test/a_test.dart", ""), ("lib/calc.dart", "")],
        );
        let url = format!("file:///{}", root.display()).replace('\\', "/");
        let start = |id: u64, name: &str| {
            serde_json::json!({"type":"testStart","test":{"id":id,"name":name,"line":174,
                "url":"package:flutter_test/src/widget_tester.dart","root_line":10,"root_url":format!("{url}/test/a_test.dart")}})
            .to_string()
        };
        let error = |id: u64, e: &str, stack: &str| {
            serde_json::json!({"type":"error","testID":id,"error":e,"stackTrace":stack}).to_string()
        };
        let done = |id: u64, r: &str, hidden: bool, skipped: bool| {
            serde_json::json!({"type":"testDone","testID":id,"result":r,"hidden":hidden,"skipped":skipped}).to_string()
        };
        let printed = format!("══╡ EXCEPTION CAUGHT BY FLUTTER TEST FRAMEWORK ╞══\nThe following TestFailure was thrown running a test:\nExpected: one\n  Actual: none\n\nWhen the exception was thrown, this was the stack:\n#4      main.<anonymous closure> ({url}/test/a_test.dart:12:5)\n");
        let out = [
            "[{\"event\":\"test.startedProcess\"}]".to_string(),
            start(1, "loading D:/p/test/b_test.dart"),
            error(1, "Failed to load \"x\":\nCompilation failed for testPath=D:/p/test/b_test.dart: test/b_test.dart:2:11: Error: Not an int.\n  int x", ""),
            start(2, "loading D:/p/test/c_test.dart"),
            error(2, "Error: The Dart compiler exited unexpectedly.", ""),
            start(3, "adds"),
            error(3, "Expected: <3>\n  Actual: <2>\n", "package:matcher  expect\ntest\\a_test.dart 6:5  main.<fn>\n"),
            start(4, "in the app"),
            error(4, "Bad state: boom", "package:app/calc.dart 7:1  add\ntest\\a_test.dart 8:5  main.<fn>\n"),
            start(5, "shows"),
            serde_json::json!({"type":"print","testID":5,"message":printed}).to_string(),
            error(5, "Test failed. See exception logs above.\nThe test description was: shows", ""),
            start(6, "times out"),
            error(6, "TimeoutException after 0:00:30", "dart:isolate  _handle"),
            done(5, "error", false, false),
            done(7, "success", true, false),
            done(8, "success", false, false),
            done(9, "success", false, true),
        ]
        .join("\n");
        let t = flutter(&out, &root, "app");
        assert_eq!((t.passed, t.skipped), (1, 1));
        let got: Vec<_> = t.failures.iter().map(said).collect();
        let here = Some("test/a_test.dart");
        assert_eq!(
            got,
            [
                ("Not an int.", Some("test/b_test.dart"), Some(2)),
                ("adds: Expected: <3> | Actual: <2>", here, Some(6)),
                (
                    "in the app: Bad state: boom",
                    Some("lib/calc.dart"),
                    Some(7)
                ),
                ("shows: Expected: one | Actual: none", here, Some(12)),
                ("times out: TimeoutException after 0:00:30", here, Some(10)),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn jest_and_vitest_reports() {
        let root = project("jest", &[("__tests__/a.test.ts", ""), ("src/calc.ts", "")]);
        let at = |f: &str| root.join(f).display().to_string();
        let report = serde_json::json!({ "testResults": [
            { "name": at("__tests__/a.test.ts"), "status": "failed", "message": "", "assertionResults": [
                { "status": "passed", "fullName": "ok", "failureMessages": [] },
                { "status": "pending", "fullName": "later", "failureMessages": [] },
                { "status": "failed", "fullName": " adds", "failureMessages": [format!(
                    "Error: \u{1b}[2mexpect(\u{1b}[22mreceived).toBe(expected)\n\nExpected: 3\nReceived: 2\n    at Object.toBe ({}:2:17)\n    at run ({}:1:1)",
                    at("__tests__/a.test.ts"), at("node_modules/jest/run.js"))] },
                { "status": "failed", "fullName": "vitest", "failureMessages": [format!(
                    "TypeError: boom\n    at file:///{}:4:30", at("src/calc.ts").replace('\\', "/"))] },
            ]},
            { "name": at("__tests__/b.test.ts"), "status": "failed", "assertionResults": [],
              "message": "  ● Test suite failed to run\n\n    Cannot find module '../src/no' from '__tests__/b.test.ts'\n\n    > 1 | import { x } from '../src/no';\n        | ^\n\n      at Resolver.x (node_modules/jest-resolve/r.js:427:11)\n" },
        ]});
        let t = jest(&report, &root);
        assert_eq!((t.passed, t.skipped), (1, 1));
        let got: Vec<_> = t.failures.iter().map(said).collect();
        assert_eq!(
            got,
            [
                (
                    "adds: expect(received).toBe(expected) | Expected: 3 | Received: 2",
                    Some("__tests__/a.test.ts"),
                    Some(2)
                ),
                ("vitest: TypeError: boom", Some("src/calc.ts"), Some(4)),
                (
                    "Cannot find module '../src/no' from '__tests__/b.test.ts'",
                    Some("__tests__/b.test.ts"),
                    None
                ),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
