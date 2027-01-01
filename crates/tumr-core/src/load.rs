//! OPT-136 to 140: TUMR and its tools leave the PC usable.
//!
//! One thread looks every few seconds at the programs that are certainly TUMR's (the Supervisor's
//! jobs, OPT-138) and does three things:
//! * build programs leave some processors free while somebody uses the PC (OPT-136);
//! * Java that nobody needs ends (OPT-137). Gradle ends itself after ten idle minutes
//!   (`tumr-env`, `GRADLE_OPTS`); here it ends sooner when memory is short, and Kotlin's
//!   compiler service with it. With hardly any memory left it also ends the warm-up (OPT-143);
//! * it notes what each part takes, for `tumr status` (OPT-139).
//!
//! Programs of others are not on the list and are never touched.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tumr_api::methods::LoadPart;
use tumr_device::pc::Pc;

use crate::api_server::ApiState;

/// How often the thread looks. A build's first seconds may use every processor.
const EVERY: Duration = Duration::from_secs(3);
/// Somebody is at the PC: keyboard or mouse within this time.
const AT_WORK: Duration = Duration::from_secs(60);
/// So long Java may do nothing: with enough free memory, with less than [`LESS`] free, and with
/// less than [`LITTLE`] free.
const IDLE: Duration = Duration::from_secs(10 * 60);
const IDLE_LESS: Duration = Duration::from_secs(3 * 60);
const IDLE_LITTLE: Duration = Duration::from_secs(60);
const IDLE_TIGHT: Duration = Duration::from_secs(10);
const LESS: u64 = 8 << 30;
const LITTLE: u64 = 4 << 30;
/// OPT-143: Windows begins to swap soon.
const TIGHT: u64 = 3 << 29; // 1.5 GB: at 2 GB a warm Flutter build lost its Java for nothing
/// Java below this share of one processor does nothing: its own housekeeping takes less.
const NOTHING: f64 = 0.03;

/// How many processors a build leaves free. OPT-136: a quarter, while somebody uses the PC.
/// Measured with a full React Native build on 8 processors, alternating with and without: 13 % more
/// time, and a window answers after 26 instead of 101 ms. A lower priority answered as well but cost
/// far more time: every other program goes first then, also Windows' own.
///
/// OPT-144: no difference on battery. Measured per build: 132 mWh with all processors, 126 with a
/// quarter free, 159 with half of them, 142 at low priority, 300 in Windows' energy-saving mode.
fn leaves_free(pc: Pc, untouched: Duration) -> u32 {
    let cores = u32::try_from(pc.cores).unwrap_or(1);
    if untouched < AT_WORK {
        (cores / 4).max(1)
    } else {
        0
    }
}

/// OPT-137.
fn idle_limit(free: u64) -> Duration {
    match free {
        0 => IDLE, // not known
        f if f < TIGHT => IDLE_TIGHT,
        f if f < LITTLE => IDLE_LITTLE,
        f if f < LESS => IDLE_LESS,
        _ => IDLE,
    }
}

/// What a program is to the user, by its file name.
fn part_of(exe: &str) -> &'static str {
    let e = exe.to_ascii_lowercase();
    let e = e.strip_suffix(".exe").unwrap_or(&e);
    match e {
        "java" | "javaw" => "java",
        "adb" => "adb",
        "node" => "node",
        "dart" | "dartvm" | "dartaotruntime" | "flutter_tester" => "flutter",
        "clang" | "clang++" | "ninja" | "cmake" | "cl" | "ld" | "ld.lld" | "lld" | "aapt2"
        | "hermesc" => "build",
        _ if e.starts_with("qemu") || matches!(e, "emulator" | "netsimd" | "crashpad_handler") => {
            "emulator"
        }
        _ => "other",
    }
}

/// The program that Android runs in; the emulator's helpers wait like everything else.
fn is_android(exe: &str) -> bool {
    exe.to_ascii_lowercase().starts_with("qemu-system")
}

/// Somebody looks at an emulator, or waits for it.
fn wanted(state: &ApiState, busy: bool) -> bool {
    busy || !state
        .booting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
        || state.preview.get().is_some_and(|p| p.clients() > 0)
}

/// TB-144: Android gives its own parts and every app a few seconds for an answer; beside a build or a
/// scan the emulator does not get them. So it goes first while somebody uses it. Measured 2026-12-31
/// with 6 of 8 processors busy: an app opens in 2.4 to 2.5 s instead of 2.7 s to more than 10 s. An
/// emulator uses up to four processors, so a PC with no more than those keeps the usual order.
fn preferred(pc: Pc, wanted: bool) -> bool {
    wanted && pc.cores > 4
}

fn is_build(part: &str) -> bool {
    matches!(part, "java" | "build")
}

#[derive(Debug)]
struct Seen {
    /// TB-144: the emulator goes before other programs ([`preferred`]).
    preferred: bool,
    /// TB-144: it was taken out of Windows' power throttling.
    full_speed: bool,
    part: &'static str,
    cpu: Duration,
    /// Since when a Java program does nothing.
    idle: Instant,
    free: Option<u32>,
}

