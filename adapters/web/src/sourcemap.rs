//! Source maps (version 3): the original file, line and column of a position in served code.
//! Only the `mappings`, `sources` and `sourceRoot` fields are read; index maps (`sections`) are
//! not supported and return no position.

use base64::Engine as _;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Segment {
    col: u32,
    source: u32,
    line: u32,
    src_col: u32,
}

/// A parsed source map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMap {
    sources: Vec<String>,
    lines: Vec<Vec<Segment>>,
}

fn digit(c: u8) -> Option<i64> {
    let v = match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(i64::from(v))
}

/// Base64 VLQ values of one segment.
fn vlq(s: &str) -> Option<Vec<i64>> {
    let mut out = Vec::new();
    let (mut value, mut shift) = (0i64, 0u32);
    for c in s.bytes() {
        let d = digit(c)?;
        if shift > 60 {
            return None;
        }
        value += (d & 31) << shift;
        if d & 32 == 0 {
            let neg = value & 1 == 1;
            let v = value >> 1;
            out.push(if neg { -v } else { v });
            value = 0;
            shift = 0;
        } else {
            shift += 5;
        }
    }
    (shift == 0).then_some(out)
}

fn add(base: u32, delta: i64) -> Option<u32> {
    u32::try_from(i64::from(base) + delta).ok()
}

impl SourceMap {
    /// Parses a source map's JSON.
    #[must_use]
    pub fn parse(v: &Value) -> Option<Self> {
        if let Some(sections) = v["sections"].as_array() {
            return Self::joined(sections);
        }
        let mappings = v["mappings"].as_str()?;
        let root = v["sourceRoot"].as_str().unwrap_or("");
        let sources = v["sources"]
            .as_array()?
            .iter()
            .map(|s| {
                let s = s.as_str().unwrap_or("");
                if root.is_empty() || s.contains("://") || s.starts_with('/') {
                    s.to_string()
                } else {
                    format!("{}/{s}", root.trim_end_matches('/'))
                }
            })
            .collect();
        let (mut source, mut line, mut src_col) = (0u32, 0u32, 0u32);
        let mut lines = Vec::new();
        for text in mappings.split(';') {
            let mut col = 0u32;
            let mut segs = Vec::new();
            for seg in text.split(',').filter(|s| !s.is_empty()) {
                let f = vlq(seg)?;
                col = add(col, *f.first()?)?;
                if f.len() >= 4 {
                    source = add(source, f[1])?;
                    line = add(line, f[2])?;
                    src_col = add(src_col, f[3])?;
                    segs.push(Segment {
                        col,
                        source,
                        line,
                        src_col,
                    });
                }
            }
            lines.push(segs);
        }
        Some(Self { sources, lines })
    }

    /// An index map: one map per part of the script, each from its own position on (Turbopack).
    fn joined(sections: &[Value]) -> Option<Self> {
        let mut all = Self {
            sources: Vec::new(),
            lines: Vec::new(),
        };
        for part in sections {
            let at = |k: &str| u32::try_from(part["offset"][k].as_u64()?).ok();
            let (line, col) = (usize::try_from(at("line")?).ok()?, at("column")?);
            let Some(map) = Self::parse(&part["map"]) else {
                continue;
            };
            let before = u32::try_from(all.sources.len()).ok()?;
            all.sources.extend(map.sources);
            if all.lines.len() < line + map.lines.len() {
                all.lines.resize_with(line + map.lines.len(), Vec::new);
            }
            for (i, segs) in map.lines.into_iter().enumerate() {
                let shift = if i == 0 { col } else { 0 };
                all.lines[line + i].extend(segs.into_iter().map(|s| Segment {
                    col: s.col + shift,
                    source: s.source + before,
                    ..s
                }));
            }
        }
        Some(all)
    }

    /// The original source, line and column (all 0-based) of a generated position (0-based).
    #[must_use]
    pub fn lookup(&self, line: u32, col: u32) -> Option<(&str, u32, u32)> {
        let segs = self.lines.get(usize::try_from(line).ok()?)?;
        let seg = segs
            .iter()
            .rev()
            .find(|s| s.col <= col)
            .or_else(|| segs.first())?;
        let src = self.sources.get(usize::try_from(seg.source).ok()?)?;
        Some((src.as_str(), seg.line, seg.src_col))
    }
}

/// The source map named by a script's last `sourceMappingURL` comment: inline (`data:` URL,
/// base64) or the URL of a separate file, resolved against the script's own path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapRef {
    Inline(String),
    Url(String),
}

