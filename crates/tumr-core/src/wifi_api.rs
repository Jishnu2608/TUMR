//! TMW-10, MATE-101: paired phones over Wi-Fi, as `mate.wifi` and `mate.pair`. The link itself is
//! `tumr_mate::wifi`; here are its place in the home folder, TUMR's adb server and this PC's
//! addresses.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde_json::json;
use tumr_api::methods::MateWifiParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::wifi::{
    call::{self, Way},
    Home, Wifi,
};

use crate::api_server::{internal, ok, ApiState};

/// Readable by this user only: the certificate's key is in it.
const FILE: &str = "mate-wifi.json";

struct Here {
    file: PathBuf,
    adb_port: u16,
    state: Weak<ApiState>,
}

impl Home for Here {
    fn save(&self, text: &str) -> io::Result<()> {
        crate::auth::write_secret(&self.file, text.as_bytes())
    }

    /// MATE-160: with TUMR's adb server, which starts for it: a tap in Mate's list is heard only
    /// through it, and Mate shows this PC as connected.
    fn attach(&self, port: u16) {
        let (state, adb) = (self.state.clone(), self.adb_port);
        // adb answers only once the device has, and who asks here is the device
        std::thread::spawn(move || {
            let Some(state) = state.upgrade() else { return };
            if let Err(e) = crate::device_api::ensure_tracker(&state) {
                tracing::warn!(error = %e.message, "a phone is here over Wi-Fi, but adb did not start");
                return;
            }
            ask(adb, "connect", port);
        });
    }

    fn detach(&self, port: u16) {
        ask(self.adb_port, "disconnect", port);
    }

    fn ways(&self) -> Vec<Way> {
        ways()
    }
}

/// MATE-158: into each network of this PC, to all in it, and to its gateway by name: on a phone's
/// hotspot and over USB tethering that is the phone.
fn ways() -> Vec<Way> {
    let gateways = tumr_platform::system::gateways();
    let mut all = Vec::new();
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        let if_addrs::IfAddr::V4(a) = &i.addr else {
            continue;
        };
        if a.ip.is_loopback() || a.ip.is_link_local() || made_up(&i.name) {
            continue;
        }
        let mask = u32::from(a.netmask);
        let here = |g: &std::net::Ipv4Addr| u32::from(*g) & mask == u32::from(a.ip) & mask;
        let to = a.broadcast.into_iter();
        for to in to.chain(gateways.iter().copied().filter(here)) {
            all.push((a.ip, std::net::SocketAddrV4::new(to, call::PORT)));
        }
    }
    // an emulator is in no network of this PC: its tests name their own way
    if let Some(to) = std::env::var("TUMR_WIFI_CALL")
        .ok()
        .and_then(|t| t.parse().ok())
    {
        all.push((std::net::Ipv4Addr::LOCALHOST, to));
    }
    all
}

/// Networks between this PC and its own virtual machines.
fn made_up(name: &str) -> bool {
    ["vEthernet", "VirtualBox", "VMware", "WSL", "Docker"]
        .iter()
        .any(|n| name.contains(n))
}

fn ask(adb_port: u16, what: &str, port: u16) {
    if let Ok(mut c) = tumr_device::adb::Connection::open(adb_port, Duration::from_secs(5)) {
        let _ = c
            .request(&format!("host:{what}:127.0.0.1:{port}"))
            .and_then(|()| c.read_payload());
    }
}

fn get(state: &ApiState) -> Arc<Wifi> {
    state
        .wifi
        .get_or_init(|| {
            let file = state.data_root.join(FILE);
            let saved = std::fs::read_to_string(&file).ok();
            let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
            let home = Here {
                file,
                adb_port: state.adb_port,
                state: state.self_ref.get().cloned().unwrap_or_default(),
            };
            Wifi::new(Box::new(home), &name, saved.as_deref())
        })
        .clone()
}

/// At the start of TUMR: phones that were paired may call.
pub(crate) fn start(state: &ApiState) {
    if state.data_root.join(FILE).is_file() {
        get(state);
    }
}

/// TUMR's adb server has just started: the phones that are here become its devices.
pub(crate) fn attach_all(state: &ApiState) {
    let Some(w) = state.wifi.get() else { return };
    for p in w.phones().into_iter().filter(|p| p.connected) {
        if let Some(port) = p.serial.rsplit(':').next().and_then(|p| p.parse().ok()) {
            ask(state.adb_port, "connect", port);
        }
    }
}

/// MATE-166: where a project for TUMR Mate goes when nobody names a device: the first one in the
/// owner's order that is here. Told to the person's own tools only (`mate.wifi` is admin): an agent
/// never gets a phone by itself.
fn first_here(state: &ApiState) -> Option<String> {
    let phones = state.wifi.get()?.phones();
    let p = phones.iter().find(|p| p.connected)?;
    Some(crate::device_api::id_of(state, &p.serial))
}

