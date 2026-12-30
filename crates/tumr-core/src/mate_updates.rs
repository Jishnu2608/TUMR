//! MATE-171: a new TUMR Mate is told to the people who have it on their devices. A TUMR knows the
//! release it was built with; one that comes later stands in a small file at a fixed address
//! ([`MateRelease::FEED`]), which is read a few times a day, and never while update checks are off.
//! Nothing is installed from here: that is `mate.install`, after a person's yes.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;
use tumr_api::methods::AppParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_installer::self_update::version_key;
use tumr_resolver::pack::MateRelease;

use crate::api_server::{ok, ApiState};

const LOOK_AGAIN: Duration = Duration::from_secs(8 * 60 * 60);

fn file(state: &ApiState) -> PathBuf {
    state.data_root.join("cache").join("mate-release.json")
}

/// The announced release, when it is newer than the one this TUMR was built with.
pub(crate) fn announced(state: &ApiState, bundled: Option<&MateRelease>) -> Option<MateRelease> {
    let text = std::fs::read_to_string(file(state)).ok()?;
    let r: MateRelease = serde_json::from_str(&text).ok()?;
    let newer = bundled.is_none_or(|b| version_key(&r.version) > version_key(&b.version));
    (newer && version_key(&r.version).is_some() && r.is_ours()).then_some(r)
}

/// Where to read it; `None`: the person has switched update checks off, or has a channel of their own.
fn feed(state: &ApiState) -> Option<String> {
    let config = tumr_storage::config::Config::load_in(&state.data_root).ok()?;
    let usual =
        config.update.manifest().as_deref() == Some(tumr_storage::config::DEFAULT_MANIFEST_URL);
    if !usual {
        return None;
    }
    // tests: a server on this PC and nothing else
    let test = std::env::var("TUMR_MATE_TEST_FEED").ok();
    let test = test.filter(|t| t.starts_with("http://127.0.0.1:"));
    Some(test.unwrap_or_else(|| MateRelease::FEED.into()))
}

/// Reads the address again when the last time is long ago; the answer waits for nothing.
fn look(state: &ApiState) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|t| t.elapsed() < LOOK_AGAIN) {
            return;
        }
        *last = Some(Instant::now());
    }
    let (Some(url), to) = (feed(state), file(state)) else {
        return;
    };
    std::thread::spawn(move || {
        let text = tumr_installer::self_update::policy_for(&url)
            .and_then(tumr_installer::http::Http::new)
            .and_then(|h| h.get_text(&url, 16 * 1024));
        match text {
            Ok(t) if serde_json::from_str::<MateRelease>(&t).is_ok_and(|r| r.is_ours()) => {
                let folder = to.parent().map(std::fs::create_dir_all);
                if folder.is_some_and(|f| f.is_ok()) {
                    let _ = std::fs::write(&to, t);
                }
            }
            Ok(_) => tracing::warn!("the announced TUMR Mate release is not usable"),
            // before the first release, or without a network
            Err(e) => tracing::info!(error = %e, "no news about TUMR Mate"),
        }
    });
}

/// `mate.updates`.
pub fn updates(state: &ApiState, id: Id) -> Response {
    look(state);
    let Some(r) = crate::mate_api::release(state).map(|r| r.release) else {
        return ok(id, &json!({ "version": null, "devices": [] }));
    };
    let old = |v: &str| version_key(v).is_some_and(|v| Some(v) < version_key(&r.version));
    let mut devices = Vec::new();
    let paired = state.wifi.get().map(|w| w.phones()).unwrap_or_default();
    for p in paired.iter().filter(|p| old(&p.mate)) {
        devices.push(
            json!({ "id": crate::device_api::id_of(state, &p.serial), "name": p.name,
            "installed": p.mate, "here": p.connected }),
        );
    }
    let adb = state.adb.lock().unwrap_or_else(PoisonError::into_inner);
    let now = adb.as_ref().map(|t| t.snapshot().devices);
    drop(adb);
    for d in now
        .into_iter()
        .flatten()
        .filter(tumr_device::adb::Device::is_ready)
    {
        if crate::wifi_api::pairing_of(state, &d.serial).is_some() {
            continue; // above
        }
        // a paired one on the cable whose Mate does not run now, and so cannot say who it is
        let same = |p: &&tumr_mate::wifi::PhoneView| Some(p.model.as_str()) == d.model.as_deref();
        if !d.is_emulator() && paired.iter().any(|p| same(&p)) {
            continue;
        }
        let mate = crate::mate_api::MATE;
        let has = tumr_device::app::package_info(state.adb_port, &d.serial, mate);
        let Some(v) = has.and_then(|i| i.version_name).filter(|v| old(v)) else {
            continue;
        };
        let name = if d.is_emulator() {
            "the emulator".to_string()
        } else {
            d.model.clone().unwrap_or_else(|| "your phone".into())
        };
        devices.push(
            json!({ "id": crate::device_api::id_of(state, &d.serial), "name": name,
            "installed": v, "here": true }),
        );
    }
    let version = (!devices.is_empty()).then_some(&r.version);
    ok(
        id,
        &json!({ "version": version, "bytes": r.bytes, "devices": devices }),
    )
}

