//! MATE-167: one project on all of the owner's devices at the same time. The run itself stays on one
//! device, as always. While the owner has chosen "all together", every other paired phone, foldable
//! or tablet that is here opens the same project beside it, also one that comes later. What the
//! project's own dev server serves (React Native, Expo, web) is served to all of them; a project
//! that is built into a file (Flutter, Kotlin, Java) is opened on each.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tumr_adapter::{
    AdapterContext, AdapterError, Event, PreviewHost as _, ReloadKind, RunningApp, Shared, Sink,
};

use crate::api_server::ApiState;
use crate::mate_host::MateHost;
use crate::run_api::{Route, RunInfo};

const LOOK_EVERY: Duration = Duration::from_secs(2);
/// A device that does not open the project is asked this often in one run.
const TRIES: u8 = 3;
/// How long a stop waits for a device that is just being opened.
const ENDS: Duration = Duration::from_secs(10);
const SHOWN: Duration = Duration::from_secs(60);

/// The project on one more device.
#[derive(Clone)]
struct Beside {
    /// The pairing.
    pair: String,
    name: String,
    group: String,
    host: MateHost,
    app: Arc<Mutex<Box<dyn RunningApp>>>,
    /// The device went out of reach; the project comes back with it.
    away: bool,
}

#[derive(Default)]
pub struct Together {
    now: Mutex<Now>,
    /// Builds, openings and reloads, one after the other.
    work: Mutex<()>,
    /// The reload that waits for `work`: several saves in a row are one.
    due: Mutex<Option<ReloadKind>>,
}

