//! TMW-01: `mate.status`: which TUMR Mate apps are on the device, the engines they carry, and the
//! debug key TUMR signs builds with. Reads only: it starts no device, no app and installs nothing.
//! TMW-02: `mate.check`: what of a project will not work in Preview (`tumr_mate::check`).
//! AP-04: `mate.install`: puts Mate on the device, after a person said yes.
//! TB-13: `mate.send`: hands a project to Mate through the link (`tumr_mate::link`).
//!
//! The engine versions come from `assets/native-modules.json` inside Mate's APK. Mate's build
//! writes that list, and reading it needs neither a running Mate nor the phone's screen.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{json, Value};
use tumr_api::methods::{MateCheckParams, MateInstallParams, MateSendParams, MateStatusParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::check::{best, Answer, Contents, Dart, Reason, Report, Route};
use tumr_mate::link::{Link, LinkError, Project};

use crate::api_server::{ok, ApiState};

/// The newest standard Mate's package id; a custom Mate's id continues it (`.custom`).
pub(crate) const MATE: &str = "com.tumr.mate";
/// Preview needs Android 11; older phones run projects as their own app.
const MIN_PREVIEW_API: u32 = 30;
/// How long Mate may take to start; longest after a fresh install (MATE-085).
pub(crate) const READY: std::time::Duration = std::time::Duration::from_secs(20);
/// Engines named in the status, as they are called in `native-modules.json`.
const ENGINES: &[&str] = &["react-native", "expo", "flutter"];

/// `mate.status`. Without a usable device, `device` is null and `device_note` says why.
pub fn status(state: &ApiState, id: Id, p: &MateStatusParams) -> Response {
    let debug_key = debug_key(&state.toolchains);
    let t = match crate::app_api::target(state, p.target.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            return ok(
                id,
                &json!({ "device": null, "device_note": e.message, "mates": [], "debug_key_sha256": debug_key }),
            )
        }
    };
    let port = state.adb_port;
    let sh = |cmd: &str| tumr_device::adb::shell(port, &t.serial, cmd);
    let listed = match sh(&format!("pm list packages {MATE}")) {
        Ok(out) => out,
        // an unanswered question is not "Mate is not installed"
        Err(e) => {
            let note = format!("{} did not answer: {e}", t.shown);
            return ok(
                id,
                &json!({ "device": null, "device_note": note, "mates": [], "debug_key_sha256": debug_key }),
            );
        }
    };
    let api: Option<u32> = sh("getprop ro.build.version.sdk")
        .ok()
        .and_then(|s| s.trim().parse().ok());
    let mates: Vec<Value> = mate_packages(&listed)
        .iter()
        .map(|package| {
            let info = tumr_device::app::package_info(port, &t.serial, package);
            let modules = sh(&module_list(package)).unwrap_or_default();
            let older = engines(&sh(&older_list(package)).unwrap_or_default());
            json!({
                "package": package, "kind": kind(package), "engines": engines(&modules),
                // MATE-139: the second React Native and Expo inside the same Mate
                "older": (!older.is_empty()).then_some(older),
                "version": info.as_ref().and_then(|i| i.version_name.clone()),
                "version_code": info.as_ref().and_then(|i| i.version_code),
                "running": tumr_device::app::pid(port, &t.serial, package).is_some(),
            })
        })
        .collect();
    ok(
        id,
        &json!({
            "device": t.shown, "api": api,
            "preview_supported": api.map(|a| a >= MIN_PREVIEW_API),
            "mates": mates, "debug_key_sha256": debug_key,
            // the folder that is open in Mate, if TUMR opened it
            "open": state.run_info.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()
                .filter(|i| i.route == crate::run_api::Route::Preview && i.serial == t.serial)
                .map(|i| i.project.clone()),
        }),
    )
}

