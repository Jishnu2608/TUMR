//! USB-206: one record per run or reload: an ID, its steps with start and end times, the state
//! it is in, and a structured error. A step counts as done only when the next one starts or the
//! operation succeeds, and the operation succeeds only when the adapter reported success: a run
//! never reads "running" before its app really started. A failure while the device is gone is
//! reported as "device disconnected", not as a build or install error.

use std::collections::VecDeque;

use serde::Serialize;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

/// Where an operation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpState {
    Validating,
    WaitingForDevice,
    Building,
    Installing,
    Launching,
    Reloading,
    /// A run whose app started (the operation succeeded).
    Running,
    /// A reload or another operation that finished.
    Succeeded,
    Failed,
    Cancelled,
}

impl OpState {
    #[must_use]
    pub fn is_final(self) -> bool {
        matches!(
            self,
            Self::Running | Self::Succeeded | Self::Failed | Self::Cancelled
        )
    }
}

/// One step and its times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub state: OpState,
    pub started_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    /// `Some(true)` done, `Some(false)` failed here, `None` still running.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

/// Why an operation failed, for people and programs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpError {
    /// The step it failed in.
    pub step: OpState,
    /// `device_disconnected`, `build_failed`, `install_failed`, `launch_failed`, `missing`,
    /// `unavailable`, `cancelled`, `failed`.
    pub code: String,
    pub message: String,
}

/// A run or reload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Operation {
    pub id: String,
    /// `run`, `reload`.
    pub kind: String,
    /// The device as shown (emulator name or a phone's opaque ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub state: OpState,
    pub started_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    pub steps: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<OpError>,
}

impl Operation {
    /// A new operation in `Validating`.
    #[must_use]
    pub fn start(kind: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let at = now_ms();
        Self {
            id: format!("op-{at:x}-{}", N.fetch_add(1, Ordering::Relaxed)),
            kind: kind.into(),
            device: None,
            state: OpState::Validating,
            started_ms: at,
            ended_ms: None,
            steps: vec![Step {
                state: OpState::Validating,
                started_ms: at,
                ended_ms: None,
                ok: None,
            }],
            error: None,
        }
    }

    fn close_step(&mut self, ok: bool, at: u64) {
        if let Some(s) = self.steps.last_mut().filter(|s| s.ended_ms.is_none()) {
            s.ended_ms = Some(at);
            s.ok = Some(ok);
        }
    }

    /// Moves to a working step (the previous one is done). Ignored once final, or when the
    /// operation is in that step already.
    pub fn enter(&mut self, state: OpState) {
        if self.state.is_final() || self.state == state || state.is_final() {
            return;
        }
        let at = now_ms();
        self.close_step(true, at);
        self.state = state;
        self.steps.push(Step {
            state,
            started_ms: at,
            ended_ms: None,
            ok: None,
        });
    }

    /// OPT-112: how long each stage took, in milliseconds and in the order they began; a stage
    /// entered twice counts once, with both times.
    #[must_use]
    pub fn stages(&self) -> Vec<(OpState, u64)> {
        let mut v: Vec<(OpState, u64)> = Vec::new();
        for s in &self.steps {
            let ms = s.ended_ms.map_or(0, |end| end.saturating_sub(s.started_ms));
            match v.iter_mut().find(|(state, _)| *state == s.state) {
                Some((_, sum)) => *sum += ms,
                None => v.push((s.state, ms)),
            }
        }
        v
    }

    /// The stages as one line for the log: `validating 0.2 s, building 3.1 s, launching 1.0 s`.
    #[must_use]
    pub fn stage_line(&self) -> String {
        let part = |(state, ms): (OpState, u64)| {
            let name = serde_json::to_value(state).unwrap_or_default();
            format!(
                "{} {}.{} s",
                name.as_str().unwrap_or("?").replace('_', " "),
                ms / 1000,
                ms % 1000 / 100
            )
        };
        let parts: Vec<String> = self.stages().into_iter().map(part).collect();
        parts.join(", ")
    }

    /// The adapter reported success: a run's app is running, a reload is applied.
    pub fn succeed(&mut self) {
        if self.state.is_final() {
            return;
        }
        let at = now_ms();
        self.close_step(true, at);
        self.state = if self.kind == "run" {
            OpState::Running
        } else {
            OpState::Succeeded
        };
        self.ended_ms = Some(at);
    }

    /// Fails in the current step. `device_online = false` makes it a disconnect, whatever the
    /// tool said (adb errors after an unplug look like install or launch errors).
    pub fn fail(&mut self, code: &str, message: &str, device_online: bool) {
        if self.state.is_final() {
            return;
        }
        let at = now_ms();
        let step = self.state;
        self.close_step(false, at);
        let (code, message) = if device_online || code == "cancelled" {
            (code.to_string(), message.to_string())
        } else {
            (
                "device_disconnected".to_string(),
                format!(
                    "{} failed: device disconnected ({message})",
                    step_noun(step)
                ),
            )
        };
        self.state = if code == "cancelled" {
            OpState::Cancelled
        } else {
            OpState::Failed
        };
        self.ended_ms = Some(at);
        self.error = Some(OpError {
            step,
            code,
            message,
        });
    }
}