/// The thread's notes, and the picture for `tumr status`.
#[derive(Debug, Default)]
pub struct Load {
    seen: Mutex<HashMap<u32, Seen>>,
    parts: Mutex<Vec<LoadPart>>,
    /// OPT-143: it was said that memory is short; said again only after it was not.
    tight: AtomicBool,
}

impl Load {
    /// What each part took at the last look.
    #[must_use]
    pub fn parts(&self) -> Vec<LoadPart> {
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The list's names, in the order they are shown.
const SHOWN: &[(&str, &str)] = &[
    ("core", "TUMR itself"),
    ("emulator", "Android emulator"),
    ("java", "Gradle and Kotlin (Java)"),
    ("build", "Compilers of the build"),
    ("flutter", "Flutter tool"),
    ("node", "Dev server (Node.js)"),
    ("adb", "adb"),
    ("other", "Other tools"),
];

/// Starts the thread, and the one for unused emulators (TB-124); they end with the Core.
pub fn start(state: &ApiState) {
    crate::unused::start(state);
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    // TB-93: an install that waits for a tap on the phone says so
    let to = weak.clone();
    let _ = tumr_device::app::ON_WAIT.set(Box::new(move |text| {
        if let Some(state) = to.upgrade() {
            crate::run_api::say(&state, text);
        }
    }));
    let pc = Pc::here();
    let _ = std::thread::Builder::new()
        .name("tumr-load".into())
        .spawn(move || {
            let mut last = Instant::now();
            loop {
                std::thread::sleep(EVERY);
                let Some(state) = weak.upgrade() else { return };
                let took = last.elapsed();
                last = Instant::now();
                look(&state, pc, took);
            }
        });
}

/// One look; `took`: the time since the one before.
#[allow(clippy::too_many_lines)] // one step after the other
fn look(state: &ApiState, pc: Pc, took: Duration) {
    let mut ours = state.supervisor.all_pids();
    ours.push(std::process::id());
    let names: HashMap<u32, String> = tumr_platform::process::list_processes()
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.pid, p.exe_name))
        .collect();
    let saving = tumr_device::pc::on_battery() && crate::api_server::battery_mode(state);
    if saving != tumr_device::pc::saving() {
        tumr_device::pc::set_saving(saving);
        tracing::info!(on = saving, "battery mode");
    }
    let free = leaves_free(pc, tumr_device::pc::untouched());
    let busy = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .current
        .is_some()
        || tool_works(state);
    let prefer = preferred(pc, wanted(state, busy));
    let memory = tumr_device::pc::free_memory();
    guard(state, memory);
    let limit = idle_limit(memory);
    let now = Instant::now();

    let mut seen = state
        .load
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    seen.retain(|pid, _| ours.contains(pid));
    let mut sums: HashMap<&str, (u64, f64, u32)> = HashMap::new();
    let mut idle = Vec::new();
    for pid in ours {
        let (Some(name), Ok(cpu)) = (names.get(&pid), tumr_platform::process::cpu_time(pid)) else {
            continue;
        };
        let part = if pid == std::process::id() {
            "core"
        } else {
            part_of(name)
        };
        let s = seen.entry(pid).or_insert(Seen {
            part,
            cpu,
            idle: now,
            free: None,
            preferred: false,
            full_speed: false,
        });
        if !s.full_speed && is_android(name) {
            if let Err(e) = tumr_platform::process::full_speed(pid) {
                tracing::warn!(error = %e, "Windows keeps slowing the emulator down");
            }
            s.full_speed = true;
        }
        let share = cpu.saturating_sub(s.cpu).as_secs_f64() / took.as_secs_f64().max(0.1);
        s.cpu = cpu;
        if busy || share > NOTHING {
            s.idle = now;
        }
        if is_build(s.part) && s.free != Some(free) {
            // ended meanwhile: nothing to do
            let _ = tumr_platform::process::leave_free(pid, free);
            s.free = Some(free);
        }
        if s.preferred != (prefer && is_android(name)) {
            // ended meanwhile: nothing to do
            let _ = tumr_platform::process::prefer(pid, !s.preferred);
            s.preferred = !s.preferred;
        }
        if s.part == "java" && now.duration_since(s.idle) >= limit {
            idle.push(pid);
        }
        let sum = sums.entry(s.part).or_default();
        sum.0 += tumr_platform::process::private_bytes(pid).unwrap_or(0);
        sum.1 += share;
        sum.2 += 1;
    }
    drop(seen);
    #[allow(clippy::cast_precision_loss)] // a processor count
    let cores = pc.cores.max(1) as f64;
    *state
        .load
        .parts
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = SHOWN
        .iter()
        .filter_map(|(id, title)| {
            let (bytes, share, count) = sums.get(id)?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 100
            let cpu = (share / cores * 100.0).round().clamp(0.0, 100.0) as u32;
            Some(LoadPart {
                id: (*id).into(),
                title: (*title).into(),
                memory_mb: bytes / (1 << 20),
                cpu_percent: cpu,
                programs: *count,
            })
        })
        .collect();
    if !idle.is_empty() {
        end_java(state, &idle, limit);
    }
}