/// `mate.check`: what will not work in Preview. A device is not needed.
pub fn check(state: &ApiState, id: Id, p: &MateCheckParams) -> Response {
    match check_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

pub(crate) fn check_inner(state: &ApiState, p: &MateCheckParams) -> Result<Value, RpcError> {
    let path = crate::run_api::normalise(&p.path);
    let folder = Path::new(&path);
    if !folder.is_dir() {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("{path} is not a folder"),
        ));
    }
    let device = match crate::app_api::target(state, p.target.as_deref()) {
        Ok(t) => Some(t),
        // a device or a Mate asked for by name has to be there
        Err(e) if p.target.is_some() || p.package.is_some() => return Err(e),
        Err(_) => None,
    };
    let sh = |cmd: &str| {
        let serial = &device.as_ref()?.serial;
        tumr_device::adb::shell(state.adb_port, serial, cmd).ok()
    };
    let mates = sh(&format!("pm list packages {MATE}")).map(|l| mate_packages(&l));
    let mates = mates.unwrap_or_default();
    let candidates = match &p.package {
        Some(w) if mates.contains(w) => vec![w.clone()],
        Some(w) => {
            let e = format!("{w} is not on the device");
            return Err(RpcError::new(codes::UNAVAILABLE, e));
        }
        None => standards(mates.into_iter()),
    };
    let api = sh("getprop ro.build.version.sdk").and_then(|s| s.trim().parse().ok());
    let caches = dart(state, folder);
    let installed = with_contents(&sh, candidates);
    let (standard, mate, r) = choose(folder, Contents::standards(), api, &caches);
    let (package, mate, r, better) = if installed.is_empty() {
        (None, mate, r, Some(standard))
    } else {
        let (here, contents, report) = choose(folder, installed, api, &caches);
        let other = report.other_engine() && !r.other_engine();
        (Some(here), contents, report, other.then_some(standard))
    };
    // AP-31: TUMR can build a Mate with the project's own React Native
    let own = r.answer == Answer::FullOnly
        && r.other_engine()
        && better.is_none()
        && r.reasons
            .iter()
            .all(|x| x.route != Route::Full || x.feature == "engine-version")
        && crate::mate_build::own_engines(folder);
    let answer = if own { Answer::CustomMate } else { r.answer };
    Ok(json!({
        "project": path, "kind": r.kind, "answer": answer, "opens": answer.opens(),
        "reasons": r.reasons, "device": device.map(|d| d.shown),
        "mate": {
            // null: compared with the standard Mate of this TUMR, not with an installed one
            "package": package,
            "react-native": mate.react_native, "flutter": mate.flutter,
            "expo": mate.modules.get("expo"),
        },
        // the standard Mate opens this project, the one on the device is too old for it
        "needs_mate": better,
    }))
}

/// TMW-03: where a folder can open, or why not.
pub(crate) enum Place {
    /// With what will not work there, which a person has accepted.
    Here(crate::mate_host::MateHost, Vec<Reason>),
    /// A person has to choose: no Mate, a project that needs its own app, or limits to accept.
    Choice(Value),
}

/// The Mate on the run's device for this folder. `limits`: open it also when parts of it will not
/// work there.
pub(crate) fn place(
    state: &ApiState,
    folder: &Path,
    serial: &str,
    limits: bool,
) -> Result<Place, RpcError> {
    let shown = crate::device_api::display_name(state, serial);
    let asked = |cmd: &str| tumr_device::adb::shell(state.adb_port, serial, cmd);
    let sh = |cmd: &str| asked(cmd).ok();
    let api: Option<u32> = sh("getprop ro.build.version.sdk").and_then(|s| s.trim().parse().ok());
    let choice = |reason: &str, message: String, report: Option<&Report>| {
        Place::Choice(json!({
            "reason": reason, "message": message,
            "answer": report.map(|r| r.answer), "reasons": report.map(|r| &r.reasons),
            "lost": 0,
        }))
    };
    if let Some(a) = api.filter(|a| *a < MIN_PREVIEW_API) {
        let m = format!("TUMR Mate needs Android 11 or newer; {shown} has API {a}");
        return Ok(choice("android", m, None));
    }
    let listed = asked(&format!("pm list packages {MATE}")).map_err(|e| {
        let m = format!("{shown} did not answer: {e}");
        RpcError::new(codes::UNAVAILABLE, m)
    })?;
    let mut custom = mate_packages(&listed);
    custom.retain(|m| kind(m) == "custom");
    let mut installed = with_contents(&sh, standards(mate_packages(&listed).into_iter()));
    if installed.is_empty() {
        installed = with_contents(&sh, std::mem::take(&mut custom));
    }
    if installed.is_empty() {
        // MATE-066: it was there: a wiped device, or a person removed it
        let there = mate_packages(&listed);
        let lost = crate::mate_full::lost(state, serial, &there);
        let m = if lost == 0 {
            format!("TUMR Mate is not installed on {shown}")
        } else {
            format!("TUMR Mate was on {shown} and is not there any more. The project on this PC is unchanged; what it had saved in TUMR Mate is gone")
        };
        let Place::Choice(mut c) = choice("no-mate", m, None) else {
            unreachable!("a choice");
        };
        c["lost"] = lost.into();
        return Ok(Place::Choice(c));
    }
    let caches = dart(state, folder);
    let (mut package, mut mate, mut report) = choose(folder, installed, api, &caches);
    // TMW-05: a custom Mate only for what the standard ones cannot open
    if !report.answer.opens() && !custom.is_empty() {
        let own = with_contents(&sh, custom);
        if !own.is_empty() {
            let (p, c, r) = choose(folder, own, api, &caches);
            if r.answer.opens() {
                (package, mate, report) = (p, c, r);
            }
        }
    }
    if !report.answer.opens() {
        if let Some(c) = flutter_offer(state, folder, (&package, &mate), api, &caches, &report) {
            return Ok(Place::Choice(c));
        }
        let m = if report.other_engine() {
            let (_, _, better) = choose(folder, Contents::standards(), api, &caches);
            if better.other_engine() {
                let m = "TUMR Mate has another version of the project's framework".into();
                // AP-31: TUMR can build one with the project's own
                if crate::mate_build::own_engines(folder) {
                    return Ok(choice("custom-mate", m, Some(&report)));
                }
                m
            } else {
                format!("the TUMR Mate on {shown} is too old for this project: update it with `tumr mate install`, or with \"Update TUMR Mate\" in the TUMR window")
            }
        } else if report.answer == Answer::CustomMate {
            let m = "TUMR Mate does not have all native parts of this project".into();
            return Ok(choice("custom-mate", m, Some(&report)));
        } else if packages_missing(&report) {
            let m = format!(
                "the project's packages are not installed yet: run `{}` in its folder, then open it again",
                install_command(folder)
            );
            return Ok(choice("packages", m, Some(&report)));
        } else {
            "this project does not open in TUMR Mate".into()
        };
        return Ok(choice("not-in-mate", m, Some(&report)));
    }
    let known = crate::mate_full::project(state, &folder.display().to_string()).limits;
    let new = |r: &Reason| !known.split(',').any(|k| k == r.feature);
    if report.answer == Answer::Limited && !limits && report.reasons.iter().any(new) {
        let m = "the project opens in TUMR Mate, but parts of it will not work there".into();
        return Ok(choice("limits", m, Some(&report)));
    }
    let link = Link {
        adb_port: state.adb_port,
        serial: serial.to_string(),
        package,
    };
    let engine = crate::mate_host::engine_of(report.kind);
    let host = crate::mate_host::MateHost::new(state, link, folder, engine, mate.engine);
    Ok(Place::Here(host, report.reasons))
}

