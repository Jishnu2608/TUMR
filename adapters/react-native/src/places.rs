//! TB-120: Metro translates a position with the map of the code it would send now, also when the
//! app still runs the code from its start. After a change to one file, every error in a file behind
//! it in that code was named some lines too high or too low; React Native's own error screen does
//! the same. So the place of each file in the app's code is kept when the app loads it.

use std::time::{Duration, Instant};

/// Where each file stands in the code that an app loaded at its start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    /// The code's address, as in the app's own stack traces.
    url: String,
    /// The file, its first line (1-based) and how many lines it has.
    files: Vec<(String, u32, u32)>,
}

/// The guard around every callback is a function of the start code: its line in a stack trace has
/// that code's address.
const ADDRESS: &str = "ErrorUtils.applyWithGuard(function(){return new Error().stack})";

impl Places {
    /// Of the code that `package` runs now; `None` when the app does not answer.
    #[must_use]
    pub fn of_app(port: u16, package: &str) -> Option<Self> {
        let list = crate::logged::get(port, "/json/list")?;
        let page = crate::logged::pages(&list, package).pop()?;
        let stack = crate::logged::run(port, &page, ADDRESS)?;
        let url = address(stack["result"]["result"]["value"].as_str()?)?;
        Self::now(port, &url)
    }

    /// Of the code that Metro would send for the same address now.
    #[must_use]
    pub fn again(&self, port: u16) -> Option<Self> {
        Self::now(port, &self.url)
    }

    fn now(port: u16, url: &str) -> Option<Self> {
        let code = served(port, &path(url)?)?;
        let files = files(&code);
        (!files.is_empty()).then(|| Self {
            url: url.to_string(),
            files,
        })
    }

    /// Whether a position in this code is meant.
    #[must_use]
    pub fn is(&self, url: &str) -> bool {
        self.url == url
    }

    /// The line in `now` of what stands in `line` here. A file that has changed itself runs from
    /// its own new code, never from this one, so `None` says that the line is not to be moved.
    #[must_use]
    pub fn moved(&self, now: &Self, line: u32) -> Option<u32> {
        let at = self.files.partition_point(|(_, first, _)| *first <= line);
        let (name, first, lines) = self.files.get(at.checked_sub(1)?)?;
        let into = line.checked_sub(*first).filter(|i| i < lines)?;
        let (_, first, _) = now.files.iter().find(|(n, _, l)| n == name && l == lines)?;
        Some(first + into)
    }
}

/// `http://localhost:8081/App.bundle//&platform=android` → `/App.bundle?platform=android`: Hermes
/// writes `//&` for the `?`.
fn path(url: &str) -> Option<String> {
    let path = url.split_once("://")?.1.split_once('/')?.1;
    Some(format!("/{}", path.replacen("//&", "?", 1)))
}

fn served(port: u16, path: &str) -> Option<String> {
    crate::logged::text(port, path, 64 << 20, Duration::from_secs(4))
}

/// TB-127: the source map of the code at `url`, as Metro serves it beside the code.
#[must_use]
pub fn map(port: u16, url: &str) -> Option<String> {
    served(port, &path(url)?.replacen(".bundle?", ".map?", 1))
}

/// The first code address in a stack trace: `at applyWithGuard (http://…:1261:25)`.
fn address(stack: &str) -> Option<String> {
    let from = stack.find("(http")? + 1;
    let place = &stack[from..from + stack[from..].find(')')?];
    let mut parts = place.rsplitn(3, ':');
    let numbers = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (numbers(parts.next()?) && numbers(parts.next()?))
        .then(|| parts.next().map(str::to_string))
        .flatten()
}

/// Each file is a `__d(function …` up to `},12,[1,2],"src/shop.ts");`.
fn files(code: &str) -> Vec<(String, u32, u32)> {
    let mut out = Vec::new();
    let mut open = None;
    for (line, text) in (1u32..).zip(code.lines()) {
        if text.starts_with("__d(") {
            open = Some(line);
        }
        let Some(name) = text
            .strip_suffix("\");")
            .filter(|t| t.contains("},"))
            .and_then(|t| t.rsplit_once(",\""))
        else {
            continue;
        };
        if let Some(first) = open.take() {
            out.push((name.1.to_string(), first, line - first + 1));
        }
    }
    out
}

/// What was read last, for errors that come in groups.
#[derive(Debug, Default)]
pub struct Moves {
    start: Option<Places>,
    now: Option<(Instant, Places)>,
}

impl Moves {
    pub fn started(&mut self, places: Option<Places>) {
        *self = Self {
            start: places,
            now: None,
        };
    }

    /// The line that Metro has to be asked for.
    pub fn line(&mut self, port: u16, url: &str, line: u32) -> u32 {
        const FRESH: Duration = Duration::from_secs(2);
        let Some(start) = self.start.as_ref().filter(|s| s.is(url)) else {
            return line;
        };
        if self.now.as_ref().is_none_or(|(at, _)| at.elapsed() > FRESH) {
            self.now = start.again(port).map(|p| (Instant::now(), p));
        }
        let now = self.now.as_ref().map(|(_, p)| p);
        now.and_then(|n| start.moved(n, line)).unwrap_or(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://localhost:8081/index.bundle//&platform=android&dev=true";

    fn places(shop: &str) -> Places {
        let code = format!(
            "var __BUNDLE_START_TIME__=1;\n__d(function (g, r) {{\n  a();\n}},0,[1,2],\"App.tsx\");\n__d(function (g, r) {{\n{shop}}},1,null,\"src/shop.ts\");\n__d(function (g, r) {{\n  one();\n  return x.name;\n}},2,{{\"0\":3,\"paths\":{{}}}},\"src/tone.ts\");\n__r(0);"
        );
        Places {
            url: URL.into(),
            files: files(&code),
        }
    }

    #[test]
    fn an_error_behind_a_changed_file_keeps_its_line() {
        let start = places("  b();\n");
        assert_eq!(
            start.files,
            [
                ("App.tsx".into(), 2, 3),
                ("src/shop.ts".into(), 5, 3),
                ("src/tone.ts".into(), 8, 4)
            ]
        );
        let now = places("  b();\n  c();\n  d();\n");
        assert_eq!(start.moved(&now, 10), Some(12), "two lines more before it");
        assert_eq!(start.moved(&now, 3), Some(3), "nothing changed before it");
        assert_eq!(start.moved(&now, 6), None, "the changed file itself");
        assert_eq!(start.moved(&now, 1), None);
    }

    #[test]
    fn hermes_addresses_are_metros_again() {
        assert_eq!(
            path(URL).as_deref(),
            Some("/index.bundle?platform=android&dev=true")
        );
    }

    #[test]
    fn the_address_is_the_apps_own() {
        let stack = format!("Error\n    at anonymous (:1:54)\n    at apply (native)\n    at applyWithGuard ({URL}:1261:25)\n    at global (:1:26)");
        assert_eq!(address(&stack).as_deref(), Some(URL));
        assert_eq!(address("Error\n    at global (:1:26)"), None);
    }
}