/// "installation", "build", … for messages.
#[must_use]
pub fn step_noun(s: OpState) -> &'static str {
    match s {
        OpState::Validating => "validation",
        OpState::WaitingForDevice => "waiting for the device",
        OpState::Building => "build",
        OpState::Installing => "installation",
        OpState::Launching => "launch",
        OpState::Reloading => "reload",
        _ => "operation",
    }
}

/// The current operation and the last finished ones.
#[derive(Debug, Default)]
pub struct Operations {
    pub current: Option<Operation>,
    recent: VecDeque<Operation>,
}

impl Operations {
    const KEEP: usize = 20;

    /// Starts a new current operation (a previous unfinished one is cancelled).
    pub fn begin(&mut self, op: Operation) {
        if let Some(mut old) = self.current.take() {
            old.fail("cancelled", "replaced by a new operation", true);
            self.keep(old);
        }
        self.current = Some(op);
    }

    /// Ends operation `id` with `f` and keeps it; returns it. TB-101: never another one: when a
    /// new operation has replaced it meanwhile, its record says so already.
    pub fn end(&mut self, id: &str, f: impl FnOnce(&mut Operation)) -> Option<Operation> {
        if self.current.as_ref().is_none_or(|op| op.id != id) {
            return self.recent.iter().rev().find(|op| op.id == id).cloned();
        }
        let mut op = self.current.take()?;
        f(&mut op);
        self.keep(op.clone());
        Some(op)
    }

    fn keep(&mut self, op: Operation) {
        self.recent.push_back(op);
        while self.recent.len() > Self::KEEP {
            self.recent.pop_front();
        }
    }

    /// Newest first.
    #[must_use]
    pub fn recent(&self, limit: usize) -> Vec<Operation> {
        self.recent.iter().rev().take(limit).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OPT-112: the stages add up to the whole run.
    #[test]
    fn stages_add_up_to_the_whole() {
        let mut op = Operation::start("run");
        for s in [
            OpState::WaitingForDevice,
            OpState::Building,
            OpState::Launching,
            OpState::Building,
        ] {
            std::thread::sleep(std::time::Duration::from_millis(15));
            op.enter(s);
        }
        op.succeed();
        let stages = op.stages();
        assert_eq!(stages.len(), 4, "building is one stage");
        let sum: u64 = stages.iter().map(|(_, ms)| ms).sum();
        assert_eq!(sum, op.ended_ms.unwrap() - op.started_ms);
        assert!(op
            .stage_line()
            .starts_with("validating 0.0 s, waiting for device"));
    }

    #[test]
    fn a_run_succeeds_only_at_the_end() {
        let mut op = Operation::start("run");
        assert_eq!(op.state, OpState::Validating);
        for s in [OpState::Building, OpState::Installing, OpState::Launching] {
            op.enter(s);
            assert_eq!(op.state, s);
            assert!(op.ended_ms.is_none(), "not finished while {s:?}");
        }
        op.enter(OpState::Launching); // repeated: no new step
        assert_eq!(op.steps.len(), 4);
        op.enter(OpState::Running); // a final state cannot be entered: only succeed()
        assert_eq!(op.state, OpState::Launching);
        op.succeed();
        assert_eq!(op.state, OpState::Running);
        assert!(op
            .steps
            .iter()
            .all(|s| s.ok == Some(true) && s.ended_ms.is_some()));
        op.fail("install_failed", "late", true);
        assert_eq!(op.state, OpState::Running, "final states stay");
    }

    #[test]
    fn unplug_during_install_is_a_disconnect() {
        let mut op = Operation::start("run");
        op.enter(OpState::Building);
        op.enter(OpState::Installing);
        op.fail("install_failed", "adb: device 'X' not found", false);
        assert_eq!(op.state, OpState::Failed);
        let e = op.error.as_ref().unwrap();
        assert_eq!(
            (e.step, e.code.as_str()),
            (OpState::Installing, "device_disconnected")
        );
        assert!(
            e.message
                .starts_with("installation failed: device disconnected"),
            "{}",
            e.message
        );
        assert_eq!(op.steps.last().unwrap().ok, Some(false));
        assert_ne!(op.state, OpState::Running);
    }

    #[test]
    fn errors_keep_their_code_while_the_device_is_there() {
        let mut op = Operation::start("run");
        op.enter(OpState::Building);
        op.fail("build_failed", "Compilation error", true);
        assert_eq!(op.error.unwrap().code, "build_failed");
        let mut r = Operation::start("reload");
        r.enter(OpState::Reloading);
        r.succeed();
        assert_eq!(r.state, OpState::Succeeded);
    }

    #[test]
    fn a_new_operation_cancels_the_unfinished_one() {
        let mut ops = Operations::default();
        let a = Operation::start("run");
        let a_id = a.id.clone();
        ops.begin(a);
        let b = Operation::start("run");
        let b_id = b.id.clone();
        ops.begin(b);
        let old = &ops.recent(5)[0];
        assert_eq!(
            (old.id.as_str(), old.state),
            (a_id.as_str(), OpState::Cancelled)
        );
        // TB-101: the replaced one ends late; the new one goes on
        let late = ops.end(&a_id, Operation::succeed).unwrap();
        assert_eq!(late.state, OpState::Cancelled);
        assert!(ops.current.is_some());
        let done = ops.end(&b_id, Operation::succeed).unwrap();
        assert_eq!(done.state, OpState::Running);
        assert!(ops.current.is_none());
        assert_eq!(ops.recent(5).len(), 2);
    }
}
