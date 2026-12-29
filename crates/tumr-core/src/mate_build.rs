//! TMW-05: `mate.build`: a custom TUMR Mate. The standard Mates hold the native modules most projects
//! use; a project with others needs a Mate that holds them too. TUMR builds it from Mate's source
//! with the versions the projects have, and installs it as an app of its own beside the standard one.
//!
//! One custom Mate covers all projects on the same engines: it holds what they need together. Its
//! folder is `<toolchains>/mate/<line>`, short because of Windows' 260-character limit.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tumr_adapter::{AdapterContext, Event, Phase, Sink};
use tumr_api::methods::MateBuildParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::check::{covers, missing_parts, Against, Answer, Contents, Dart, Part};

use crate::api_server::{ok, ApiState};
use crate::mate_api::MATE;

/// `mate.build`: says what it would build; builds and installs only when `confirmed`.
pub fn build(state: &ApiState, id: Id, p: &MateBuildParams) -> Response {
    match inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn invalid(e: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, e.into())
}

fn failed(e: impl std::fmt::Display) -> RpcError {
    RpcError::new(codes::UNAVAILABLE, e.to_string())
}

/// What a custom Mate was built for, `mate.json` in its folder.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    projects: Vec<String>,
    /// How long the last build took.
    #[serde(default)]
    seconds: u64,
    /// The processor types it is built for: those of the devices it was installed on.
    #[serde(default)]
    abis: Vec<String>,
    /// MATE-123: what the kept app was made of. The same again needs no build.
    #[serde(default)]
    made_of: String,
}

/// The processor types Mate exists for. Each one compiles all C++ again, so a custom Mate gets only
/// those that are needed.
const ABIS: &[&str] = &["x86_64", "arm64-v8a"];

fn abis(state: &ApiState, record: &Record, serial: Option<&str>) -> Vec<String> {
    let mut all = record.abis.clone();
    if let Some(serial) = serial {
        let has = tumr_device::target_check::device_abis(state.adb_port, serial);
        let first = ABIS.iter().find(|a| has.iter().any(|h| h == *a));
        all.extend(first.map(ToString::to_string));
    }
    all.sort();
    all.dedup();
    if all.is_empty() {
        all = ABIS.iter().map(ToString::to_string).collect();
    }
    all
}

/// One part and the projects it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    part: Part,
    projects: Vec<String>,
}

/// AP-31: the React Native of the project itself, where no standard Mate has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Own {
    react_native: String,
    react: String,
    /// The Expo SDK whose modules go with it: the project's, or the one made for this React Native.
    expo: String,
}

/// React Native's second number and the Expo SDK made for it, the newest first. A version between
/// two takes the SDK of the next newer one.
const SDK_OF: &[(u32, u32)] = &[(88, 58), (86, 57), (85, 56), (83, 55)];

/// The React Native versions Mate's code works with (AP-31): tried with 0.83.10 and 0.85.3. A version
/// newer than the newest Expo SDK's has to wait for the libraries of that SDK (MATE-048).
const OWN_ENGINES: std::ops::RangeInclusive<u32> = 83..=88;

/// `0.85.3` → 85.
fn minor(react_native: &str) -> Option<u32> {
    react_native
        .strip_prefix("0.")?
        .split('.')
        .next()?
        .parse()
        .ok()
}

impl Own {
    fn of(folder: &Path) -> Option<Self> {
        let has = tumr_mate::check::engines(folder);
        let react_native = has.get("react-native")?.clone();
        let minor = minor(&react_native).filter(|m| OWN_ENGINES.contains(m))?;
        let expo = has.get("expo").cloned().or_else(|| {
            let made = SDK_OF.iter().rev().find(|(m, _)| *m >= minor);
            made.or(SDK_OF.first())
                .map(|(_, sdk)| format!("~{sdk}.0.0"))
        })?;
        Some(Self {
            react: has.get("react")?.clone(),
            react_native,
            expo,
        })
    }
}

/// The projects of the custom Mate in this folder.
pub(crate) fn projects_of(root: &Path) -> Vec<String> {
    record(root).projects.iter().map(|p| name_of(p)).collect()
}