/// MATE-168: the pairing of a phone on the cable, told by its Mate; `None` while nobody can say.
/// Mate answers only while it runs, so what it said is kept.
pub(crate) fn pairing_of(state: &ApiState, serial: &str) -> Option<String> {
    type Said = std::collections::BTreeMap<String, (std::time::Instant, String)>;
    static SAID: std::sync::Mutex<Said> = std::sync::Mutex::new(Said::new());
    let phones = state.wifi.get()?.phones();
    if let Some(p) = phones.iter().find(|p| p.serial == serial) {
        return Some(p.id.clone());
    }
    let lock = || {
        SAID.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let known = lock().get(serial).cloned();
    let mark = match known {
        Some((at, m)) if !m.is_empty() || at.elapsed() < Duration::from_secs(10) => m,
        _ => {
            let link = tumr_mate::link::Link {
                adb_port: state.adb_port,
                serial: serial.to_string(),
                package: crate::mate_api::MATE.into(),
            };
            let m = link.who().unwrap_or_default();
            lock().insert(serial.into(), (std::time::Instant::now(), m.clone()));
            m
        }
    };
    let of = |p: &&tumr_mate::wifi::PhoneView| !mark.is_empty() && p.device == mark;
    phones.iter().find(of).map(|p| p.id.clone())
}

/// Whether a paired phone is connected now.
pub(crate) fn any_here(state: &ApiState) -> bool {
    let wifi = state.wifi.get();
    wifi.is_some_and(|w| w.phones().iter().any(|p| p.connected))
}

/// Whether the device is a phone over Wi-Fi, reached through TUMR Mate.
pub(crate) fn over_wifi(state: &ApiState, serial: &str) -> bool {
    state
        .wifi
        .get()
        .is_some_and(|w| w.phones().iter().any(|p| p.serial == serial))
}

/// The addresses of this PC in its networks, those of virtual machines last.
fn hosts() -> Vec<String> {
    let mut all: Vec<(bool, String)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => {
                Some((made_up(&i.name), ip.to_string()))
            }
            _ => None,
        })
        .collect();
    all.sort_by_key(|a| a.0);
    all.dedup();
    all.into_iter().map(|a| a.1).take(4).collect()
}

/// `mate.wifi`.
pub fn wifi(state: &ApiState, id: Id, p: &MateWifiParams) -> Response {
    let w = get(state);
    if p.hide_code {
        w.withdraw();
    }
    if let Some(on) = p.on {
        if let Err(e) = w.set_on(on) {
            return unavailable(id, &e);
        }
    }
    if let Some(phone) = &p.forget {
        match w.forget(phone) {
            Ok(true) => tracing::info!("a phone's pairing ended"),
            Ok(false) => {
                let m = "no such phone; `tumr mate pair --list` shows them";
                return Response::err(Some(id), RpcError::new(codes::INVALID_PARAMS, m));
            }
            Err(e) => return internal(id, &e),
        }
    }
    if let Some(ids) = &p.order {
        if let Err(e) = w.arrange(ids) {
            return internal(id, &e);
        }
    }
    if let Some((phone, name)) = &p.rename {
        match w.rename(phone, name) {
            Ok(true) => {}
            Ok(false) => {
                let m = "a device needs a name, and it must be a paired one";
                return Response::err(Some(id), RpcError::new(codes::INVALID_PARAMS, m));
            }
            Err(e) => return internal(id, &e),
        }
    }
    if let Some(together) = p.together {
        if let Err(e) = w.set_together(together) {
            return internal(id, &e);
        }
    }
    let beside = crate::together::open_on(state);
    let mut v = w.state();
    v["first"] = json!(first_here(state));
    v["blocked"] = json!(tumr_platform::firewall::keeps_phones_out_now());
    // its name for `--device`
    for (view, p) in v["phones"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .zip(w.phones())
    {
        view["device"] = json!(crate::device_api::id_of(state, &p.serial));
        // MATE-167: the running project is open there too
        view["beside"] = json!(beside.contains(&p.id));
    }
    ok(id, &v)
}

/// `mate.pair`.
pub fn pair(state: &ApiState, id: Id) -> Response {
    // its phones show in the device lists from the first moment
    if let Err(e) = crate::device_api::ensure_tracker(state) {
        tracing::warn!(error = %e.message, "adb for a paired phone");
    }
    let page = std::env::var("TUMR_PAIR_PAGE").ok(); // tests, and before the website has it
    match get(state).offer(&hosts(), page.as_deref()) {
        Ok(o) => {
            tracing::info!("a code to connect a phone is shown");
            let code = tumr_mate::qr::Qr::new(&o.url);
            let mut v = json!(o);
            v["rows"] = json!(code.as_ref().map(tumr_mate::qr::Qr::rows));
            v["terminal"] = json!(code.as_ref().map(tumr_mate::qr::Qr::terminal));
            ok(id, &v)
        }
        Err(e) => unavailable(id, &e),
    }
}

fn unavailable(id: Id, e: &io::Error) -> Response {
    let m = format!("TUMR cannot listen for a phone: {e}");
    Response::err(Some(id), RpcError::new(codes::UNAVAILABLE, m))
}