/// MATE-144: when only TUMR's own, older Flutter keeps the project out of this Mate: what a
/// person can say yes to.
fn flutter_offer(
    state: &ApiState,
    folder: &Path,
    (package, mate): (&str, &Contents),
    api: Option<u32>,
    caches: &Dart,
    report: &Report,
) -> Option<Value> {
    let old = old_flutter(state, folder)?;
    let with = Dart {
        flutter: Some(mate.flutter.clone()),
        caches: caches.caches.clone(),
    };
    let (_, _, then) = choose(folder, vec![(package.into(), mate.clone())], api, &with);
    if !then.answer.opens() && !packages_missing(&then) {
        return None;
    }
    let new = &mate.flutter;
    Some(json!({
        "reason": "flutter", "flutter": new, "lost": 0,
        "message": format!("TUMR Mate opens Flutter projects built with Flutter {new}, and TUMR has {old} here. TUMR can install {new} beside it (a download of about 1.8 GB)"),
        "answer": report.answer, "reasons": report.reasons,
    }))
}

/// The version of TUMR's own Flutter that builds this project, when it is older than Mate's and
/// the project pins none. A Flutter of the user's comes before TUMR's, so installing another one
/// would change nothing there.
fn old_flutter(state: &ApiState, folder: &Path) -> Option<String> {
    use tumr_resolver::version::Version;
    let params = tumr_api::methods::ProjectPlanParams {
        path: folder.display().to_string(),
        rescan: false,
        framework: None,
        target: None,
        mate_flutter: false,
    };
    let (facts, plan) = crate::api_server::build_plan(state, &params).ok()?;
    if facts.flutter_pinned.is_some() {
        return None;
    }
    let item = plan.items.iter().find(|i| i.component == "flutter")?;
    let tumr_resolver::plan::Action::Reuse { path, version } = &item.action else {
        return None;
    };
    let own = Path::new(path).starts_with(state.toolchains.join("flutter"));
    let mate = Version::parse(tumr_installer::catalog::MATE_FLUTTER)?;
    version
        .clone()
        .filter(|v| own && Version::parse(v).is_some_and(|v| v < mate))
}

/// MATE-129: nothing but the packages stands in the way (a new project has none yet).
fn packages_missing(report: &Report) -> bool {
    report.answer == Answer::NotKnownYet
        && report
            .reasons
            .iter()
            .any(|r| r.feature == "packages-missing")
}

fn install_command(folder: &Path) -> String {
    if folder.join("pubspec.yaml").is_file() {
        return "flutter pub get".into();
    }
    format!(
        "{} install",
        tumr_adapter_react_native::package_manager(folder)
    )
}