fn record(root: &Path) -> Record {
    std::fs::read_to_string(root.join("mate.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// The name under its icon, from its folder's name.
pub(crate) fn label_of(folder: &str) -> String {
    match folder.strip_prefix("rn") {
        Some(minor) => format!("TUMR Mate RN {minor}"),
        None => format!("TUMR Mate {folder} (custom)"),
    }
}

/// AP-31: whether TUMR can build a Mate with the project's own React Native.
pub(crate) fn own_engines(folder: &Path) -> bool {
    Own::of(folder).is_some()
}

/// The engines a custom Mate has: those of a standard one, or the project's own.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    /// Its folder's name: the Expo SDK, or `rn85`.
    name: String,
    package: String,
    /// The name under its icon.
    label: String,
    /// The older engine builds from `sdk57`, with older build tools.
    older: Option<String>,
    own: Option<Own>,
}

impl Line {
    fn of(contents: &Contents) -> Self {
        let expo = contents.modules.get("expo").map_or("0", String::as_str);
        let sdk = expo.split('.').next().unwrap_or("0").to_string();
        let older = !contents.engine.is_empty();
        let suffix = if older { sdk.as_str() } else { "" };
        Self {
            package: format!("{MATE}.custom{suffix}"),
            label: if older {
                format!("TUMR Mate {sdk} (custom)")
            } else {
                "TUMR Mate (custom)".into()
            },
            older: older.then(|| format!("sdk{sdk}")),
            name: sdk,
            own: None,
        }
    }

    fn with(own: Own) -> Self {
        let minor = minor(&own.react_native).unwrap_or(0);
        let older = Contents::standards()
            .into_iter()
            .skip(1)
            .find_map(|(_, c)| {
                // the build tools of the engine that is nearest from above
                let its = self::minor(&c.react_native)?;
                (minor <= its).then(|| format!("sdk{}", c.engine))
            });
        Self {
            name: format!("rn{minor}"),
            package: format!("{MATE}.customrn{minor}"),
            label: format!("TUMR Mate RN {minor}"),
            older,
            own: Some(own),
        }
    }

    fn root(&self, state: &ApiState) -> PathBuf {
        state.toolchains.join("mate").join(&self.name)
    }

    /// The folder with `package.json` and `android`.
    fn engine(&self, state: &ApiState) -> PathBuf {
        let root = self.root(state);
        match &self.older {
            Some(folder) => root.join(folder),
            None => root,
        }
    }
}

fn name_of(folder: &str) -> String {
    Path::new(folder)
        .file_name()
        .map_or_else(|| folder.into(), |n| n.to_string_lossy().into_owned())
}

/// The parts of several projects together. MATE-088: two versions that exclude each other are a
/// choice for the person, never made silently.
fn together(all: Vec<(String, Vec<Part>)>) -> Result<Vec<Wanted>, String> {
    let mut found: BTreeMap<String, Wanted> = BTreeMap::new();
    for (project, parts) in all {
        for part in parts {
            match found.get_mut(&part.key()) {
                None => {
                    let projects = vec![project.clone()];
                    found.insert(part.key(), Wanted { part, projects });
                }
                Some(w) => {
                    if !covers(&part.version, &w.part.version) {
                        if !covers(&w.part.version, &part.version) {
                            return Err(format!(
                                "{} needs {} {}, and {project} needs {}. One Mate can hold only one of them: build it for one of these projects (`--only`), and run the other as its own app",
                                w.projects.join(" and "),
                                part.name,
                                w.part.version,
                                part.version
                            ));
                        }
                        w.part = part;
                    }
                    if !w.projects.contains(&project) {
                        w.projects.push(project.clone());
                    }
                }
            }
        }
    }
    Ok(found.into_values().collect())
}

/// The standard Mate whose engines the projects have.
fn line_of(folders: &[String], dart: &dyn Fn(&Path) -> Dart) -> Result<(Line, Contents), RpcError> {
    // AP-31: a project whose React Native no standard Mate has
    for f in folders {
        let folder = Path::new(f);
        let (_, mut contents, report) =
            crate::mate_api::choose(folder, Contents::standards(), None, &dart(folder));
        if let Some(own) = Own::of(folder).filter(|_| report.other_engine()) {
            for other in folders.iter().filter(|o| *o != f) {
                if Own::of(Path::new(other)).is_some_and(|o| o.react_native != own.react_native) {
                    return Err(invalid(format!(
                        "{} and {} have different versions of React Native; build a custom Mate for each",
                        name_of(f),
                        name_of(other)
                    )));
                }
            }
            contents.react_native.clone_from(&own.react_native);
            // every module in the version of the project
            contents
                .modules
                .retain(|name, _| name.starts_with("flutter:"));
            return Ok((Line::with(own), contents));
        }
    }
    let mut line: Option<(Contents, String)> = None;
    let mut any = None;
    for f in folders {
        let (_, contents, report) = crate::mate_api::choose(
            Path::new(f),
            Contents::standards(),
            None,
            &dart(Path::new(f)),
        );
        let name = name_of(f);
        if report.other_engine() {
            let why: Vec<&str> = report
                .reasons
                .iter()
                .filter(|r| r.feature == "engine-version")
                .map(|r| r.text.as_str())
                .collect();
            return Err(invalid(format!("{name}: {}", why.join("; "))));
        }
        if matches!(report.answer, Answer::NotKnownYet) {
            let why = report.reasons.first().map_or("", |r| r.text.as_str());
            return Err(invalid(format!("{name}: {why}")));
        }
        // Flutter, web, Kotlin and Java fit into every Mate
        if !matches!(report.kind, "react-native" | "expo") {
            any.get_or_insert((contents, name));
            continue;
        }
        match &line {
            Some((c, first)) if c.engine != contents.engine => {
                return Err(invalid(format!(
                    "{first} and {name} have different versions of React Native; build a custom Mate for each"
                )));
            }
            Some(_) => {}
            None => line = Some((contents, name)),
        }
    }
    let (contents, _) = line.or(any).ok_or_else(|| invalid("no project"))?;
    Ok((Line::of(&contents), contents))
}

#[allow(clippy::too_many_lines)]
fn inner(state: &ApiState, p: &MateBuildParams) -> Result<Value, RpcError> {
    let begun = std::time::Instant::now();
    if p.paths.is_empty() {
        return Err(invalid("name the project the custom Mate is for"));
    }
    let mut folders = Vec::new();
    for raw in &p.paths {
        let path = crate::run_api::normalise(raw);
        if crate::project_api::require_trusted(state, raw).is_err() {
            crate::project_api::require_trusted(state, &path)?;
        }
        if !Path::new(&path).is_dir() {
            return Err(invalid(format!("{path} is not a folder")));
        }
        folders.push(path);
    }
    // also here with the Flutter of this PC: a Mate of another version would open nothing
    let dart = |f: &Path| crate::mate_api::dart(state, f);
    let (line, base) = line_of(&folders, &dart)?;
    let root = line.root(state);
    let record = record(&root);
    let kept = root.join(crate::mate_space::APK);
    // nothing of it is built yet
    let first = record.seconds == 0;
    let space = tumr_platform::system::disk_space(&state.toolchains)
        .map(|d| d.free_bytes)
        .ok();
    // the projects it was built for before stay in it, as long as they are there
    if !p.only {
        for old in &record.projects {
            if Path::new(old).is_dir()
                && !folders.contains(old)
                && crate::project_api::require_trusted(state, old).is_ok()
                && line_of(std::slice::from_ref(old), &dart)
                    .is_ok_and(|(l, _)| l == line || !Path::new(old).join("package.json").is_file())
            {
                folders.push(old.clone());
            }
        }
    }
    let with = Against {
        mate: base,
        api: None,
        dart: Dart {
            caches: crate::mate_api::pub_caches(&state.toolchains),
            flutter: None,
        },
    };
    let lists = folders
        .iter()
        .map(|f| (name_of(f), missing_parts(Path::new(f), &with)))
        .collect();
    let parts = together(lists).map_err(invalid)?;
    let device = crate::app_api::target(state, p.target.as_deref()).ok();
    if p.target.is_some() && device.is_none() {
        return Err(failed("that device is not connected"));
    }
    let plan = |done: bool, extra: Value| {
        let mut v = json!({
            "device": device.as_ref().map(|d| d.shown.clone()),
            "package": line.package, "name": line.label,
            // AP-31: the project's own, where no standard Mate has it
            "react_native": line.own.as_ref().map(|o| &o.react_native),
            "projects": folders.iter().map(|f| name_of(f)).collect::<Vec<_>>(),
            "parts": parts.iter().map(|w| json!({
                "name": w.part.name, "version": w.part.version, "projects": w.projects,
            })).collect::<Vec<_>>(),
            "last_seconds": record.seconds, "folder": root.display().to_string(),
            // MATE-123: at the height of a build, and what is free; afterwards about 1 GB stays
            "needs_bytes": crate::mate_space::NEEDS, "free_bytes": space,
            "done": done,
        });
        if let (Some(a), Some(b)) = (v.as_object_mut(), extra.as_object()) {
            a.extend(b.clone());
        }
        v
    };
    if parts.is_empty() && line.own.is_none() {
        return Ok(plan(false, json!({ "needless": true })));
    }
    if !p.confirmed {
        let source = source(state, p.source.as_deref())?;
        // Mate's own files are needed to know its tools
        let ready = match &source {
            Source::Folder(from) => {
                copy_source(from, &root).map_err(failed)?;
                true
            }
            Source::Release { .. } => line.engine(state).join("package.json").is_file(),
        };
        let missing = if ready {
            pin_flutter(&line.engine(state)).map_err(failed)?;
            crate::run_api::toolchain(state, &line.engine(state).display().to_string())
                .err()
                .map(|e| e.message)
        } else {
            None
        };
        return Ok(plan(
            false,
            json!({ "tools_missing": missing, "engine": line.engine(state).display().to_string(),
                "download_bytes": source.bytes() }),
        ));
    }
    let (group, tools_group, _) = crate::build_api::turn(
        state,
        &root.display().to_string(),
        "build the custom Mate when it runs",
    )?;
    let sink = crate::run_api::events_sink(state);
    let abis = abis(state, &record, device.as_ref().map(|d| d.serial.as_str()));
    let source = source_folder(state, p, &sink)?;
    let made_of = made_of(&source, &parts, &abis).map_err(failed)?;
    if record.made_of != made_of || !kept.is_file() {
        // the output of the last build is part of what it needs
        let has = tumr_installer::manage::size_of(&root);
        if let Some(free) = space.filter(|f| f + has < crate::mate_space::NEEDS) {
            return Err(failed(format!(
                "building a TUMR Mate needs {} GB on the drive of {} and {} GB are free",
                crate::mate_space::NEEDS / 1_000_000_000,
                state.toolchains.display(),
                (free + has) / 1_000_000_000
            )));
        }
        let marker = root.join(crate::mate_space::BUILDING);
        std::fs::create_dir_all(&root).map_err(failed)?;
        std::fs::write(&marker, "").map_err(failed)?;
        let built = make(state, &source, &line, &root, (&parts, &abis), &group, &sink)
            .and_then(|apk| std::fs::copy(apk, &kept).map_err(failed));
        let _ = std::fs::remove_file(&marker);
        if let Err(e) = built {
            state.supervisor.stop_group(&tools_group);
            if first {
                let _ = crate::mate_space::delete(&root); // nothing useful is in it
            }
            return Err(e);
        }
    }
    let apk = kept;
    // Gradle's service would keep a gigabyte for a build that comes rarely
    state.supervisor.stop_group(&tools_group);
    let built = begun.elapsed().as_secs();
    let new = Record {
        projects: folders.clone(),
        // an install without a build says nothing about the next build
        seconds: if record.made_of == made_of {
            record.seconds
        } else {
            built
        },
        abis,
        made_of,
    };
    if let Ok(t) = serde_json::to_string_pretty(&new) {
        let _ = std::fs::write(root.join("mate.json"), t);
    }
    let mut on = Value::Null;
    if device.is_some() {
        on = crate::mate_api::install_custom(state, p.target.as_deref(), &apk)?;
        if let Some(why) = on["refused"].as_str() {
            return Err(failed(why));
        }
    }
    tracing::info!(package = %line.package, parts = parts.len(), seconds = built, "custom Mate built");
    Ok(plan(
        true,
        json!({ "apk": apk.display().to_string(), "installed": on, "seconds": begun.elapsed().as_secs(),
            "bytes": std::fs::metadata(&apk).map_or(0, |m| m.len()) }),
    ))
}

/// Where Mate's source comes from.
enum Source {
    /// A folder on this PC: `apps/tumr-mate` of TUMR's repository.
    Folder(PathBuf),
    /// OD-13: the file of Mate's release, with its checksum in the signed Knowledge Pack.
    Release(tumr_resolver::pack::MateSource),
}

impl Source {
    fn bytes(&self) -> u64 {
        match self {
            Self::Folder(_) => 0,
            Self::Release(r) => r.bytes,
        }
    }
}

fn source(state: &ApiState, asked: Option<&str>) -> Result<Source, RpcError> {
    let last = state.data_root.join("mate-source.txt");
    let folder = |t: &str| {
        let p = PathBuf::from(t.trim());
        (p.join("package.json").is_file() && p.join("android").is_dir()).then_some(p)
    };
    if let Some(a) = asked {
        let f = folder(a).ok_or_else(|| invalid(format!("{a} is not the source of TUMR Mate")))?;
        let _ = std::fs::write(&last, f.display().to_string());
        return Ok(Source::Folder(f));
    }
    let release = tumr_resolver::pack::Pack::bundled()
        .ok()
        .and_then(|p| p.mate)
        .and_then(|m| m.source);
    if let Some(r) = release {
        return Ok(Source::Release(r));
    }
    std::fs::read_to_string(&last)
        .ok()
        .and_then(|t| folder(&t))
        .map(Source::Folder)
        .ok_or_else(|| {
            failed("TUMR Mate has no release yet; name the folder of its source with `--source`")
        })
}

/// Folders that a build makes; they are not source.
const MADE: &[&str] = &[
    "node_modules",
    "build",
    ".gradle",
    ".cxx",
    ".kotlin",
    ".idea",
    "x",
    "custom",
    "local",
    "pack", // the older engine: a custom Mate has only its own (MATE-139)
    // apps/tumr-mate/flutter/plugins
    "plugins",
];

/// Copies the files that differ and removes the ones the source no longer has from Mate's code.
fn copy_source(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    let mut here = Vec::new();
    for e in std::fs::read_dir(from)?.flatten() {
        let name = e.file_name();
        let text = name.to_string_lossy().into_owned();
        let kind = e.file_type()?;
        if MADE.contains(&text.as_str()) || text == "local.properties" {
            continue;
        }
        let target = to.join(&name);
        here.push(name);
        if kind.is_dir() {
            copy_source(&e.path(), &target)?;
        } else if kind.is_file() {
            let new = std::fs::read(e.path())?;
            if std::fs::read(&target).ok().as_ref() != Some(&new) {
                std::fs::write(&target, new)?;
            }
        }
    }
    // only inside the app's sources, where a file left over would be compiled
    if to.components().any(|c| c.as_os_str() == "src") {
        for e in std::fs::read_dir(to)?.flatten() {
            if !here.contains(&e.file_name()) && e.file_type()?.is_file() {
                std::fs::remove_file(e.path())?;
            }
        }
    }
    Ok(())
}

/// The install plan reads the project's Flutter from `.fvmrc`; Mate names its own in Gradle.
fn pin_flutter(engine: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(engine.join("android").join("gradle.properties"))?;
    if let Some(v) = text.lines().find_map(|l| l.strip_prefix("mateFlutter=")) {
        std::fs::write(
            engine.join(".fvmrc"),
            format!("{{ \"flutter\": \"{}\" }}\n", v.trim()),
        )?;
    }
    Ok(())
}

/// The linked libraries read the processor types from React Native's own setting.
fn for_abis(android: &Path, abis: &[String]) -> std::io::Result<()> {
    let file = android.join("gradle.properties");
    let text = std::fs::read_to_string(&file)?;
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.starts_with("reactNativeArchitectures=") {
                format!("reactNativeArchitectures={}", abis.join(","))
            } else {
                l.to_string()
            }
        })
        .collect();
    std::fs::write(file, lines.join("\n") + "\n")
}

