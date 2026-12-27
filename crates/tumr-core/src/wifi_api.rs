//! TMW-10, MATE-101: paired phones over Wi-Fi, as `mate.wifi` and `mate.pair`. The link itself is
//! `tumr_mate::wifi`; here are its place in the home folder, TUMR's adb server and this PC's
//! addresses.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use serde_json::json;
use tumr_api::methods::MateWifiParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::wifi::{Home, Wifi};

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

    /// Only while TUMR's adb server runs: a phone in the room does not keep it awake.
    fn attach(&self, port: u16) {
        let runs = self
            .state
            .upgrade()
            .is_some_and(|s| s.adb.try_lock().is_ok_and(|t| t.is_some()));
        if runs {
            // adb answers only once the device has, and who asks here is the device
            let adb = self.adb_port;
            std::thread::spawn(move || ask(adb, "connect", port));
        }
    }

    fn detach(&self, port: u16) {
        ask(self.adb_port, "disconnect", port);
    }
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
                let made = ["vEthernet", "VirtualBox", "VMware", "WSL", "Docker"]
                    .iter()
                    .any(|n| i.name.contains(n));
                Some((made, ip.to_string()))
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
    let mut v = w.state();
    // its name for `--device`, when TUMR's adb server knows it
    let ids = state
        .device_registry
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    for (view, p) in v["phones"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .zip(w.phones())
    {
        view["device"] = json!(ids.as_ref().map(|r| r.id_of(&p.serial)));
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