/// Asks the device's shell; `None` when it did not answer.
type Shell<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The engines, modules and permissions of an installed Mate: one entry per engine it carries, the
/// newest first (MATE-139).
fn contents(sh: Shell, package: &str) -> Vec<Contents> {
    let (Some(dump), Some(list)) = (
        sh(&format!("dumpsys package {package}")),
        sh(&module_list(package)),
    ) else {
        return Vec::new();
    };
    let allowed: std::collections::BTreeSet<String> =
        tumr_device::permissions::parse_package(&dump)
            .requested
            .into_iter()
            .collect();
    let Some(newest) = Contents::installed(&list, allowed.clone()) else {
        return Vec::new();
    };
    let older = sh(&older_list(package))
        .and_then(|l| Contents::installed(&l, allowed))
        .and_then(|mut c| {
            c.engine = c.modules.get("expo")?.split('.').next()?.to_string();
            Some(c)
        });
    std::iter::once(newest).chain(older).collect()
}

/// Every engine of these Mates, with the package it is in.
fn with_contents(sh: Shell, mates: Vec<String>) -> Vec<(String, Contents)> {
    mates
        .into_iter()
        .flat_map(|m| contents(sh, &m).into_iter().map(move |c| (m.clone(), c)))
        .collect()
}

/// The standard Mate, if it is among `installed` (MATE-139: there is one).
fn standards(installed: impl Iterator<Item = String>) -> Vec<String> {
    installed.filter(|m| kind(m) == "standard").collect()
}

/// The Mate for a project, out of these (at least one).
pub(crate) fn choose(
    folder: &Path,
    mut mates: Vec<(String, Contents)>,
    api: Option<u32>,
    dart: &Dart,
) -> (String, Contents, Report) {
    let contents: Vec<Contents> = mates.iter().map(|m| m.1.clone()).collect();
    let (i, report) = best(folder, &contents, api, dart).expect("at least one Mate");
    let (package, contents) = mates.swap_remove(i);
    (package, contents, report)
}

/// Prints the module list inside an installed Mate's APK.
fn module_list(package: &str) -> String {
    listed_in(package, "native-modules.json")
}

/// The same for the older engine that a standard Mate carries as a pack; empty without one.
fn older_list(package: &str) -> String {
    listed_in(package, "older/native-modules.json")
}

fn listed_in(package: &str, asset: &str) -> String {
    format!(
        "unzip -p \"$(pm path {package} | grep base.apk | cut -d: -f2)\" assets/{asset} 2>/dev/null"
    )
}

/// What the check has to know about Flutter on this PC.
pub(crate) fn dart(state: &ApiState, folder: &Path) -> Dart {
    let flutter = folder
        .join("pubspec.yaml")
        .is_file()
        .then(|| crate::run_api::flutter_of(state, &folder.display().to_string()))
        .flatten();
    Dart {
        caches: pub_caches(&state.toolchains),
        flutter,
    }
}