/// MATE-123: the parts, the processor types and every file of Mate's source in one number.
fn made_of(source: &Path, parts: &[Wanted], abis: &[String]) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for w in parts {
        h.update(format!("{}@{:?}\n", w.part.name, w.part));
    }
    h.update(abis.join(","));
    let mut look = vec![source.to_path_buf()];
    let mut files = Vec::new();
    while let Some(folder) = look.pop() {
        for e in std::fs::read_dir(folder)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if MADE.contains(&name.as_str()) || name == "local.properties" {
                continue;
            }
            if e.file_type()?.is_dir() {
                look.push(e.path());
            } else {
                files.push(e.path());
            }
        }
    }
    files.sort();
    for f in files {
        h.update(
            f.strip_prefix(source)
                .unwrap_or(&f)
                .to_string_lossy()
                .as_bytes(),
        );
        h.update(std::fs::read(&f)?);
    }
    let sum = h.finalize();
    Ok(sum
        .iter()
        .take(16)
        .fold(String::new(), |s, b| format!("{s}{b:02x}")))
}

/// Mate's source on this PC; a release's is downloaded once.
fn source_folder(state: &ApiState, p: &MateBuildParams, sink: &Sink) -> Result<PathBuf, RpcError> {
    match source(state, p.source.as_deref())? {
        Source::Folder(f) => Ok(f),
        Source::Release(r) => {
            sink(Event::Phase {
                phase: Phase::Building,
                message: "downloading TUMR Mate's source".into(),
            });
            download(state, &r)
        }
    }
}