/// Finds the script's source map reference.
#[must_use]
pub fn map_ref(script: &str, script_path: &str) -> Option<MapRef> {
    let i = script.rfind("sourceMappingURL=")?;
    let url = script[i + "sourceMappingURL=".len()..]
        .split_whitespace()
        .next()?
        .trim_end_matches("*/");
    if let Some(data) = url.strip_prefix("data:") {
        let (_, b64) = data.split_once("base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
        return Some(MapRef::Inline(String::from_utf8(bytes).ok()?));
    }
    if url.contains("://") {
        return None; // another host: not fetched
    }
    if url.starts_with('/') {
        return Some(MapRef::Url(url.to_string()));
    }
    let dir = script_path.rsplit_once('/').map_or("", |(d, _)| d);
    Some(MapRef::Url(format!("{dir}/{url}")))
}

/// A map's source name as a path relative to the project (prefixes such as `webpack://app/`,
/// `./`, `/` and `/@fs/` removed); `None` for sources that are not files (`<anonymous>`).
#[must_use]
pub fn source_path(source: &str) -> Option<String> {
    let mut s = source.split(['?', '#']).next().unwrap_or("");
    if let Some(rest) = s.strip_prefix("webpack://") {
        s = rest.split_once('/').map_or(rest, |(_, p)| p);
    } else if let Some(rest) = s.strip_prefix("file:///") {
        s = rest;
    } else if s.contains("://") || s.starts_with('<') {
        return None;
    }
    let s = s.trim_start_matches("./").trim_start_matches('/');
    let s = s.strip_prefix("@fs/").unwrap_or(s);
    (!s.is_empty()).then(|| s.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vlq_decodes_known_values() {
        assert_eq!(vlq("AAAA"), Some(vec![0, 0, 0, 0]));
        assert_eq!(vlq("AACA"), Some(vec![0, 0, 1, 0]));
        assert_eq!(vlq("D"), Some(vec![-1]));
        assert_eq!(vlq("gB"), Some(vec![16]));
        assert_eq!(vlq("g"), None); // continuation without an end
    }

    #[test]
    fn lookup_finds_the_original_line() {
        // line 0 → src 0:0; line 1 col 4 → src line 2 col 2; line 2 → src line 5
        let m = SourceMap::parse(&json!({
            "version": 3, "sources": ["src/App.jsx"], "mappings": "AAAA;IAEE;AAGA"
        }))
        .unwrap();
        assert_eq!(m.lookup(0, 0), Some(("src/App.jsx", 0, 0)));
        assert_eq!(m.lookup(1, 10), Some(("src/App.jsx", 2, 2)));
        assert_eq!(m.lookup(2, 0), Some(("src/App.jsx", 5, 2)));
        assert_eq!(m.lookup(9, 0), None);
    }

    #[test]
    fn an_index_map_joins_its_parts() {
        let one = |s: &str| json!({ "sources": [s], "mappings": "AAAA;IAEE" });
        let m = SourceMap::parse(&json!({ "version": 3, "sections": [
            { "offset": { "line": 0, "column": 0 }, "map": one("a.js") },
            { "offset": { "line": 17, "column": 0 }, "map": one("b.js") }
        ] }))
        .unwrap();
        assert_eq!(m.lookup(1, 9), Some(("a.js", 2, 2)));
        assert_eq!(m.lookup(18, 9), Some(("b.js", 2, 2)));
        assert_eq!(m.lookup(5, 0), None);
    }

    #[test]
    fn source_root_is_joined() {
        let m = SourceMap::parse(
            &json!({ "sourceRoot": "/src/", "sources": ["a.ts", "/b.ts"], "mappings": "AAAA" }),
        )
        .unwrap();
        assert_eq!(
            m.sources,
            vec!["/src/a.ts".to_string(), "/b.ts".to_string()]
        );
    }

    #[test]
    fn map_references() {
        let inline =
            "x();\n//# sourceMappingURL=data:application/json;base64,eyJ2ZXJzaW9uIjozfQ==\n";
        assert_eq!(
            map_ref(inline, "/src/a.js"),
            Some(MapRef::Inline("{\"version\":3}".into()))
        );
        assert_eq!(
            map_ref("x();\n//# sourceMappingURL=a.js.map", "/assets/a.js"),
            Some(MapRef::Url("/assets/a.js.map".into()))
        );
        assert_eq!(map_ref("x();", "/a.js"), None);
        assert_eq!(
            map_ref("//# sourceMappingURL=https://cdn/x.map", "/a.js"),
            None
        );
    }

    #[test]
    fn source_paths() {
        assert_eq!(
            source_path("webpack://my-app/./app/page.js"),
            Some("app/page.js".into())
        );
        assert_eq!(source_path("/src/App.jsx?t=1"), Some("src/App.jsx".into()));
        assert_eq!(source_path("/@fs/D:/p/x.js"), Some("D:/p/x.js".into()));
        assert_eq!(source_path("<anonymous>"), None);
        assert_eq!(source_path("https://cdn.example/lib.js"), None);
    }
}