impl std::fmt::Debug for Together {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Together").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Now {
    /// Which run this is; another number: that run is over.
    turn: u64,
    beside: Vec<Beside>,
    /// The group of the device that is being opened.
    opening: Option<String>,
    /// How often a device did not take the project; [`TRIES`]: not again in this run.
    out: HashMap<String, u8>,
    /// The devices with Mate behind another app, which has been said.
    asked: HashSet<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pairings of the devices that show the project beside the run's own.
pub(crate) fn open_on(state: &ApiState) -> Vec<String> {
    let now = lock(&state.together.now);
    let open = now.beside.iter().filter(|b| !b.away && b.host.is_open());
    open.map(|b| b.pair.clone()).collect()
}

/// After the project is open on the run's own device: the others follow until the run is over.
/// Only for a run on a phone, which the owner has chosen; a run on the emulator stays there.
pub(crate) fn start(state: &ApiState, info: &RunInfo, ctx: &AdapterContext) {
    if info.route != Route::Preview || !is_phone(state, &info.serial) {
        return;
    }
    let turn = lock(&state.together.now).turn;
    let weak = state.self_ref.get().cloned().unwrap_or_default();
    let (info, ctx) = (info.clone(), ctx.clone());
    let _ = std::thread::Builder::new()
        .name("mate-together".into())
        .spawn(move || loop {
            {
                let Some(state) = weak.upgrade() else { return };
                if lock(&state.together.now).turn != turn {
                    return;
                }
                look(&state, turn, &info, &ctx);
            }
            std::thread::sleep(LOOK_EVERY);
        });
}

fn is_phone(state: &ApiState, serial: &str) -> bool {
    use tumr_device::device_model::{kind_of, DeviceKind};
    crate::wifi_api::over_wifi(state, serial) || kind_of(serial, None) != DeviceKind::Emulator
}

/// The run is over: the project closes on all the others too.
pub(crate) fn stop(state: &ApiState) {
    let t = &state.together;
    let (all, opening) = {
        let mut now = lock(&t.now);
        now.turn += 1;
        now.out.clear();
        now.asked.clear();
        (std::mem::take(&mut now.beside), now.opening.clone())
    };
    *lock(&t.due) = None;
    if let Some(group) = opening {
        // it may wait for TUMR Mate, which has no process here
        tumr_device::cancel::all();
        let _ = state.supervisor.stop_members(&group);
        // the next run may want the same device: not before this one has let go of it
        let begun = Instant::now();
        while lock(&t.now).opening.is_some() && begun.elapsed() < ENDS {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    std::thread::scope(|s| {
        for b in all {
            s.spawn(move || end(state, b));
        }
    });
}

fn end(state: &ApiState, b: Beside) {
    b.host.close();
    if b.app.try_lock().is_err() {
        // a reload holds it until its processes are gone
        let _ = state.supervisor.stop_members(&b.group);
    }
    if let Ok(app) = Arc::try_unwrap(b.app) {
        app.into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .stop();
    }
    state.supervisor.stop_group(&b.group);
}

/// A saved change, or a reload somebody asked for, has reached the run's own device.
pub(crate) fn reload(state: &ApiState, kind: ReloadKind) {
    let turn = {
        let now = lock(&state.together.now);
        if now.beside.is_empty() {
            return;
        }
        now.turn
    };
    {
        let mut due = lock(&state.together.due);
        let more = due.is_none_or(|d| rank(d) < rank(kind));
        if more {
            *due = Some(kind);
        }
    }
    let Some(state) = state.self_ref.get().and_then(std::sync::Weak::upgrade) else {
        return;
    };
    std::thread::spawn(move || {
        let t = &state.together;
        let _one = lock(&t.work);
        let Some(kind) = lock(&t.due).take() else {
            return; // an earlier one took it along
        };
        let all = {
            let now = lock(&t.now);
            if now.turn != turn {
                return;
            }
            now.beside.clone()
        };
        for b in all.into_iter().filter(|b| !b.away) {
            let sink = sink(&state, &b.name);
            let done = lock(&b.app).reload(kind, &sink);
            if let Err(e) = done {
                if lock(&t.now).turn == turn {
                    tell(&state, &format!("{}: {e}", b.name));
                }
            }
        }
    });
}

fn rank(kind: ReloadKind) -> u8 {
    match kind {
        ReloadKind::Hot => 0,
        ReloadKind::Restart => 1,
        ReloadKind::Full => 2,
    }
}

/// A build of the run's own device writes the files that the others are opened with.
pub(crate) fn while_building(state: &ApiState) -> MutexGuard<'_, ()> {
    lock(&state.together.work)
}

/// One look at who is here: closes, brings back, opens.
fn look(state: &ApiState, turn: u64, info: &RunInfo, ctx: &AdapterContext) {
    let here = others(state, &info.serial);
    let on = state.wifi.get().is_some_and(|w| w.together());
    let mut over = Vec::new();
    let mut back = Vec::new();
    {
        let mut now = lock(&state.together.now);
        if now.turn != turn {
            return;
        }
        let mut out = Vec::new();
        now.beside.retain_mut(|b| {
            if b.host.is_done() {
                // closed there by a person, who does not want it there again
                out.push(b.pair.clone());
            }
            if !on || b.host.is_done() {
                over.push(b.clone());
                return false;
            }
            let there = here.iter().any(|p| p.id == b.pair);
            if there && b.away {
                back.push(b.clone());
            }
            b.away = !there;
            true
        });
        for pair in out {
            now.out.insert(pair, TRIES);
        }
    }
    for b in over {
        end(state, b);
    }
    for b in back {
        let _one = lock(&state.together.work);
        let sink = sink(state, &b.name);
        let done = lock(&b.app).device_back(&sink);
        if let Err(e) = done {
            tell(state, &format!("{} is back, but: {e}", b.name));
        }
    }
    if !on {
        return;
    }
    for p in here {
        let wanted = {
            let now = lock(&state.together.now);
            now.turn == turn
                && !now.beside.iter().any(|b| b.pair == p.id)
                && now.out.get(&p.id).is_none_or(|n| *n < TRIES)
        };
        if wanted {
            open(state, turn, info, ctx, &p);
        }
    }
}

/// The paired devices that are here, without the run's own. That one can be here twice, over its
/// cable and the network: Mate says so, or for an older Mate its model.
fn others(state: &ApiState, main: &str) -> Vec<tumr_mate::wifi::PhoneView> {
    let Some(w) = state.wifi.get() else {
        return Vec::new();
    };
    let mut all = w.phones();
    if let Some(pair) = crate::wifi_api::pairing_of(state, main) {
        all.retain(|p| p.id != pair);
    } else {
        let model = tumr_device::adb::shell(state.adb_port, main, "getprop ro.product.model");
        let model = model.unwrap_or_default().trim().to_string();
        all.retain(|p| model.is_empty() || p.model != model);
    }
    all.retain(|p| p.connected && p.serial != main);
    all
}

fn open(
    state: &ApiState,
    turn: u64,
    info: &RunInfo,
    ctx: &AdapterContext,
    p: &tumr_mate::wifi::PhoneView,
) {
    // asked first: a reload holds the app and then waits for `work`
    let shared = {
        let app = lock(&state.run_app);
        app.as_ref().and_then(|a| a.shared())
    };
    let _one = lock(&state.together.work);
    let group = format!("beside:{}:{}", turn, p.id);
    {
        let mut now = lock(&state.together.now);
        if now.turn != turn {
            return;
        }
        now.opening = Some(group.clone());
    }
    let opened = opened(state, info, ctx, p, &group, shared);
    let mut now = lock(&state.together.now);
    let late = now.turn != turn;
    match opened {
        Ok(b) if !late => {
            now.beside.push(b);
            now.opening = None;
            drop(now);
            tell(state, &format!("open on {} too", p.name));
        }
        Ok(b) => {
            drop(now);
            end(state, b);
            lock(&state.together.now).opening = None;
        }
        Err((e, again)) => {
            // MATE-168: nothing is wrong: it opens once a person has tapped Mate's notification
            let behind = e.contains(tumr_mate::wifi::BEHIND);
            let first = !behind || now.asked.insert(p.id.clone());
            if !late && !behind {
                let n = now.out.entry(p.id.clone()).or_default();
                *n = if again { *n + 1 } else { TRIES };
            }
            now.opening = None;
            drop(now);
            state.supervisor.stop_group(&group);
            if !late && first {
                tell(state, &format!("not open on {}: {e}", p.name));
            }
        }
    }
}

/// The project on that device, or why not and whether to try it again.
fn opened(
    state: &ApiState,
    info: &RunInfo,
    ctx: &AdapterContext,
    p: &tumr_mate::wifi::PhoneView,
    group: &str,
    shared: Option<Shared>,
) -> Result<Beside, (String, bool)> {
    let folder = Path::new(&info.project);
    // its limits were accepted for the run
    let host = match crate::mate_api::place(state, folder, &p.serial, true) {
        Ok(crate::mate_api::Place::Here(h, _)) => h.beside(&p.name),
        Ok(crate::mate_api::Place::Choice(why)) => {
            let m = why["message"].as_str().unwrap_or_default().to_string();
            return Err((m, false));
        }
        Err(e) => return Err((e.message, true)),
    };
    let mut ctx = ctx.clone();
    ctx.device.serial.clone_from(&p.serial);
    ctx.group = group.to_string();
    let sink = sink(state, &p.name);
    let app = if let Some(shared) = shared {
        let mut app = Served {
            ctx,
            host: host.clone(),
            shared,
        };
        app.open(&sink)
            .map(|()| Box::new(app) as Box<dyn RunningApp>)
    } else {
        let adapter = crate::run_api::adapters()
            .into_iter()
            .find(|a| a.id() == info.adapter)
            .ok_or_else(|| ("this project has no preview".to_string(), false))?;
        adapter.preview(&ctx, Arc::new(host.clone()), sink)
    };
    match app {
        Ok(app) => Ok(Beside {
            pair: p.id.clone(),
            name: p.name.clone(),
            group: group.to_string(),
            host,
            app: Arc::new(Mutex::new(app)),
            away: false,
        }),
        Err(e) => {
            host.close();
            Err((e.to_string(), true))
        }
    }
}

/// A project whose dev server runs already, on one more device.
#[derive(Debug)]
struct Served {
    ctx: AdapterContext,
    host: MateHost,
    shared: Shared,
}

impl Served {
    fn link(&self, remove: bool) -> Result<(), AdapterError> {
        let port = format!("tcp:{}", self.shared.port);
        let d = &self.ctx.device;
        let mut c = std::process::Command::new(&d.adb.adb_exe);
        c.args(["-P", &d.adb.port.to_string(), "-s", &d.serial, "reverse"]);
        if remove {
            c.args(["--remove", &port]);
        } else {
            c.args([&port, &port]);
        }
        let out = c.envs(&d.adb.env).stdin(std::process::Stdio::null());
        let out = out
            .output()
            .map_err(|e| AdapterError::Failed(format!("adb: {e}")))?;
        if out.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(AdapterError::Failed(said.replace(&d.serial, "the device")))
    }

    fn open(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.link(false)?;
        self.host.open(&self.shared.project, sink)?;
        self.host.wait_shown(SHOWN);
        Ok(())
    }
}

impl RunningApp for Served {
    fn package(&self) -> &str {
        self.host.package()
    }

    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.link(false)?;
        if !self.host.still_open() {
            return self.open(sink);
        }
        if self.shared.returns {
            return Ok(());
        }
        self.host.reload()
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let begun = Instant::now();
        if !self.host.is_open() {
            // it crashed there; the saved change may have repaired it
            self.open(sink)?;
        } else if kind != ReloadKind::Hot || !self.shared.refreshes {
            self.host.reload()?;
        }
        Ok(begun.elapsed())
    }

    fn is_alive(&mut self) -> bool {
        self.host.is_open()
    }

    fn stop(self: Box<Self>) {
        self.host.close();
        let _ = self.link(true);
    }
}

/// Only what this device alone can tell: the run's own steps are the first device's.
fn sink(state: &ApiState, name: &str) -> Sink {
    let (all, name) = (crate::run_api::events_sink(state), name.to_string());
    Arc::new(move |e| match e {
        Event::Log { line } => all(Event::Log {
            line: format!("{name}: {line}"),
        }),
        Event::Problem(p) => all(Event::Problem(p)),
        _ => {}
    })
}

fn tell(state: &ApiState, text: &str) {
    lock(&state.diag).log("tumr", 'I', Some("mate".into()), None, text);
}