fn make(
    state: &ApiState,
    from: &Path,
    line: &Line,
    root: &Path,
    (parts, abis): (&[Wanted], &[String]),
    group: &str,
    sink: &Sink,
) -> Result<PathBuf, RpcError> {
    let say = |m: &str| {
        sink(Event::Phase {
            phase: Phase::Building,
            message: m.to_string(),
        });
    };
    copy_source(from, root).map_err(failed)?;
    let engine = line.engine(state);
    pin_flutter(&engine).map_err(failed)?;
    let tools = crate::run_api::toolchain(state, &engine.display().to_string())?;
    let android = engine.join("android");
    let ctx = crate::run_api::context(state, &android.display().to_string(), "", group, tools)?;

    for_abis(&android, abis).map_err(failed)?;
    npm(&ctx, &engine, parts, line.own.as_ref(), sink)?;
    tumr_adapter_react_native::run_tool(
        &AdapterContext {
            project: root.to_path_buf(),
            ..ctx.clone()
        },
        "plugins",
        &["node", "flutter/get.mjs"],
        sink,
    )
    .map_err(failed)?;
    say("linking the modules");
    let standard = Contents::standard().modules.into_keys().collect();
    let (linked, own) = link(&ctx, &engine, parts, &standard)?;
    write_custom(&engine.join("custom"), line, (parts, abis), (&linked, &own)).map_err(failed)?;
    say("building the custom Mate");
    tumr_adapter_gradle::build(&ctx, "app", sink).map_err(|e| {
        let problems = crate::run_api::problems_of(&e);
        let mut err = failed(&e);
        err.data = Some(json!({ "problems": problems }));
        err
    })
}