/// `mate.remove`: over a cable and on the emulator at once; without a cable Android asks on the phone.
pub fn remove(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let invalid = |m: &str| RpcError::new(codes::INVALID_PARAMS, m);
    let failed = |m: String| RpcError::new(codes::UNAVAILABLE, m);
    let done = (|| {
        if !p.confirm {
            return Err(invalid(
                "TUMR Mate and what its projects saved go for good: a person has to confirm it",
            ));
        }
        let t = crate::app_api::target(state, p.target.as_deref())?;
        let pair = crate::wifi_api::pairing_of(state, &t.serial);
        if crate::wifi_api::over_wifi(state, &t.serial) {
            let link = tumr_mate::link::Link {
                adb_port: state.adb_port,
                serial: t.serial.clone(),
                package: crate::mate_api::MATE.into(),
            };
            crate::mate_api::bring_to_front(link.adb_port, &link.serial, &link.package)
                .map_err(failed)?;
            link.leave().map_err(|e| failed(e.to_string()))?;
            if let Some(pair) = pair {
                gone_later(state, pair);
            }
            return Ok(json!({ "asked": true }));
        }
        // a project in it would only look like a crash
        let runs = state
            .run_info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|r| r.serial == t.serial && r.package == crate::mate_api::MATE);
        if runs {
            crate::run_api::stop_run(state);
        }
        tumr_device::app::uninstall(state.adb_port, &t.serial, crate::mate_api::MATE)
            .map_err(failed)?;
        tracing::info!("TUMR Mate uninstalled");
        if let (Some(w), Some(pair)) = (state.wifi.get(), pair) {
            let _ = w.forget(&pair);
        }
        Ok(json!({ "asked": false }))
    })();
    match done {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// The person said yes on the phone: Mate goes at that moment and does not come back. Then its
/// pairing is of no use to anybody. With a no Mate stays connected.
fn gone_later(state: &ApiState, pair: String) {
    let Some(w) = state.wifi.get().cloned() else {
        return;
    };
    let here = move |w: &tumr_mate::wifi::Wifi, pair: &str| {
        w.phones().iter().any(|p| p.id == pair && p.connected)
    };
    std::thread::spawn(move || {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(500));
            if here(&w, &pair) {
                continue;
            }
            std::thread::sleep(Duration::from_secs(12));
            if !here(&w, &pair) {
                tracing::info!("TUMR Mate was uninstalled on the phone; its pairing ends");
                let _ = w.forget(&pair);
            }
            return;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mates_own_releases_count() {
        let mut r = MateRelease {
            version: "0.2.0".into(),
            url: format!("{}0.2.0/tumr-mate-0.2.0.apk", MateRelease::PLACE),
            sha256: "ab".repeat(32),
            bytes: 1,
            emulator: None,
            source: None,
        };
        assert!(r.is_ours());
        r.url = format!("{}/../../../x/y.apk", MateRelease::PLACE);
        assert!(!r.is_ours());
        r.url = "https://example.org/tumr-mate-0.2.0.apk".into();
        assert!(!r.is_ours());
    }
}
