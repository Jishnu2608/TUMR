//! TMW-09: limits that show only while a project runs in TUMR Mate. Android's log names the screen,
//! service or provider it did not find, also when the app hides the error, so this works in every
//! framework without changing the project. The signs are in `data/rules.json`, measured in POC-16.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use crate::check::feature_text;

#[derive(Debug, Deserialize)]
struct Signs {
    signs: Vec<(String, String)>,
}

static SIGNS: LazyLock<Vec<(Regex, String)>> = LazyLock::new(|| {
    let all: Signs = serde_json::from_str(include_str!("../data/rules.json")).expect("tested");
    all.signs
        .into_iter()
        .map(|(p, f)| (Regex::new(&p).expect("tested"), f))
        .collect()
});

/// The Mate whose project is watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    /// Its package.
    pub package: String,
    /// Its user id on the device (`10234`).
    pub uid: Option<u32>,
    /// The permission question on the screen is Mate's. Android's own process asks it and names
    /// only the permission that nobody may ask for; who asked is in the line before.
    pub asks: bool,
}

/// A limit the project met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Met {
    /// The feature's name in the rules.
    pub feature: String,
    pub what: String,
}

impl Met {
    /// What the card says. `folder`: the project's.
    #[must_use]
    pub fn text(&self, folder: &str) -> String {
        let text = feature_text(&self.feature, &self.what, folder).unwrap_or_default();
        // the card has a button for that
        match text.split_once(" Run it as its own app instead") {
            Some((text, _)) => text.to_string(),
            None => text,
        }
    }
}

/// One line of `logcat -v threadtime`: process, tag and message.
fn parts(line: &str) -> Option<(u32, &str, &str)> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\d\d-\d\d \S+\s+(?:\d+\s+)??(\d+)\s+\d+ [VDIWEF] (.*?)\s*: (.*)$")
            .expect("a fixed expression")
    });
    let c = LINE.captures(line.trim_end())?;
    Some((
        c.get(1)?.as_str().parse().ok()?,
        c.get(2)?.as_str(),
        c.get(3)?.as_str(),
    ))
}

/// The limit a line of the device's log tells about, if it is one of the project in this Mate.
/// `mates`: whether a process belongs to it. MATE-076: other apps have the same troubles (Play
/// services looks for providers too), so a line counts only from Mate's own processes, or when
/// Android itself says that Mate asked.
pub fn met(line: &str, mate: &mut Watched, mates: impl FnOnce(u32) -> bool) -> Option<Met> {
    let (pid, tag, text) = parts(line)?;
    let from_mate = |text: &str| {
        let uid = |u: u32| [format!("from uid {u}"), format!("uid={u}")];
        let names = [
            format!("cmp={}/", mate.package),
            format!("({})", mate.package),
        ];
        let signs = mate.uid.map(uid).into_iter().flatten().chain(names);
        signs.into_iter().any(|sign| {
            text.match_indices(&sign)
                // `from uid 1023` is not `from uid 10234`
                .any(|(i, _)| !text[i + sign.len()..].starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    if text.contains("act=android.content.pm.action.REQUEST_PERMISSIONS ") {
        mate.asks = from_mate(text);
        return None;
    }
    let (feature, what) = SIGNS.iter().find_map(|(sign, feature)| {
        let c = sign.captures(text)?;
        let what = c.get(1).map_or("", |w| w.as_str()).trim_end_matches('}');
        Some((feature, what))
    })?;
    let asked = from_mate(text) || (tag == "GrantPermissionsViewModel" && mate.asks);
    // Android opened something of Mate itself: no limit
    if feature == "activities" && what.starts_with("com.tumr.mate.") {
        return None;
    }
    // MATE-120: providers of Android Auto and Google, which libraries ask for on every device
    // (Media3: is the phone in a car?); as an own app they do not answer either
    let of_others = ["androidx.car.", "com.google.android."];
    if feature == "providers" && of_others.iter().any(|o| what.starts_with(o)) {
        return None;
    }
    // a page nobody can show is no matter of Mate
    if feature == "links" && what.starts_with("http") {
        return None;
    }
    (asked || mates(pid)).then(|| Met {
        feature: feature.clone(),
        what: what
            .rsplit(['.', '$'])
            .next()
            .unwrap_or(what)
            .trim_end_matches(':')
            .to_string(),
    })
}