/// OD-13: the release's source, once, checked against the pack.
fn download(state: &ApiState, r: &tumr_resolver::pack::MateSource) -> Result<PathBuf, RpcError> {
    let cache = state.data_root.join("cache").join("mate");
    std::fs::create_dir_all(&cache).map_err(failed)?;
    let short = &r.sha256[..12.min(r.sha256.len())];
    let folder = cache.join(format!("source-{short}"));
    if folder.join("package.json").is_file() {
        return Ok(folder);
    }
    let file = cache.join(format!("source-{short}.zip"));
    let http = tumr_installer::http::Http::new(tumr_installer::http::Policy::official())
        .map_err(failed)?;
    let go = AtomicBool::new(false);
    http.download(
        &r.url,
        &file,
        &tumr_installer::verify::Checksum::Sha256(r.sha256.clone()),
        Some(r.bytes),
        &mut |_, _| {},
        &go,
    )
    .map_err(|e| failed(format!("TUMR Mate's source was not downloaded: {e}")))?;
    let part = cache.join(format!("source-{short}.part"));
    let _ = std::fs::remove_dir_all(&part);
    tumr_installer::verify::extract_zip(&file, &part, true, &go).map_err(failed)?;
    std::fs::rename(&part, &folder).map_err(failed)?;
    let _ = std::fs::remove_file(&file);
    Ok(folder)
}

/// A package that is not from a registry: a module inside the person's own project.
fn own_folder(home: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(home).ok()?;
    let real = PathBuf::from(real.display().to_string().trim_start_matches(r"\\?\"));
    (!real.components().any(|c| c.as_os_str() == "node_modules")).then_some(real)
}

/// The modules in the versions the projects have, next to Mate's engines.
fn npm(
    ctx: &AdapterContext,
    engine: &Path,
    parts: &[Wanted],
    own: Option<&Own>,
    sink: &Sink,
) -> Result<(), RpcError> {
    let file = engine.join("package.json");
    let text = std::fs::read_to_string(&file).map_err(failed)?;
    let mut package: Value = serde_json::from_str(&text).map_err(failed)?;
    let mut copied = String::new();
    if let Some(o) = own {
        engines(ctx, engine, &mut package, o, sink)?;
    }
    for w in parts.iter().filter(|w| !w.part.flutter) {
        let asked = if let Some(from) = own_folder(&w.part.home) {
            let name = safe(&w.part.name);
            let to = engine.join("local").join(&name);
            let before = stamp(&to);
            copy_module(&from, &to).map_err(failed)?;
            if stamp(&to) != before {
                // npm keeps a copy with the same version
                let _ = std::fs::remove_dir_all(engine.join("node_modules").join(&w.part.name));
            }
            let _ = write!(copied, "{name}={:?};", stamp(&to));
            format!("file:local/{name}")
        } else {
            w.part.version.clone()
        };
        package["dependencies"][&w.part.name] = asked.into();
    }
    let new = serde_json::to_string_pretty(&package).map_err(failed)? + "\n";
    let marker = engine.join("node_modules").join(".tumr-mate");
    let want = format!("{new}{copied}");
    std::fs::write(&file, &new).map_err(failed)?;
    if std::fs::read_to_string(&marker).ok().as_deref() == Some(want.as_str()) {
        return Ok(());
    }
    if own.is_some() {
        // it names the standard Mate's versions; npm writes a new one
        let _ = std::fs::remove_file(engine.join("package-lock.json"));
    }
    npm_install(ctx, engine, sink)?;
    std::fs::write(&marker, want).map_err(failed)?;
    Ok(())
}

fn npm_install(ctx: &AdapterContext, engine: &Path, sink: &Sink) -> Result<(), RpcError> {
    let mut here = ctx.clone();
    here.project = engine.to_path_buf();
    tumr_adapter_react_native::run_tool(
        &here,
        "npm",
        &[
            "npm",
            "install",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--legacy-peer-deps",
            "--install-links",
        ],
        sink,
    )
    .map_err(failed)
}

/// AP-31: Mate's packages in the versions that go with the project's React Native. Expo's own
/// package names them, so it comes first.
fn engines(
    ctx: &AdapterContext,
    engine: &Path,
    package: &mut Value,
    own: &Own,
    sink: &Sink,
) -> Result<(), RpcError> {
    let base = json!({ "react": own.react, "react-native": own.react_native, "expo": own.expo });
    let list = engine.join("node_modules/expo/bundledNativeModules.json");
    let marker = engine.join("node_modules").join(".tumr-engines");
    if std::fs::read_to_string(&marker).ok() != Some(base.to_string()) {
        let mut first = package.clone();
        first["dependencies"].clone_from(&base);
        let text = serde_json::to_string_pretty(&first).map_err(failed)?;
        std::fs::write(engine.join("package.json"), text).map_err(failed)?;
        let _ = std::fs::remove_file(engine.join("package-lock.json"));
        npm_install(ctx, engine, sink)?;
        std::fs::write(&marker, base.to_string()).map_err(failed)?;
    }
    let text = std::fs::read_to_string(&list).map_err(failed)?;
    let fits: BTreeMap<String, String> = serde_json::from_str(&text).map_err(failed)?;
    // the libraries' C++ is generated by it; npm may put another version where they look first
    package["dependencies"]["@react-native/codegen"] = own.react_native.clone().into();
    if let Some(all) = package["dependencies"].as_object_mut() {
        for (name, version) in all.iter_mut() {
            let of = match name.as_str() {
                "react" | "react-dom" => Some(&own.react),
                "react-native" => Some(&own.react_native),
                "expo" => Some(&own.expo),
                other => fits.get(other),
            };
            if let Some(v) = of {
                *version = v.clone().into();
            }
        }
    }
    Ok(())
}

/// Copies a module of the person's project without what its builds made.
fn copy_module(from: &Path, to: &Path) -> std::io::Result<()> {
    const SKIP: &[&str] = &[
        "node_modules",
        "build",
        ".cxx",
        ".gradle",
        "ios",
        "example",
        ".git",
    ];
    if to.is_dir() {
        std::fs::remove_dir_all(to)?;
    }
    let mut open = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((from, to)) = open.pop() {
        std::fs::create_dir_all(&to)?;
        for e in std::fs::read_dir(&from)?.flatten() {
            let name = e.file_name();
            let kind = e.file_type()?;
            if kind.is_dir() {
                if !SKIP.iter().any(|s| name == *s) {
                    open.push((e.path(), to.join(&name)));
                }
            } else if kind.is_file() {
                std::fs::copy(e.path(), to.join(&name))?;
            }
        }
    }
    Ok(())
}

/// A number that changes with the files of a folder.
fn stamp(folder: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    fn walk(d: &Path, h: &mut std::collections::hash_map::DefaultHasher) {
        let mut all: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        all.sort_by_key(std::fs::DirEntry::file_name);
        for e in all {
            e.file_name().hash(h);
            if e.path().is_dir() {
                walk(&e.path(), h);
            } else {
                std::fs::read(e.path()).unwrap_or_default().hash(h);
            }
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    folder.is_dir().then(|| {
        walk(folder, &mut h);
        h.finish()
    })
}

fn safe(name: &str) -> String {
    name.trim_start_matches('@').replace(
        |c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '.',
        "_",
    )
}

/// A module as React Native's own tools describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Linked {
    name: String,
    dir: String,
    /// Kotlin: `com.x.YPackage` and how one is made.
    import: String,
    instance: String,
    /// Its generated C++ library.
    library: Option<String>,
    components: Vec<String>,
    cmake: Option<String>,
    /// A module written in C++ only: header, `CMake` target, `CMake` file.
    cxx: Option<(String, String, String)>,
}

impl Linked {
    /// Whether it has C++ of its own; else all of it is generated.
    fn has_own_cmake(&self) -> bool {
        self.cmake
            .as_ref()
            .is_some_and(|c| !c.contains("build/generated/source/codegen"))
    }
}

fn linked(config: &Value, wanted: &[&str]) -> Vec<Linked> {
    let all = config["dependencies"].as_object();
    all.into_iter()
        .flatten()
        .filter(|(n, _)| wanted.contains(&n.as_str()))
        .filter_map(|(name, d)| {
            let a = d["platforms"]["android"].as_object()?;
            let s = |k: &str| {
                a.get(k)
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .map(|t| t.replace('\\', "/"))
            };
            Some(Linked {
                name: name.clone(),
                dir: s("sourceDir")?,
                import: s("packageImportPath").unwrap_or_default(),
                instance: s("packageInstance").unwrap_or_default(),
                library: s("libraryName"),
                components: a
                    .get("componentDescriptors")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.as_str().map(str::to_string))
                    .collect(),
                cmake: s("cmakeListsPath"),
                cxx: s("cxxModuleHeaderName")
                    .zip(s("cxxModuleCMakeListsModuleName"))
                    .zip(s("cxxModuleCMakeListsPath"))
                    .map(|((h, m), p)| (h, m, p)),
            })
        })
        .collect()
}

/// How long the list of modules may take; a second or two, longer on a busy disk.
const LISTING: std::time::Duration = std::time::Duration::from_secs(180);

/// The output of a tool that must end by itself.
fn finish(
    child: std::process::Child,
    limit: std::time::Duration,
) -> Result<std::process::Output, RpcError> {
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output()));
    if let Ok(out) = rx.recv_timeout(limit) {
        return out.map_err(failed);
    }
    let _ = std::process::Command::new("taskkill")
        .args(["/pid", &pid.to_string(), "/t", "/f"])
        .output();
    Err(failed("the modules were not listed in time; try again"))
}