/// OPT-143: with hardly any memory left the warm-up ends, which nobody asked for, and it is said
/// once. Idle Java ends by [`idle_limit`]; a new build waits (`run_api::wait_for_memory`).
fn guard(state: &ApiState, free: u64) {
    if free == 0 || free >= LITTLE {
        state.load.tight.store(false, Ordering::Relaxed);
    }
    if free == 0 || free >= TIGHT {
        return;
    }
    for p in state.supervisor.list() {
        if p.name.starts_with("gradle-warm:") && p.state == tumr_supervisor::RunState::Running {
            state.supervisor.stop(&p.name);
            tracing::info!("little memory: the warm-up ended");
        }
    }
    if !state.load.tight.swap(true, Ordering::Relaxed) {
        let note = "less than 1.5 GB of memory are free; TUMR ends its idle Gradle and Kotlin now. `tumr status` shows what each part takes";
        tracing::warn!(free_mb = free >> 20, "little memory");
        state
            .diag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .log("tumr", 'W', None, None, note);
    }
}

/// Programs that run as long as an app is open. Any other one is a build, a test or an
/// installation, also one added later: it may wait for a Java program that seems to do nothing.
const STAYS: &[&str] = &["emulator", "flutter:", "metro:", "web:"];

fn stays(name: &str) -> bool {
    STAYS.iter().any(|s| name.starts_with(s))
}

/// A tool that ends by itself is at work now.
pub(crate) fn tool_works(state: &ApiState) -> bool {
    state.supervisor.list().iter().any(|p| {
        !stays(&p.name)
            && matches!(
                p.state,
                tumr_supervisor::RunState::Running | tumr_supervisor::RunState::Restarting
            )
    })
}

/// Ends Java programs that do nothing. No build can begin meanwhile: the operations stay locked.
fn end_java(state: &ApiState, pids: &[u32], limit: Duration) {
    let ops = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if ops.current.is_some() || tool_works(state) {
        return;
    }
    // asked again: a number may belong to another program by now
    let ours = state.supervisor.all_pids();
    let ended = pids
        .iter()
        .filter(|p| ours.contains(p) && tumr_platform::process::end(**p).is_ok())
        .count();
    if ended > 0 {
        tracing::info!(
            programs = ended,
            idle_s = limit.as_secs(),
            "idle Gradle and Kotlin ended"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TB-144
    #[test]
    fn only_a_wanted_android_goes_first() {
        let pc = |cores| Pc { cores, memory: 0 };
        assert!(preferred(pc(8), true));
        assert!(!preferred(pc(8), false), "nobody looks at it");
        assert!(!preferred(pc(4), true), "it would take the whole PC");
        assert!(is_android("qemu-system-x86_64-headless.exe"));
        assert!(!is_android("netsimd.exe") && !is_android("java.exe"));
    }

    const GB: u64 = 1 << 30;

    #[test]
    fn builds_leave_processors_to_somebody_at_the_pc() {
        let pc = |cores| Pc {
            cores,
            memory: 16 * GB,
        };
        let (there, away) = (Duration::from_secs(2), Duration::from_secs(300));
        assert_eq!(leaves_free(pc(16), there), 4);
        assert_eq!(leaves_free(pc(8), there), 2);
        assert_eq!(leaves_free(pc(4), there), 1);
        assert_eq!(leaves_free(pc(2), there), 1);
        assert_eq!(leaves_free(pc(8), away), 0, "nobody there: all");
    }

    #[test]
    fn less_memory_less_patience() {
        assert_eq!(idle_limit(12 * GB), IDLE);
        assert_eq!(idle_limit(6 * GB), IDLE_LESS);
        assert_eq!(idle_limit(2 * GB), IDLE_LITTLE);
        assert_eq!(idle_limit(GB), IDLE_TIGHT);
        assert_eq!(idle_limit(0), IDLE, "not known");
    }

    /// Found by the bench: Gradle's client waited three minutes for a Flutter release build,
    /// took no processor time and was ended.
    #[test]
    fn builds_and_tests_keep_their_java() {
        for name in ["emulator:x", "flutter:run-1", "metro:run-1", "web:run-1"] {
            assert!(stays(name), "{name}");
        }
        for name in [
            "gradle:build-1",
            "flutter-build:build-1",
            "flutter-gradle:run-1",
            "flutter-pub:run-1",
            "test:build-1",
            "something-new:1",
        ] {
            assert!(!stays(name), "{name}");
        }
    }

    #[test]
    fn programs_have_a_place() {
        for (exe, part) in [
            ("java.exe", "java"),
            ("qemu-system-x86_64-headless.exe", "emulator"),
            ("clang++.exe", "build"),
            ("node.exe", "node"),
            ("dartvm.exe", "flutter"),
            ("cmd.exe", "other"),
        ] {
            assert_eq!(part_of(exe), part);
        }
        assert!(is_build("java") && !is_build("emulator") && !is_build("node"));
        assert!(SHOWN.iter().any(|(id, _)| *id == part_of("x.exe")));
    }
}