/// Dart's package folders: TUMR's own, and the one of a Flutter installed by the user.
pub(crate) fn pub_caches(toolchains: &Path) -> Vec<std::path::PathBuf> {
    let own = tumr_env::recipe::IsolationDirs::under(toolchains).pub_cache;
    let var = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from);
    [
        Some(own),
        var("PUB_CACHE"),
        var("LOCALAPPDATA").map(|p| p.join("Pub").join("Cache")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// MATE-082: Mate's release, from the signed Knowledge Pack.
pub(crate) struct Release {
    pub release: tumr_resolver::pack::MateRelease,
    /// A local file server stands in for GitHub (tests, before the first release).
    pub test: bool,
}

/// `TUMR_MATE_TEST_RELEASE` names a JSON file with a release on this PC, as an emulator reaches it
/// (`http://10.0.2.2:<port>/…`); any other address in it is ignored.
pub(crate) fn release(state: &ApiState) -> Option<Release> {
    let bundled = tumr_resolver::pack::Pack::bundled()
        .ok()
        .and_then(|p| p.mate);
    // MATE-171: one that was published after this TUMR was built
    let newer = crate::mate_updates::announced(state, bundled.as_ref());
    if let Some(release) = newer.or(bundled) {
        return Some(Release {
            release,
            test: false,
        });
    }
    let file = std::env::var_os("TUMR_MATE_TEST_RELEASE")?;
    let text = std::fs::read_to_string(file).ok()?;
    let release: tumr_resolver::pack::MateRelease = serde_json::from_str(&text).ok()?;
    release
        .url
        .starts_with("http://10.0.2.2:")
        .then_some(Release {
            release,
            test: true,
        })
}

/// `mate.release`: `url` is null before Mate's first release.
/// `at_hand`: it has a release, or somebody installed it from a file before.
pub fn release_info(state: &ApiState, id: Id) -> Response {
    let Some(r) = release(state) else {
        let file = state.data_root.join("mate-apk.txt").is_file();
        return ok(id, &json!({ "url": null, "at_hand": file }));
    };
    let code = tumr_mate::qr::Qr::new(&r.release.url);
    ok(
        id,
        &json!({
            "url": r.release.url, "version": r.release.version, "bytes": r.release.bytes,
            "test": r.test, "at_hand": true,
            "rows": code.as_ref().map(tumr_mate::qr::Qr::rows),
            "terminal": code.as_ref().map(tumr_mate::qr::Qr::terminal),
        }),
    )
}

/// Mate's release on this PC, downloaded once and checked against the pack's SHA-256.
fn fetch(state: &ApiState, emulator: bool) -> Result<std::path::PathBuf, RpcError> {
    let unavailable = |e: String| RpcError::new(codes::UNAVAILABLE, e);
    let r = release(state).ok_or_else(|| {
        unavailable("TUMR Mate has no release yet; name its file with `--apk`".into())
    })?;
    let folder = state.data_root.join("cache").join("mate");
    std::fs::create_dir_all(&folder).map_err(|e| unavailable(e.to_string()))?;
    let (from, sha256, bytes, kind) = match r.release.emulator.as_ref().filter(|_| emulator) {
        Some(e) => (&e.url, &e.sha256, e.bytes, "-x86_64"),
        None => (&r.release.url, &r.release.sha256, r.release.bytes, ""),
    };
    let file = folder.join(format!("tumr-mate-{}{kind}.apk", r.release.version));
    let mut policy = tumr_installer::http::Policy::official();
    policy.allow_loopback_http = r.test;
    // the emulator's name for this PC
    let url = if r.test {
        from.replacen("10.0.2.2", "127.0.0.1", 1)
    } else {
        from.clone()
    };
    let http = tumr_installer::http::Http::new(policy).map_err(|e| unavailable(e.to_string()))?;
    let sink = crate::run_api::events_sink(state);
    let mut said = 0;
    http.download(
        &url,
        &file,
        &tumr_installer::verify::Checksum::Sha256(sha256.clone()),
        Some(bytes),
        &mut |done, all| {
            let percent = done * 100 / all.unwrap_or(bytes).max(1);
            if percent >= said + 10 {
                said = percent - percent % 10;
                sink(tumr_adapter::Event::Phase {
                    phase: tumr_adapter::Phase::Building,
                    message: format!("downloading TUMR Mate {}: {said} %", r.release.version),
                });
            }
        },
        &std::sync::atomic::AtomicBool::new(false),
    )
    .map_err(|e| unavailable(format!("TUMR Mate was not downloaded: {e}")))?;
    Ok(file)
}

/// The certificate of Mate's release key (RD-3), SHA-256.
const RELEASE_KEY: &str = include_str!("../../../apps/tumr-mate/release-key.sha256");

/// `mate.install`: looks first; installs only when `confirmed`.
pub fn install(state: &ApiState, id: Id, p: &MateInstallParams) -> Response {
    match install_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// TMW-05: a custom Mate that TUMR has just built; the person said yes to it.
pub(crate) fn install_custom(
    state: &ApiState,
    target: Option<&str>,
    apk: &Path,
) -> Result<Value, RpcError> {
    install_inner(
        state,
        &MateInstallParams {
            target: target.map(str::to_string),
            apk: apk.display().to_string(),
            confirmed: true,
        },
    )
}

fn install_inner(state: &ApiState, p: &MateInstallParams) -> Result<Value, RpcError> {
    let invalid = |e: String| RpcError::new(codes::INVALID_PARAMS, e);
    let unavailable = |e: String| RpcError::new(codes::UNAVAILABLE, e);
    // before Mate's first release: the file a person named last (MATE-066)
    let last = state.data_root.join("mate-apk.txt");
    let (from_release, file) = if !p.apk.is_empty() {
        (false, std::path::PathBuf::from(&p.apk))
    } else if let Some(f) = std::fs::read_to_string(&last)
        .ok()
        .map(|t| std::path::PathBuf::from(t.trim()))
        .filter(|f| release(state).is_none() && f.is_file())
    {
        (false, f)
    } else {
        let t = crate::app_api::target(state, p.target.as_deref())?;
        let first = tumr_device::target_check::device_abis(state.adb_port, &t.serial);
        (
            true,
            fetch(state, first.first().is_some_and(|a| a == "x86_64"))?,
        )
    };
    let apk = file.as_path();
    if !apk.is_absolute() || !apk.is_file() {
        return Err(invalid(format!("{} does not exist", p.apk)));
    }
    let sdk = state.toolchains.join("android-sdk");
    let aapt2 = tumr_device::app::find_aapt2(&sdk)
        .ok_or_else(|| unavailable("Android build-tools (aapt2) are not installed".into()))?;
    let package = tumr_device::app::apk_package(&aapt2, apk).map_err(invalid)?;
    if kind(&package) == "other" {
        return Err(invalid(format!("{} is {package}, not TUMR Mate", p.apk)));
    }
    let (version, code) = tumr_device::app::apk_version(&aapt2, apk)
        .ok_or_else(|| invalid(format!("{} names no version", p.apk)))?;
    let cert = tumr_device::signing::apk_cert(apk)
        .ok_or_else(|| invalid(format!("{} is not signed", p.apk)))?;
    let t = crate::app_api::target(state, p.target.as_deref())?;
    let (port, serial) = (state.adb_port, t.serial.as_str());
    let here = tumr_device::app::package_info(port, serial, &package);
    let now = Now {
        version: here.as_ref().and_then(|i| i.version_name.clone()),
        code: here.as_ref().and_then(|i| i.version_code),
        signer: tumr_device::signing::installed_short(port, serial, &package),
    };
    let api = tumr_device::target_check::device_api(port, serial);
    let refused = if let Some(a) = api.filter(|a| *a < MIN_PREVIEW_API) {
        Some(format!(
            "TUMR Mate needs Android 11 (API {MIN_PREVIEW_API}); {} has API {a}",
            t.shown
        ))
    } else if let Ok(abis) = tumr_device::target_check::apk_abis(apk) {
        let device = tumr_device::target_check::device_abis(port, serial);
        tumr_device::target_check::abi_refusal(&abis, &device)
    } else {
        None
    }
    .or_else(|| now.refusal(&package, &version, code, cert.short()));
    let sha256 = cert.sha256().replace(':', "").to_lowercase();
    let signed_by = if sha256 == RELEASE_KEY.trim() {
        "release"
    } else if debug_key(&state.toolchains).is_some_and(|k| k == sha256) {
        "tumr-debug"
    } else {
        "other"
    };
    let refused = refused.or_else(|| {
        let own = release(state).is_some_and(|r| r.test) || signed_by == "release";
        (from_release && !own)
            .then(|| "the downloaded file is not signed with TUMR Mate's own key".to_string())
    });
    let done = p.confirmed && refused.is_none();
    if done {
        let server = crate::device_api::adb_server(state).map_err(unavailable)?;
        if let Err(e) = tumr_device::app::install(&server, serial, apk) {
            // MATE-171: without a cable Mate itself passes its successor to Android, which ends it
            // for that: no answer comes, and it calls again when a person opens it
            if !(here.is_some() && back_with(state, serial, &version)) {
                return Err(unavailable(if crate::wifi_api::over_wifi(state, serial) {
                    format!("open TUMR Mate on {} again; if it still has the old version, update it over the cable", t.shown)
                } else {
                    format!("the install failed: {e}")
                }));
            }
        }
        tracing::info!(package = %package, version = %version, "TUMR Mate installed");
        if here.is_none() {
            crate::mate_full::mate_is_new(state, serial, &package);
        }
        if !from_release && kind(&package) == "standard" {
            let _ = std::fs::write(&last, file.display().to_string());
        }
    }
    Ok(json!({
        "device": t.shown, "package": package, "version": version, "installed": now.version,
        "bytes": std::fs::metadata(apk).map_or(0, |m| m.len()),
        "signed_by": signed_by, "sha256": sha256,
        "keeps_projects": here.is_some(), "refused": refused, "done": done,
    }))
}

/// Whether a phone without a cable comes back with this version of Mate within a moment.
fn back_with(state: &ApiState, serial: &str, version: &str) -> bool {
    let begun = std::time::Instant::now();
    while crate::wifi_api::over_wifi(state, serial) && begun.elapsed().as_secs() < 45 {
        let phones = state.wifi.get().map(|w| w.phones()).unwrap_or_default();
        let mut here = phones.iter().filter(|p| p.serial == serial && p.connected);
        if here.any(|p| p.mate == version) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

/// The Mate that is on the device already, if any.
struct Now {
    version: Option<String>,
    code: Option<u64>,
    signer: Option<u32>,
}

impl Now {
    /// Why the new one cannot take its place. Nothing is ever removed for it.
    fn refusal(&self, package: &str, version: &str, code: u64, signer: u32) -> Option<String> {
        let old = self.version.as_deref().unwrap_or("?");
        if self.signer.is_some_and(|s| s != signer) {
            return Some(format!(
                "TUMR Mate {old} on the device was signed with another key, and Android updates an app only with the same one. To change over, uninstall {package} on the device first; the projects in it are lost and are sent again by TUMR"
            ));
        }
        self.code
            .filter(|c| *c > code)
            .map(|_| format!("TUMR Mate {old} on the device is newer than this file ({version})"))
    }
}

/// `mate.send`: brings Mate to the front, hands it the project and its file.
pub fn send(state: &ApiState, id: Id, p: &MateSendParams) -> Response {
    match send_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

pub(crate) fn send_inner(state: &ApiState, p: &MateSendParams) -> Result<Value, RpcError> {
    let invalid = |e: String| RpcError::new(codes::INVALID_PARAMS, e);
    let unavailable = |e: String| RpcError::new(codes::UNAVAILABLE, e);
    let mut project: Project =
        serde_json::from_value(p.project.clone()).map_err(|e| invalid(format!("project: {e}")))?;
    let t = crate::app_api::target(state, p.target.as_deref())?;
    let list = format!("pm list packages {MATE}");
    let listed = tumr_device::adb::shell(state.adb_port, &t.serial, &list)
        .map_err(|e| unavailable(e.to_string()))?;
    let mates = mate_packages(&listed);
    let standard = standards(mates.iter().cloned());
    let package = match &p.package {
        Some(w) => mates.iter().find(|m| *m == w),
        // a custom one only without a standard one
        None => standard
            .first()
            .and_then(|s| mates.iter().find(|m| *m == s))
            .or_else(|| mates.iter().find(|m| kind(m) == "custom")),
    }
    .ok_or_else(|| {
        let name = p.package.as_deref().unwrap_or("TUMR Mate");
        unavailable(format!("{name} is not installed on {}", t.shown))
    })?;
    // MATE-139: the project's own versions choose between the engines of this Mate
    if let Some(path) = p.path.as_deref().filter(|_| {
        project.engine == tumr_mate::link::Engine::ReactNative && project.sdk.is_empty()
    }) {
        let sh = |cmd: &str| tumr_device::adb::shell(state.adb_port, &t.serial, cmd).ok();
        let path = crate::run_api::normalise(path);
        let has = with_contents(&sh, vec![package.clone()]);
        if has.len() > 1 {
            let caches = dart(state, Path::new(&path));
            project.sdk = choose(Path::new(&path), has, None, &caches).1.engine;
        }
    }
    let begun = std::time::Instant::now();
    // TB-78: a crash in Mate's project process from now on is this project's
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .hosted = Some(crate::diag_api::Hosted {
        name: project.name.clone(),
        path: p.path.as_deref().map(crate::run_api::normalise),
    });
    bring_to_front(state.adb_port, &t.serial, package).map_err(unavailable)?;
    let link = Link {
        adb_port: state.adb_port,
        serial: t.serial.clone(),
        package: package.clone(),
    };
    // before it opens: the first screen may meet a limit at once
    if let Some(weak) = state.self_ref.get() {
        let folder = p.path.as_deref().map(crate::run_api::normalise);
        crate::mate_limits::start_sent(crate::mate_limits::Watch {
            state: weak.clone(),
            link: link.clone(),
            id: project.id.clone(),
            folder: folder.unwrap_or_else(|| project.name.clone()),
        });
    }
    let sent = link
        .wait_ready(READY, || {
            let message = format!("TUMR Mate is starting on {}", t.shown);
            crate::run_api::events_sink(state)(tumr_adapter::Event::Phase {
                phase: tumr_adapter::Phase::Launching,
                message,
            });
        })
        .map_err(|e| match e {
            LinkError::NoAnswer(_) => LinkError::NoAnswer(format!(
                "it did not start within {} s on {}. Open TUMR Mate there once, then try again",
                READY.as_secs(),
                t.shown
            )),
            e => e,
        })
        .and_then(|hello| {
            let file = p.file.as_deref().map(Path::new);
            link.with_token(hello, |h| link.open(h, &project, file))
        })
        .map_err(|e| match e {
            LinkError::Local(e) => invalid(e),
            e => unavailable(e.to_string()),
        })?;
    let seconds = (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    tracing::info!(package = %package, project = %project.id, bytes = sent, seconds, "project sent to Mate");
    Ok(
        json!({ "device": t.shown, "package": package, "project": project.id, "bytes": sent, "seconds": seconds }),
    )
}

/// Android lets only the app in front open a screen, so Mate has to be there.
pub(crate) fn bring_to_front(port: u16, serial: &str, package: &str) -> Result<(), String> {
    let activity = tumr_device::app::launcher_activity(port, serial, package)?;
    let runs = tumr_device::app::pid(port, serial, package).is_some();
    let out = tumr_device::adb::shell(port, serial, &start_command(&activity, runs))
        .map_err(|e| e.to_string())?;
    match out.lines().find(|l| l.starts_with("Error")) {
        Some(e) => Err(format!("TUMR Mate did not start: {e}")),
        None => Ok(()),
    }
}

/// MATE-077: a plain start only brings Mate's task to the front, with whatever is on top of it: a
/// sign-in page, a browser or a camera that a project opened, or the project itself. `clear-top`
/// takes these away and shows Mate's screen; the open project closes, as it does for the next one.
/// Without a process of its own Mate starts on a clean task.
fn start_command(activity: &str, runs: bool) -> String {
    let how = if runs {
        "--activity-clear-top --activity-single-top"
    } else {
        "-S --activity-clear-task"
    };
    format!("am start {how} -n {activity}")
}

/// Mate's packages in `pm list packages` (which matches any part of a name), standard one first.
fn mate_packages(listed: &str) -> Vec<String> {
    let mut v: Vec<String> = listed
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| {
            p.strip_prefix(MATE)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .filter(|p| tumr_device::app::valid_package(p))
        .map(str::to_string)
        .collect();
    v.sort();
    v
}

/// Whether the package is a TUMR Mate, of any kind.
pub(crate) fn is_mate(package: &str) -> bool {
    package == MATE || package.starts_with(&format!("{MATE}."))
}

fn kind(package: &str) -> &'static str {
    match package.strip_prefix(MATE) {
        Some("") => "standard",
        Some(c) if is_custom(c) => "custom",
        _ => "other",
    }
}

/// `.custom`, `.custom57`: built on this PC with the modules of a person's projects (TMW-05).
fn is_custom(rest: &str) -> bool {
    rest.strip_prefix(".custom")
        .is_some_and(|n| n.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The engine versions in Mate's module list; empty when the list is missing or unreadable.
fn engines(modules: &str) -> BTreeMap<&'static str, String> {
    let all: HashMap<String, Value> = serde_json::from_str(modules).unwrap_or_default();
    ENGINES
        .iter()
        .filter_map(|e| Some((*e, all.get(*e)?.as_str()?.to_string())))
        .collect()
}

/// SHA-256 of the certificate in TUMR's own debug key, which signs custom Mates and Full builds.
/// `None` until the first build made the key, or without a JDK to read it.
fn debug_key(toolchains: &Path) -> Option<String> {
    let store = crate::key_api::own_store(toolchains);
    let cert = tumr_device::signing::keystore_cert(&crate::key_api::keytool(toolchains)?, &store)?;
    Some(cert.sha256().replace(':', "").to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mates_own_packages_count() {
        let l = "package:com.tumr.mate.custom\npackage:com.tumr.materials\npackage:com.tumr.mate\npackage:org.com.tumr.mate\n";
        assert_eq!(mate_packages(l), ["com.tumr.mate", "com.tumr.mate.custom"]);
        assert_eq!(kind("com.tumr.mate"), "standard");
        assert_eq!(kind("com.tumr.mate.custom"), "custom");
        assert_eq!(kind("com.tumr.mate.poc"), "other");
        let all = ["custom", "sdk57"].map(|m| format!("{MATE}.{m}"));
        let v = standards(all.into_iter().chain([MATE.to_string()]));
        assert_eq!(v, ["com.tumr.mate"]);
    }

    #[test]
    fn an_update_needs_the_same_key_and_no_older_version() {
        let now = |code, signer| Now {
            version: Some("0.2.0".into()),
            code,
            signer,
        };
        let r = |n: Now| n.refusal("com.tumr.mate", "0.1.0", 1, 7);
        assert_eq!(r(now(None, None)), None, "not installed yet");
        assert_eq!(r(now(Some(1), Some(7))), None, "the same again");
        assert!(r(now(Some(1), Some(8))).unwrap().contains("another key"));
        assert!(r(now(Some(2), Some(7))).unwrap().contains("newer"));
        assert_eq!(RELEASE_KEY.trim().len(), 64);
    }

    #[test]
    fn nothing_stays_on_top_of_mates_screen() {
        assert_eq!(
            start_command("com.tumr.mate/.MainActivity", true),
            "am start --activity-clear-top --activity-single-top -n com.tumr.mate/.MainActivity"
        );
        assert!(start_command("x/.Y", false).contains("-S --activity-clear-task "));
    }

    #[test]
    fn engines_come_from_the_module_list() {
        let e = engines(r#"{"react-native":"0.88.1","expo":"58.1.0","expo-asset":"58.0.21"}"#);
        assert_eq!(e.len(), 2);
        assert_eq!(e["react-native"], "0.88.1");
        assert!(engines("").is_empty() && engines("unzip: no such file").is_empty());
    }
}