fn link(
    ctx: &AdapterContext,
    engine: &Path,
    parts: &[Wanted],
    // what Mate links by itself; only its version changes
    standard: &std::collections::BTreeSet<String>,
) -> Result<(Vec<Linked>, Vec<Linked>), RpcError> {
    // Expo's own modules are linked by Expo's Gradle plugin
    let modules: Vec<&str> = parts
        .iter()
        .filter(|w| !w.part.flutter)
        .map(|w| w.part.name.as_str())
        .filter(|n| {
            let home = engine.join("node_modules").join(n);
            !standard.contains(*n) && !home.join("expo-module.config.json").is_file()
        })
        .collect();
    let script =
        engine.join("node_modules/expo-modules-autolinking/bin/expo-modules-autolinking.js");
    let out = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "node"])
        .arg(&script)
        .args(["react-native-config", "--platform", "android", "--json"])
        .current_dir(engine)
        .envs(&ctx.env)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let out = finish(out, LISTING)?;
    let config: Value = serde_json::from_slice(&out.stdout).map_err(|_| {
        failed(format!(
            "the modules could not be read: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    })?;
    let found = linked(&config, &modules);
    let left: Vec<&str> = modules
        .into_iter()
        .filter(|m| !found.iter().any(|l| l.name == *m))
        .collect();
    if left.is_empty() {
        // Expo's own package is in every Mate by hand
        let own: Vec<&str> = standard
            .iter()
            .map(String::as_str)
            .filter(|n| *n != "expo")
            .collect();
        Ok((found, linked(&config, &own)))
    } else {
        Err(failed(format!(
            "{} cannot be added to TUMR Mate; run the project as its own app",
            left.join(", ")
        )))
    }
}

/// The name React Native's Gradle plugin gives a module; modules name each other by it.
fn gradle_name(name: &str) -> String {
    let plain = name.replace(['~', '*', '!', '\'', '(', ')'], "_");
    match plain.strip_prefix('@').and_then(|n| n.split_once('/')) {
        Some((scope, rest)) => format!("{scope}_{rest}"),
        None => plain,
    }
}

/// `package` and `pluginClass` of a Flutter plugin for Android.
fn plugin_class(home: &Path) -> Option<String> {
    let text = std::fs::read_to_string(home.join("pubspec.yaml")).ok()?;
    let mut inside = false;
    let (mut package, mut class) = (None, None);
    let mut depth = 0;
    for l in text.lines() {
        let plain = l.split('#').next().unwrap_or_default();
        let indent = plain.len() - plain.trim_start().len();
        let t = plain.trim();
        if t == "android:" && indent >= 4 {
            (inside, depth) = (true, indent);
            continue;
        }
        if inside && !t.is_empty() && indent <= depth {
            inside = false;
        }
        if inside {
            let value = |k: &str| {
                t.strip_prefix(k)
                    .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
            };
            package = package.or_else(|| value("package:"));
            class = class.or_else(|| value("pluginClass:"));
        }
    }
    Some(format!("{}.{}", package?, class.filter(|c| c != "none")?))
}

/// What `settings.gradle`, `app/build.gradle.kts`, `CMakeLists.txt` and the engines read.
fn write_custom(
    to: &Path,
    line: &Line,
    (parts, abis): (&[Wanted], &[String]),
    // the added modules, and the ones every Mate has
    (modules, own): (&[Linked], &[Linked]),
) -> std::io::Result<()> {
    let plugins: Vec<&Part> = parts
        .iter()
        .map(|w| &w.part)
        .filter(|p| p.flutter)
        .collect();
    // Mate lists its own by itself, also in another version
    let standard = Contents::standard().modules;
    let new: Vec<&Part> = plugins
        .iter()
        .filter(|p| !standard.contains_key(&p.key()))
        .copied()
        .collect();
    let path = |p: &Path| p.display().to_string().replace('\\', "/");
    let names: BTreeMap<String, &str> = parts
        .iter()
        .map(|w| (w.part.key(), w.part.version.as_str()))
        .collect();
    let list = json!({
        "package": line.package, "name": line.label, "names": names, "abis": abis,
        "reactNative": modules.iter().map(|m| json!({
            "name": m.name, "project": gradle_name(&m.name), "dir": m.dir, "library": m.library,
        })).collect::<Vec<_>>(),
        "flutter": plugins.iter().map(|p| json!({
            "name": p.name, "project": format!("flutter-{}", p.name), "dir": path(&p.home.join("android")),
        })).collect::<Vec<_>>(),
    });
    let all: Vec<Linked> = own.iter().chain(modules).cloned().collect();
    let kotlin = to.join("kotlin/com/tumr/mate/engine");
    std::fs::create_dir_all(&kotlin)?;
    std::fs::create_dir_all(to.join("jni"))?;
    let put = |file: PathBuf, text: String| {
        // an unchanged file keeps its time, and Gradle its result
        if std::fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
            Ok(())
        } else {
            std::fs::write(file, text)
        }
    };
    put(to.join("parts.json"), serde_json::to_string_pretty(&list)?)?;
    put(kotlin.join("LinkedParts.kt"), kotlin_parts(&all, &new))?;
    // the wholly generated ones lie where the linker says, whatever their version calls them
    let replaced: Vec<&Linked> = own
        .iter()
        .filter(|m| parts.iter().any(|w| w.part.name == m.name) && !m.has_own_cmake())
        .collect();
    let (cmake, cpp) = cpp_parts(&all, &|m| {
        modules
            .iter()
            .chain(replaced.iter().copied())
            .any(|x| x.name == m.name)
    });
    let names: Vec<&str> = replaced.iter().map(|m| m.name.as_str()).collect();
    put(
        to.join("jni/replaced.cmake"),
        format!("set(MATE_REPLACED {})\n", names.join(" ")),
    )?;
    put(to.join("jni/parts.cmake"), cmake)?;
    put(to.join("jni/parts.cpp"), cpp)
}

fn kotlin_parts(modules: &[Linked], plugins: &[&Part]) -> String {
    let imports: Vec<String> = modules
        .iter()
        .filter(|m| !m.import.is_empty())
        .map(|m| m.import.trim_end_matches(';').to_string())
        .collect();
    let packages: Vec<&str> = modules
        .iter()
        .filter(|m| !m.instance.is_empty())
        .map(|m| m.instance.trim_start_matches("new ").trim_end_matches(';'))
        .collect();
    let classes: Vec<String> = plugins
        .iter()
        .filter_map(|p| plugin_class(&p.home))
        .map(|c| format!("{c}()"))
        .collect();
    format!(
        "package com.tumr.mate.engine\n\n{}\nimport com.facebook.react.ReactPackage\nimport io.flutter.embedding.engine.plugins.FlutterPlugin\n\n\
         /** Written by `tumr mate build`: the native parts of a person's projects. */\n\
         object LinkedParts {{\n  val reactPackages: List<ReactPackage> get() = listOf({})\n\n  \
         fun flutterPlugins(): List<FlutterPlugin> = listOf({})\n}}\n",
        imports.join("\n"),
        packages.join(", "),
        classes.join(", ")
    )
}

/// What React Native's Gradle plugin writes for an app: the C++ side of its modules. `added`: Mate's
/// `CMakeLists.txt` does not build it by itself.
fn cpp_parts(modules: &[Linked], added: &dyn Fn(&Linked) -> bool) -> (String, String) {
    let mut cmake = String::from("# written by `tumr mate build`\n");
    let (mut includes, mut providers, mut components) =
        (String::new(), String::new(), String::new());
    for (n, m) in modules.iter().enumerate() {
        if let Some(lib) = &m.library {
            let own = m.cmake.as_ref().filter(|_| m.has_own_cmake());
            if !added(m) {
                // in CMakeLists.txt, with its own C++ sources
            } else if let Some(file) = own {
                let folder = file.trim_end_matches("CMakeLists.txt");
                let _ = writeln!(
                    cmake,
                    "add_subdirectory(\"{folder}\" m{n})\ntarget_link_libraries(appmodules react_codegen_{lib})"
                );
            } else {
                // through copies: the whole path of a source is in its object's name
                let _ = writeln!(
                    cmake,
                    "add_react_native_library({lib} {}\n  SOURCES ${{GENERATED}}/*.cpp ${{GENERATED}}/${{COMPONENTS}}/{lib}/*.cpp\n  INCLUDES ${{GENERATED}} ${{GENERATED}}/${{COMPONENTS}}/{lib})",
                    m.name
                );
            }
            let _ = writeln!(includes, "#include <{lib}.h>");
            if !m.components.is_empty() {
                let _ = writeln!(
                    includes,
                    "#include <react/renderer/components/{lib}/ComponentDescriptors.h>"
                );
            }
            let _ = writeln!(
                providers,
                "  if (auto module = {lib}_ModuleProvider(name, params)) return module;"
            );
            for c in &m.components {
                // some libraries write one by hand and leave it out of the generated list
                let header = format!("<react/renderer/components/{lib}/{c}.h>");
                let _ = writeln!(
                    includes,
                    "#if __has_include({header})\n#include {header}\n#endif"
                );
                let _ = writeln!(
                    components,
                    "  registry->add(concreteComponentDescriptorProvider<{c}>());"
                );
            }
        }
        if let Some((header, target, file)) = &m.cxx {
            let folder = file.trim_end_matches("CMakeLists.txt");
            let _ = writeln!(
                cmake,
                "add_subdirectory(\"{folder}\" c{n})\ntarget_link_libraries(appmodules {target})"
            );
            let _ = writeln!(includes, "#include <{header}.h>");
            let _ = writeln!(
                providers,
                "  if (name == {header}::kModuleName) return std::make_shared<{header}>(params.jsInvoker);"
            );
        }
    }
    let cpp = format!(
        "// written by `tumr mate build`\n#include <ReactCommon/CallInvoker.h>\n#include <ReactCommon/JavaTurboModule.h>\n#include <ReactCommon/TurboModule.h>\n#include <jsi/jsi.h>\n#include <react/renderer/componentregistry/ComponentDescriptorProviderRegistry.h>\n{includes}\nnamespace facebook::react {{\n\nstd::shared_ptr<TurboModule> customModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params) {{\n{providers}  return nullptr;\n}}\n\nvoid registerCustomComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry> registry) {{\n{components}}}\n\n}}  // namespace facebook::react\n"
    );
    (cmake, cpp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, version: &str) -> Part {
        Part {
            name: name.into(),
            version: version.into(),
            home: PathBuf::new(),
            flutter: false,
        }
    }

    #[test]
    fn projects_share_a_part_in_the_newer_version() {
        let all = vec![
            (
                "a".to_string(),
                vec![part("web", "17.1.0"), part("svg", "15.0.0")],
            ),
            ("b".to_string(), vec![part("web", "17.2.0")]),
        ];
        let w = together(all).unwrap();
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].part.version, "17.2.0");
        assert_eq!(w[1].projects, ["a", "b"]);
    }

    #[test]
    fn a_project_with_its_own_react_native_gets_the_tools_near_it() {
        let own = |v: &str| Own {
            react_native: v.into(),
            react: "19.2.3".into(),
            expo: "~56.0.0".into(),
        };
        let l = Line::with(own("0.85.3"));
        assert_eq!(
            (l.name.as_str(), l.older.as_deref()),
            ("rn85", Some("sdk57"))
        );
        assert_eq!(l.package, "com.tumr.mate.customrn85");
        assert_eq!(Line::with(own("0.87.1")).older, None);
        assert!(!OWN_ENGINES.contains(&minor("0.89.1").unwrap()));
    }

    /// MATE-145: the versions the user guide states are the ones the code opens.
    #[test]
    fn the_stated_versions_are_the_ones_of_the_code() {
        let file = include_str!("../../../knowledge-pack/versions.json");
        let all: serde_json::Value = serde_json::from_str(file).unwrap();
        let mate = |id: &str| {
            let list = all["frameworks"].as_array().unwrap();
            list.iter().find(|f| f["id"] == id).unwrap()["mate"].clone()
        };
        let line = |v: &str, parts: usize| v.split('.').take(parts).collect::<Vec<_>>().join(".");
        let standards = tumr_mate::check::Contents::standards();
        let (mut expo, mut native) = (Vec::new(), Vec::new());
        for (_, c) in &standards {
            native.push(line(&c.react_native, 2));
            expo.push(line(&c.modules["expo"], 1));
        }
        assert_eq!(mate("expo")["direct"], serde_json::json!(expo));
        assert_eq!(mate("react-native")["direct"], serde_json::json!(native));
        assert_eq!(
            mate("flutter")["direct"],
            serde_json::json!([tumr_installer::catalog::MATE_FLUTTER])
        );
        let built = mate("react-native")["built"].clone();
        let of = |i: usize| minor(&format!("{}.0", built[i].as_str().unwrap())).unwrap();
        assert!(OWN_ENGINES.contains(&of(0)) && OWN_ENGINES.contains(&of(1)));
        assert_eq!(of(0), *OWN_ENGINES.start());
        for sdk in mate("expo")["built"].as_array().unwrap() {
            let sdk: u32 = sdk.as_str().unwrap().parse().unwrap();
            assert!(SDK_OF.iter().any(|(_, s)| *s == sdk), "SDK {sdk}");
        }
    }

    #[test]
    fn two_versions_that_exclude_each_other_are_named() {
        let all = vec![
            ("a".to_string(), vec![part("web", "16.0.0")]),
            ("b".to_string(), vec![part("web", "17.2.0")]),
        ];
        let e = together(all).unwrap_err();
        for t in ["a needs web 16.0.0", "b needs 17.2.0", "--only"] {
            assert!(e.contains(t), "{t} in {e}");
        }
    }

    #[test]
    fn the_cpp_side_is_written_like_react_natives() {
        let c = json!({ "dependencies": { "react-native-webview": { "platforms": { "android": {
            "sourceDir": "D:\\m\\android", "packageImportPath": "import com.x.WebPackage;",
            "packageInstance": "new WebPackage()", "libraryName": "WebSpec",
            "componentDescriptors": ["RNCWebViewComponentDescriptor"],
            "cmakeListsPath": "D:\\m\\android\\build\\generated\\source\\codegen\\jni\\CMakeLists.txt",
        } } }, "other": { "platforms": { "android": { "sourceDir": "x" } } } } });
        let l = linked(&c, &["react-native-webview"]);
        assert_eq!(l.len(), 1);
        let (cmake, cpp) = cpp_parts(&l, &|_| true);
        assert!(cmake.contains("add_react_native_library(WebSpec react-native-webview"));
        assert!(cpp.contains("WebSpec_ModuleProvider(name, params)"));
        assert!(cpp.contains("Provider<RNCWebViewComponentDescriptor>"));
        let k = kotlin_parts(&l, &[]);
        assert!(k.contains("import com.x.WebPackage\n"));
        assert!(k.contains("listOf(WebPackage())"));
        assert_eq!(gradle_name("@scope/a-b"), "scope_a-b");
    }
}
