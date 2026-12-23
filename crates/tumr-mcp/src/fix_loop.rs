//! LOOP-07 / LOOP-09: when an agent should go on fixing the app and when it should stop. The stop
//! hook (`tumr agent hook`) and the `wait_for_app` tool follow the same rules.

use serde_json::Value;

/// Reports of the same problems in a row before the hook lets the agent stop.
pub const STUCK_LIMIT: u32 = 5;
/// Appearances of one problem set, with other sets in between, that count as going in circles.
pub const CIRCLE_LIMIT: usize = 3;
/// The problems as a sorted list of fingerprints: the same set again means no progress.
#[must_use]
pub fn signature(problems: &[Value]) -> String {
    let mut v: Vec<&str> = problems
        .iter()
        .map(|p| p["fp"].as_str().unwrap_or("?"))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.join(",")
}

/// Where the loop stands for one agent and project.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Loop {
    /// Reports in a row of the problem set [`Loop::last`] (above [`STUCK_LIMIT`]: given up).
    pub stuck: u32,
    /// [`signature`] of the last report.
    pub last: String,
    /// "Still building" answers in a row.
    pub busy: u32,
    /// AG-01: send-backs for this prompt.
    pub sends: u32,
    /// LOOP-07: the Core's save counter at the last check that found problems (`None`: none yet).
    pub saves: Option<u64>,
    /// LOOP-07: the agent was let go with problems left; the reason was said.
    pub left: bool,
    /// LOOP-07: the problem sets of this turn, one entry each time the set changed.
    pub history: Vec<String>,
}

/// Why the loop lets the agent stop although problems are left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaveUp {
    /// The same problems [`STUCK_LIMIT`] times in a row.
    Stuck,
    /// The agent ended its turn without saving a file since the last report.
    NothingChanged,
    /// The same problems keep coming back in turns.
    Circles,
}

impl GaveUp {
    /// The line for the home screen's feed.
    #[must_use]
    pub fn message(self, name: &str, first: &str) -> String {
        match self {
            GaveUp::Stuck => format!(
                "Stopped sending {name} back: the same problem came {STUCK_LIMIT} times in a row ({first})"
            ),
            GaveUp::NothingChanged => format!(
                "Stopped sending {name} back: it ended its turn without changing a file ({first}). Its answer may say why"
            ),
            GaveUp::Circles => format!(
                "Stopped sending {name} back: it goes in circles, the same problem came back {CIRCLE_LIMIT} times ({first})"
            ),
        }
    }
}

/// The loop belongs to one prompt of the user: a new one starts every count again. What was saved
/// at the last check stays, so an old problem comes back only once this prompt changed a file.
#[must_use]
pub fn start_turn(l: Loop) -> Loop {
    Loop {
        stuck: 0,
        sends: 0,
        history: Vec::new(),
        ..l
    }
}

/// Whether the agent should go on with these problems after `prev`; also why the loop gives up now
/// (said once).
/// Each change of the problem set starts the count again: the agent is making progress.
/// `saves` is the Core's save counter (`None` from an older Core).
#[must_use]
pub fn step(problems: &[Value], prev: &Loop, saves: Option<u64>) -> (bool, Loop, Option<GaveUp>) {
    if problems.is_empty() {
        return (false, Loop::default(), None);
    }
    let last = signature(problems);
    let same = last == prev.last;
    if same && prev.stuck <= STUCK_LIMIT && prev.saves.is_some() && prev.saves == saves {
        // the agent answered the report without touching a file: it left the problem on purpose,
        // asks the user something, or cannot fix it. Quiet until a file is saved.
        let next = Loop {
            left: true,
            busy: 0,
            ..prev.clone()
        };
        return (false, next, (!prev.left).then_some(GaveUp::NothingChanged));
    }
    let mut next = Loop {
        stuck: if same { prev.stuck + 1 } else { 1 },
        last,
        busy: 0,
        left: false,
        ..prev.clone()
    };
    if !same {
        next.history.push(next.last.clone());
        if next.history.iter().filter(|h| **h == next.last).count() >= CIRCLE_LIMIT {
            return (false, next, Some(GaveUp::Circles));
        }
    }
    if next.stuck > STUCK_LIMIT {
        // given up on this set; quiet until the problems change
        let gave_up = (prev.stuck == STUCK_LIMIT).then_some(GaveUp::Stuck);
        return (false, next, gave_up);
    }
    (true, next, None)
}

/// LOOP-09: the loop inside `wait_for_app`, for an agent whose stop hook cannot reach the runtime
/// (Codex with its Windows sandbox on: the hook runs as another account, the MCP server does not)
/// or cannot send it back (`grok` in the terminal).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ToolLoop {
    /// The agent's client id and name; `None`: the stop hook does the work, no loop here.
    pub agent: Option<(String, String)>,
    pub looping: Loop,
    /// Runtime errors and crashes up to this number were there before the agent's last save.
    since: u64,
    /// The newest problem number of the last answer.
    cursor: u64,
    epoch: u64,
    /// The last thing said about the open problems, repeated while nothing is saved.
    said: String,
}

/// What one look at the app means for the loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// No open problem: the agent may finish.
    Clean,
    /// Nothing was saved since the last answer: say the same again; it does not count.
    Again(String),
    /// Open problems: go on fixing.
    GoOn,
    /// Open problems, but more tries would not help.
    GiveUp(GaveUp),
}

impl ToolLoop {
    /// Takes one `agent.check` answer; also the problems that are open: every build problem, and
    /// the runtime errors and crashes that came since the agent's last save.
    pub fn look(&mut self, v: &Value) -> (Look, Vec<Value>) {
        let n = |f: &str| v[f].as_u64().unwrap_or(0);
        if n("epoch") != self.epoch {
            let agent = self.agent.take();
            *self = Self {
                agent,
                epoch: n("epoch"),
                ..Self::default()
            };
        }
        let saves = v["saves"].as_u64();
        let unsaved = self.looping.saves.is_some() && self.looping.saves == saves;
        let since = if unsaved { self.since } else { self.cursor };
        let flagged = v["flagged"].as_array();
        let open: Vec<Value> = v["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| {
                p["category"] == "build"
                    || p["seq"].as_u64().is_none_or(|s| s > since)
                    || flagged.is_some_and(|f| f.contains(&p["fp"]))
            })
            .cloned()
            .collect();
        self.since = since;
        self.cursor = n("cursor");
        if open.is_empty() {
            self.looping = Loop {
                saves,
                ..Loop::default()
            };
            self.said.clear();
            return (Look::Clean, open);
        }
        if unsaved && signature(&open) == self.looping.last {
            return (Look::Again(self.said.clone()), open);
        }
        if self.looping.left {
            // it was told to stop; code saved after that is new work
            self.looping = start_turn(self.looping.clone());
        }
        let (go_on, next, why) = step(&open, &self.looping, saves);
        self.looping = next;
        self.looping.saves = saves;
        match why {
            Some(w) => {
                self.looping.left = true;
                (Look::GiveUp(w), open)
            }
            None if go_on => (Look::GoOn, open),
            None => (Look::Again(self.said.clone()), open),
        }
    }

    /// Remembers what was said; `stop`: the agent was told to stop.
    pub fn said(&mut self, text: &str, stop: bool) {
        self.said = text.to_string();
        self.looping.left = stop;
        if !stop {
            self.looping.sends += 1;
        }
    }
}
