//! TB-77: `project.test`: a project's unit tests, on this PC: no device is used and the running
//! app stays as it is.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tumr_adapter::testing::Tested;
use tumr_adapter::{AdapterError, Event};
use tumr_api::methods::TestParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};

use crate::api_server::{ok, ApiState};
use crate::run_api;

type Ended = Option<(Instant, Result<Value, RpcError>)>;

/// How long a result waits for the caller who was told `busy`; after that the tests run again.
const KEEP: Duration = Duration::from_secs(120);

/// Tests that run, or whose result nobody took yet.
#[derive(Debug)]
pub struct Job {
    path: String,
    module: Option<String>,
    begun: Instant,
    step: Mutex<String>,
    ended: Mutex<Ended>,
    done: Condvar,
}

impl Job {
    fn end(&self, r: Result<Value, RpcError>) {
        *self.ended.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), r));
        self.done.notify_all();
    }

    /// The result, or `None` when `limit` passed first.
    fn wait(&self, limit: Option<Duration>) -> Option<Result<Value, RpcError>> {
        let begun = Instant::now();
        let mut ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some((_, r)) = ended.as_ref() {
                return Some(r.clone());
            }
            let left = match limit {
                Some(l) => l.checked_sub(begun.elapsed())?,
                None => Duration::from_secs(60),
            };
            ended = self
                .done
                .wait_timeout(ended, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn over(&self) -> Option<Duration> {
        let ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        ended.as_ref().map(|(at, _)| at.elapsed())
    }
}

pub fn test(state: &ApiState, id: Id, p: &TestParams) -> Response {
    match inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn inner(state: &ApiState, p: &TestParams) -> Result<Value, RpcError> {
    let path = run_api::normalise(&p.path);
    if crate::project_api::require_trusted(state, &p.path).is_err() {
        crate::project_api::require_trusted(state, &path)?;
    }
    let module = p.module.clone().filter(|m| !m.trim().is_empty());
    let (job, new) = join(state, &path, module)?;
    if new {
        match state.self_ref.get().and_then(std::sync::Weak::upgrade) {
            Some(shared) => {
                let job = job.clone();
                std::thread::spawn(move || {
                    // a panic must not leave the callers waiting
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        run(&shared, &job)
                    }));
                    job.end(r.unwrap_or_else(|_| {
                        Err(RpcError::new(
                            codes::INTERNAL_ERROR,
                            "the tests ended without a result",
                        ))
                    }));
                });
            }
            None => job.end(run(state, &job)),
        }
    }
    let Some(r) = job.wait(p.answer_after_ms.map(Duration::from_millis)) else {
        let step = job.step.lock().unwrap_or_else(PoisonError::into_inner);
        let seconds = job.begun.elapsed().as_secs();
        return Ok(json!({
            "status": "busy", "project": path, "seconds": seconds,
            "running": format!("the tests: {step}, {seconds} s so far"),
        }));
    };
    let mut slot = state.tests.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.as_ref().is_some_and(|j| Arc::ptr_eq(j, &job)) {
        *slot = None;
    }
    r
}

/// The tests of this folder that run already (or whose result waits), else a new job.
fn join(
    state: &ApiState,
    path: &str,
    module: Option<String>,
) -> Result<(Arc<Job>, bool), RpcError> {
    let mut slot = state.tests.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(j) = slot.as_ref() {
        let same = j.path.eq_ignore_ascii_case(path) && j.module == module;
        match j.over() {
            Some(age) if same && age < KEEP => return Ok((j.clone(), false)),
            None if same => return Ok((j.clone(), false)),
            None => {
                return Err(RpcError::new(
                    codes::UNAVAILABLE,
                    format!(
                        "the tests of {} are running; try again when they end",
                        j.path
                    ),
                ))
            }
            Some(_) => {}
        }
    }
    let job = Arc::new(Job {
        path: path.to_string(),
        module,
        begun: Instant::now(),
        step: Mutex::new("starting".into()),
        ended: Mutex::new(None),
        done: Condvar::new(),
    });
    *slot = Some(job.clone());
    Ok((job, true))
}

fn run(state: &ApiState, job: &Arc<Job>) -> Result<Value, RpcError> {
    let path = &job.path;
    let (group, tools, other) = crate::build_api::turn(state, path, "test again when it runs")?;
    let (adapter, mut ctx) = run_api::context_for(state, path, "", &group)?;
    ctx.module.clone_from(&job.module);
    // failed tests are in the answer; they are no problems of the running app
    let log = crate::serve_api::log_sink(state, path);
    let shown = (!other && group.starts_with("build:")).then(|| run_api::events_sink(state));
    let j = job.clone();
    let sink: tumr_adapter::Sink = Arc::new(move |e| {
        if let Event::Phase { message, .. } = &e {
            j.step
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone_from(message);
            if let Some(s) = &shown {
                return s(e);
            }
        }
        log(e);
    });
    tracing::info!(adapter = adapter.id(), project = %path, "test");
    let tested = adapter.test(&ctx, &sink);
    crate::build_api::keep_tools(state, &tools, other);
    let seconds = (job.begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    match tested {
        Ok(t) => Ok(json!({
            "status": verdict(&t), "adapter": adapter.id(), "project": path, "seconds": seconds,
            "passed": (!t.uncounted).then_some(t.passed), "failed": t.failures.len(),
            "skipped": t.skipped, "failures": t.failures,
        })),
        Err(e @ AdapterError::BuildFailed { .. }) => Ok(json!({
            "status": "build_failed", "adapter": adapter.id(), "project": path,
            "error": e.to_string(), "failures": run_api::problems_of(&e), "seconds": seconds,
        })),
        Err(AdapterError::Unsupported(m)) => Err(RpcError::new(codes::INVALID_PARAMS, m)),
        Err(e) => Err(RpcError::new(codes::UNAVAILABLE, e.to_string())),
    }
}

fn verdict(t: &Tested) -> &'static str {
    if !t.failures.is_empty() {
        "failed"
    } else if t.passed == 0 && t.skipped == 0 && !t.uncounted {
        "no_tests"
    } else {
        "passed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_waits_for_the_caller_who_was_told_busy() {
        let job = Arc::new(Job {
            path: "C:/p".into(),
            module: None,
            begun: Instant::now(),
            step: Mutex::default(),
            ended: Mutex::default(),
            done: Condvar::new(),
        });
        assert!(job.wait(Some(Duration::from_millis(20))).is_none());
        assert!(job.over().is_none());
        let j = job.clone();
        let t = std::thread::spawn(move || j.wait(None));
        job.end(Ok(json!({ "status": "passed" })));
        assert_eq!(t.join().unwrap().unwrap().unwrap()["status"], "passed");
        // and again for the next one who asks
        assert!(job.wait(Some(Duration::ZERO)).is_some());
        assert!(job.over().is_some_and(|d| d < KEEP));
    }

    #[test]
    fn verdicts() {
        let t = |passed, skipped, uncounted| Tested {
            passed,
            skipped,
            uncounted,
            failures: vec![],
        };
        assert_eq!(verdict(&t(0, 0, false)), "no_tests");
        assert_eq!(verdict(&t(0, 0, true)), "passed");
        assert_eq!(verdict(&t(0, 2, false)), "passed");
    }
}
