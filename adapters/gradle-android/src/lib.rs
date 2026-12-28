//! Gradle Android adapter (ADP-002, Phase 3 step 3.2) — Kotlin and Java projects.
//!
//! * Build: the project's own wrapper (`gradlew.bat :<app>:assembleDebug --console=plain`) with
//!   the isolated environment and the resolver's JDK, through the Supervisor in the run's group:
//!   the Gradle daemon stays warm between builds and ends with the session.
//! * Output is read while Gradle runs: `> Task` lines become progress, compiler lines become
//!   [`Problem`]s with file and line (kotlinc, javac, AAPT), and Gradle's "What went wrong" becomes
//!   the failure summary.
//! * Install `adb install -r -t` (keeps app data), launch the launcher activity.
//! * Capabilities: incremental build only. No hot reload / restart outside Android Studio, so a
//!   reload is always a full (incremental) rebuild + reinstall + relaunch.

mod unit_tests;

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tumr_adapter::problems::{gradle_failure, parse_line};
use tumr_adapter::signing;
use tumr_adapter::{
    Adapter, AdapterContext, AdapterError, Built, Capabilities, Event, Framework, Issue, Phase,
    PreviewHost, PreviewProject, Problem, ReloadKind, RunningApp, Severity, Sink,
};
use tumr_supervisor::{ProcessSpec, RunState};

/// Longest build the adapter waits for (cold builds download Gradle + dependencies).
pub const BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Default, Clone, Copy)]
pub struct GradleAndroid;

/// The application module: a sub-folder whose build file applies `com.android.application`.
#[must_use]
pub fn app_module(root: &Path) -> Option<String> {
    app_modules(root).into_iter().next()
}

/// TB-02: every application module, `app` first, then by name.
#[must_use]
pub fn app_modules(root: &Path) -> Vec<String> {
    let has_app_plugin = |dir: &Path| {
        ["build.gradle.kts", "build.gradle"].iter().any(|f| {
            std::fs::read_to_string(dir.join(f)).is_ok_and(|t| {
                t.contains("com.android.application") || t.contains("android.application")
            })
        })
    };
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    let mut v: Vec<String> = dirs
        .into_iter()
        .filter(|d| has_app_plugin(d))
        .filter_map(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    if let Some(i) = v.iter().position(|m| m == "app") {
        let app = v.remove(i);
        v.insert(0, app);
    }
    v
}

/// TB-02: the module to build: the one chosen (`tumr run --module`), else [`app_module`].
/// Also returns the other application modules, so the run can name them.
///
/// # Errors
/// The chosen module is not an application module of the project (the message lists them).
pub fn choose_module(ctx: &AdapterContext) -> Result<(String, Vec<String>), AdapterError> {
    pick_module(app_modules(&ctx.project), ctx.module.as_deref())
}

fn pick_module(
    all: Vec<String>,
    chosen: Option<&str>,
) -> Result<(String, Vec<String>), AdapterError> {
    let pick = match chosen {
        Some(m) if all.iter().any(|a| a == m) => m.to_string(),
        Some(m) => {
            return Err(AdapterError::Missing(format!(
                "'{m}' is not an app module of this project (app modules: {}); choose one with `tumr run --module <name>`",
                if all.is_empty() { "none".into() } else { all.join(", ") }
            )))
        }
        None => all.first().cloned().unwrap_or_else(|| "app".into()),
    };
    let others = all.into_iter().filter(|m| *m != pick).collect();
    Ok((pick, others))
}

/// Newest `.apk` in `<module>/build/outputs/apk/debug`.
#[must_use]
pub fn debug_apk(root: &Path, module: &str) -> Option<PathBuf> {
    let dir = root
        .join(module)
        .join("build")
        .join("outputs")
        .join("apk")
        .join("debug");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("apk")))
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

/// Folders that are output, caches or tools, never inputs of the app's build.
const NOT_INPUTS: &[&str] = &[
    "build",
    ".gradle",
    ".cxx",
    ".kotlin",
    ".idea",
    ".git",
    "node_modules",
    ".dart_tool",
];

/// Newest modification time of the files below `dir` (output and cache folders skipped).
fn newest_input(dir: &Path, depth: usize, budget: &mut usize) -> Option<std::time::SystemTime> {
    let mut best = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        if *budget == 0 {
            return Some(std::time::SystemTime::now()); // too many files to be sure: rebuild
        }
        *budget -= 1;
        let name = e.file_name();
        if name
            .to_str()
            .is_some_and(|n| NOT_INPUTS.contains(&n) || n == "local.properties")
        {
            continue;
        }
        let Ok(t) = e.file_type() else { continue };
        let m = if t.is_dir() {
            if depth == 0 {
                continue;
            }
            newest_input(&e.path(), depth - 1, budget)
        } else {
            e.metadata().and_then(|m| m.modified()).ok()
        };
        if m > best {
            best = m;
        }
    }
    best
}

/// AUD-P1-45: the debug APK when nothing it is built from changed since it was built: the
/// Gradle project below `root` and the `extra` files (React Native: `package.json` and the lock
/// file, whose native modules go into the APK). A device switch then installs it instead of a
/// Gradle build (30–45 s measured), as the Flutter adapter already does.
#[must_use]
pub fn up_to_date_apk(
    root: &Path,
    module: &str,
    extra: &[PathBuf],
    key: Option<&str>,
) -> Option<PathBuf> {
    let apk = debug_apk(root, module)?;
    // TB-16: only the start of TUMR's last successful build covers every input it saw: a file
    // saved while it ran is older than the finished APK but may not be in it. And the APK must
    // be the one that build produced: one built by hand (another app id, POC-17) is not reused.
    let stamp = stamp_path(&apk);
    if std::fs::read_to_string(&stamp).ok()? != apk_identity(&apk, key)? {
        return None;
    }
    let built = std::fs::metadata(&stamp).and_then(|m| m.modified()).ok()?;
    let mut budget = 60_000;
    let tree = newest_input(root, 24, &mut budget)?; // TB-59: packages lie deep
    let files = extra
        .iter()
        .filter_map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
        .max();
    (tree <= built && files.is_none_or(|t| t <= built)).then_some(apk)
}

/// OPT-117: puts the debug APK for the device's CPU type back in its place, when an earlier build
/// made one; [`up_to_date_apk`] then decides about it as about any other.
pub fn apk_of_cpu(root: &Path, module: &str, cpu: &str, fits: impl Fn(&Path) -> bool) -> bool {
    debug_apk(root, module).is_some_and(|apk| {
        let build = root.join(module).join("build");
        tumr_adapter::per_cpu::bring_back(&apk, &[STAMP], &build, cpu, fits)
    })
}

/// The file next to the APK whose time is the start of the last successful build.
fn stamp_path(apk: &Path) -> PathBuf {
    apk.with_file_name(STAMP)
}
const STAMP: &str = ".tumr-built";

/// Which APK file a build left: its size and time of writing (TB-16).
/// TB-25: and the signing key chosen for it, so that another choice builds again.
fn apk_identity(apk: &Path, key: Option<&str>) -> Option<String> {
    let m = std::fs::metadata(apk).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let key = key.map_or_else(String::new, |k| format!(" {k}"));
    Some(format!("{} {}{key}", m.len(), t.as_nanos()))
}

/// Records that the build that started at `started` produced `apk` (AUD-P1-45, TB-16): the
/// stamp's time is the start, its content the APK it left.
fn stamp(apk: &Path, started: std::time::SystemTime, key: Option<&str>) {
    let p = stamp_path(apk);
    let Some(id) = apk_identity(apk, key) else {
        return;
    };
    if std::fs::write(&p, id).is_ok() {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&p) {
            let _ = f.set_modified(started);
        }
    }
}

/// What a Gradle log line means for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    Task(String),
    Problem(Problem),
    Other,
}

#[must_use]
pub fn classify(line: &str, root: &Path) -> LineKind {
    if let Some(t) = line.strip_prefix("> Task ") {
        return LineKind::Task(t.split_whitespace().next().unwrap_or(t).to_string());
    }
    parse_line(line, root).map_or(LineKind::Other, LineKind::Problem)
}

impl Adapter for GradleAndroid {
    fn id(&self) -> &'static str {
        "gradle-android"
    }
    fn display_name(&self) -> &'static str {
        "Android (Kotlin / Java, Gradle)"
    }
    fn frameworks(&self) -> &'static [Framework] {
        &[Framework::AndroidNative]
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            hot_reload: false,
            hot_restart: false,
            incremental_build: true,
            structured_build_events: false,
        }
    }

    fn validate(&self, ctx: &AdapterContext) -> Vec<Issue> {
        let mut v = Vec::new();
        let root = &ctx.project;
        if !root.join("gradlew.bat").is_file() {
            v.push(Issue {
                message: "the project has no Gradle wrapper (gradlew.bat)".into(),
                fix: "add the wrapper (`gradle wrapper`) or create the project with Android Studio / `android create`".into(),
            });
        } else if !root
            .join("gradle")
            .join("wrapper")
            .join("gradle-wrapper.jar")
            .is_file()
        {
            v.push(Issue {
                message: "gradle/wrapper/gradle-wrapper.jar is missing".into(),
                fix: "restore the wrapper files from version control".into(),
            });
        }
        if app_module(root).is_none() {
            v.push(Issue {
                message: "no module applies com.android.application".into(),
                fix: "open the folder that contains the app module".into(),
            });
        }
        match &ctx.jdk_home {
            Some(j) if j.join("bin").join("java.exe").is_file() => {}
            _ => v.push(Issue {
                message: "no JDK selected for the build".into(),
                fix: "run `tumr install` for this project".into(),
            }),
        }
        if tumr_device::app::find_aapt2(&ctx.sdk).is_none() {
            v.push(Issue {
                message: "Android build-tools are not installed".into(),
                fix: "run `tumr install` for this project".into(),
            });
        }
        v
    }

    /// Sources, resources and build scripts need a (incremental) rebuild.
    fn change_kind(&self, rel: &str) -> Option<ReloadKind> {
        let ext = rel.rsplit('.').next().unwrap_or("");
        let source = matches!(
            ext,
            "kt" | "kts"
                | "java"
                | "xml"
                | "gradle"
                | "toml"
                | "properties"
                | "pro"
                | "json"
                | "png"
                | "webp"
                | "jpg"
                | "ttf"
        ) || rel.contains("/src/");
        source.then_some(ReloadKind::Full)
    }

    fn build(&self, ctx: &AdapterContext, sink: &Sink) -> Result<Built, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let module = named_module(ctx, sink)?;
        let (apk, reused) = build_or_reuse(ctx, &module, sink)?;
        Ok(Built { apk, reused })
    }

    fn build_release(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<Vec<PathBuf>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        build_release(ctx, &named_module(ctx, sink)?, sink)
    }

    fn test(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<tumr_adapter::testing::Tested, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        unit_tests::run(ctx, sink)
    }

    fn start(&self, ctx: &AdapterContext, sink: Sink) -> Result<Box<dyn RunningApp>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let module = named_module(ctx, &sink)?;
        let (apk, reused) = build_or_reuse(ctx, &module, &sink)?;
        let package = install(ctx, &apk, &sink)?;
        launch(ctx, &package, &sink)?;
        if reused {
            warm_up(ctx, &module, &package);
        }
        Ok(Box::new(GradleApp {
            ctx: ctx.clone(),
            module,
            package,
        }))
    }

    /// The app is built as for a run and opened from its APK, without installing it.
    fn preview(
        &self,
        ctx: &AdapterContext,
        host: Arc<dyn PreviewHost>,
        sink: Sink,
    ) -> Result<Box<dyn RunningApp>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let module = named_module(ctx, &sink)?;
        let (apk, reused) = build_or_reuse(ctx, &module, &sink)?;
        let app = GradlePreview {
            ctx: ctx.clone(),
            module,
            host,
        };
        app.open(&apk, &sink)?;
        if reused {
            warm_up(ctx, &app.module, app.host.package());
        }
        Ok(Box::new(app))
    }
}

/// How long a project may take from its start to its first picture.
const SHOWN: Duration = Duration::from_secs(60);

/// A Kotlin or Java project inside TUMR Mate.
#[derive(Debug)]
struct GradlePreview {
    ctx: AdapterContext,
    module: String,
    host: Arc<dyn PreviewHost>,
}

impl GradlePreview {
    fn open(&self, apk: &Path, sink: &Sink) -> Result<(), AdapterError> {
        let project = PreviewProject {
            file: Some(apk.to_path_buf()),
            ..PreviewProject::default()
        };
        self.host.open(&project, sink)?;
        self.host.wait_shown(SHOWN);
        Ok(())
    }
}

impl RunningApp for GradlePreview {
    fn package(&self) -> &str {
        self.host.package()
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        // `restart` opens the build that is there; every change needs a new one
        let apk = if kind == ReloadKind::Full {
            sink(Event::Phase {
                phase: Phase::Reloading,
                message: "full reload: incremental build, then the project opens again".into(),
            });
            build(&self.ctx, &self.module, sink)?
        } else {
            build_or_reuse(&self.ctx, &self.module, sink)?.0
        };
        let built = start.elapsed();
        self.open(&apk, sink)?;
        let took = start.elapsed();
        sink(Event::Log {
            line: format!(
                "the build took {:.1} s, sending and opening {:.1} s",
                built.as_secs_f64(),
                took.saturating_sub(built).as_secs_f64()
            ),
        });
        sink(Event::Reloaded {
            kind,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        if self.host.still_open() {
            return Ok(());
        }
        let (apk, _) = build_or_reuse(&self.ctx, &self.module, sink)?;
        self.open(&apk, sink)
    }

    fn is_alive(&mut self) -> bool {
        self.host.is_open()
    }

    fn stop(self: Box<Self>) {
        self.host.close();
    }
}

/// The module to build; says so when the project has more than one.
fn named_module(ctx: &AdapterContext, sink: &Sink) -> Result<String, AdapterError> {
    let (module, others) = choose_module(ctx)?;
    if !others.is_empty() {
        sink(Event::Log {
            line: format!(
                "building the app module '{module}'; other app modules: {} (choose one with `--module <name>`)",
                others.join(", ")
            ),
        });
    }
    Ok(module)
}

/// AUD-P1-45: nothing changed since the last build (a device switch): that APK, else a build.
/// The second value: whether it was reused.
fn build_or_reuse(
    ctx: &AdapterContext,
    module: &str,
    sink: &Sink,
) -> Result<(PathBuf, bool), AdapterError> {
    let choice = signing::build_choice(&ctx.env);
    if let Some(apk) = up_to_date_apk(&ctx.project, module, &[], choice.as_deref()) {
        sink(Event::Phase {
            phase: Phase::Building,
            message: format!(
                "reusing {} (nothing changed since it was built)",
                apk.display()
            ),
        });
        return Ok((apk, true));
    }
    Ok((build(ctx, module, sink)?, false))
}

/// #56: javac's "cannot find symbol" names the symbol three lines later (after the source line
/// and the caret): `  symbol:   method parseDoubl(String)`. Such a problem is held for up to
/// three lines so the symbol can be added to its message.
type Held = Option<(Problem, u8)>;

fn publish(p: Problem, sink: &Sink, problems: &mut Vec<Problem>) {
    if !problems.contains(&p) {
        sink(Event::Problem(p.clone()));
        problems.push(p);
    }
}

/// Sends a held javac problem as it is (no symbol line came).
fn flush_held(held: &mut Held, sink: &Sink, problems: &mut Vec<Problem>) {
    if let Some((p, _)) = held.take() {
        publish(p, sink, problems);
    }
}

fn emit_line(
    line: &str,
    root: &Path,
    sink: &Sink,
    problems: &mut Vec<Problem>,
    tasks: &mut u32,
    held: &mut Held,
) {
    if let Some((p, n)) = held.as_mut() {
        if let Some(sym) = line.trim().strip_prefix("symbol:") {
            p.message = format!("{}: {}", p.message.trim_end(), sym.trim());
            flush_held(held, sink, problems);
            return;
        }
        *n += 1;
        if *n >= 3 || !matches!(classify(line, root), LineKind::Other) {
            flush_held(held, sink, problems);
        }
    }
    match classify(line, root) {
        LineKind::Task(t) => {
            *tasks += 1;
            sink(Event::Phase {
                phase: Phase::Building,
                message: t,
            });
        }
        LineKind::Problem(p) if p.source == "javac" && p.message.trim() == "cannot find symbol" => {
            *held = Some((p, 0));
        }
        LineKind::Problem(p) => publish(p, sink, problems),
        LineKind::Other => {}
    }
}

/// `gradlew :<module>:assembleDebug` as a supervised process of the run's group.
fn gradle_spec(
    ctx: &AdapterContext,
    module: &str,
    goal: Goal,
    extra: &[String],
    name: &str,
    log: &Path,
) -> ProcessSpec {
    let mut spec = ProcessSpec::new(name, ctx.project.join("gradlew.bat"), log).args(
        [
            "--console=plain".into(),
            // reuse the configured task graph: a no-change build skips ~10 s of configuration
            "--configuration-cache".into(),
            "--configuration-cache-problems=warn".into(),
            // EXPO-007: reuse task outputs across clean builds and projects (Kotlin of the Expo
            // modules, resources); a clean sample-expo build went from 96 s to 50 s
            "--build-cache".into(),
            // TB-34: SDK parts come only through TUMR's plan (size and licence shown first);
            // the Android Gradle plugin does not download any by itself
            "-Pandroid.builder.sdkDownload=false".into(),
        ]
        .into_iter()
        .chain(match goal {
            Goal::Debug => signing::icon_args(&ctx.env, &ctx.log_dir),
            Goal::Release | Goal::Tests => Vec::new(),
        })
        .chain(goal.tasks(module))
        .chain(extra.iter().cloned()),
    );
    spec.env.clone_from(&ctx.env);
    if let Some(j) = &ctx.jdk_home {
        spec.env.insert("JAVA_HOME".into(), j.display().to_string());
    }
    spec.env
        .insert("ANDROID_HOME".into(), ctx.sdk.display().to_string());
    spec.env
        .insert("ANDROID_SDK_ROOT".into(), ctx.sdk.display().to_string());
    // TB-41: the Android Gradle plugin before 7.0 ignores ANDROID_USER_HOME and used the user's
    // own `%USERPROFILE%\.android` (its debug key signed the APK, checked 2026-12-19)
    if let Some(home) = legacy_sdk_home(ctx) {
        spec.env
            .insert("ANDROID_SDK_HOME".into(), home.display().to_string());
    }
    tumr_adapter::heap::fit(&mut spec.env, &ctx.project, &ctx.log_dir); // OPT-141
    spec.cwd = Some(ctx.project.clone());
    // TB-40: in the project's tools group, so the Gradle daemon it starts stays warm when the
    // same project runs again; the process name keeps the run's group, so cancelling the run
    // (`stop_members`) still ends this build
    spec.group = Some(ctx.tools_group.clone());
    spec
}

/// TB-41: the major version of the Android Gradle plugin a project declares in a build script
/// (`com.android.tools.build:gradle:4.2.2`), the form old projects use.
#[must_use]
pub fn agp_major(project: &Path) -> Option<u32> {
    let mut files = vec![
        project.join("build.gradle"),
        project.join("build.gradle.kts"),
    ];
    files.extend(app_module(project).into_iter().flat_map(|m| {
        [
            project.join(&m).join("build.gradle"),
            project.join(&m).join("build.gradle.kts"),
        ]
    }));
    files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .find_map(|t| {
            let at = t.find("com.android.tools.build:gradle:")?
                + "com.android.tools.build:gradle:".len();
            t[at..].split(['.', '\'', '"']).next()?.trim().parse().ok()
        })
}

/// TB-41: for plugins before 7.0, `ANDROID_SDK_HOME` points at a folder whose `.android` is a
/// junction to TUMR's own `ANDROID_USER_HOME`, so old and new plugins use the same, isolated
/// debug key. Newer plugins never get it: with both set they stop on differing paths.
fn legacy_sdk_home(ctx: &AdapterContext) -> Option<PathBuf> {
    if agp_major(&ctx.project)? >= 7 {
        return None;
    }
    let user_home = PathBuf::from(ctx.env.get("ANDROID_USER_HOME")?);
    let home = user_home.parent()?.join("agp-legacy-home");
    let link = home.join(".android");
    let points_here = std::fs::canonicalize(&link)
        .ok()
        .zip(std::fs::canonicalize(&user_home).ok())
        .is_some_and(|(a, b)| a == b);
    if !points_here {
        std::fs::create_dir_all(&home).ok()?;
        let _ = std::fs::remove_dir(&link); // an old link only, never files
        let ok = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&user_home)
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            return None;
        }
    }
    Some(home)
}

/// EXPO-007: shown before a project's first native build.
pub const FIRST_BUILD_NOTE: &str = "First native build of this project: it takes several minutes once (Gradle downloads the dependencies and compiles the native libraries); later builds take seconds.";

/// TB-08: the same for a project without C/C++ code of its own.
pub const FIRST_BUILD_NOTE_PLAIN: &str = "First build of this project: it takes longer once (Gradle downloads the dependencies); later builds take seconds.";

/// TB-08: the note that fits the project: native libraries are named only when the build
/// compiles some (React Native and Expo, or the app module's own `CMake` or `ndk-build`).
#[must_use]
pub fn first_build_note(root: &Path, module: &str) -> &'static str {
    let dir = root.join(module);
    let own_native = dir.join("src").join("main").join("cpp").is_dir()
        || ["build.gradle.kts", "build.gradle"].iter().any(|f| {
            std::fs::read_to_string(dir.join(f)).is_ok_and(|t| t.contains("externalNativeBuild"))
        });
    let react_native = root.join("node_modules").is_dir()
        || root
            .parent()
            .is_some_and(|p| p.join("node_modules").is_dir());
    if own_native || react_native {
        FIRST_BUILD_NOTE
    } else {
        FIRST_BUILD_NOTE_PLAIN
    }
}

/// EXPO-007: has this module never been built here (no `<module>/build` folder)?
#[must_use]
pub fn first_build(root: &Path, module: &str) -> bool {
    !root.join(module).join("build").is_dir()
}

/// Longest wait for a warm-up build before a real build starts anyway.
const WARM_UP_WAIT: Duration = Duration::from_secs(180);

fn warm_up_name(ctx: &AdapterContext) -> String {
    format!("gradle-warm:{}", ctx.group)
}

/// ADP-002b: a run that reuses an unchanged APK never starts Gradle, so the first edit paid for
/// a cold Gradle daemon (45 s instead of 7 s on the Kotlin sample, 2026-11-19). This starts a
/// no-change build in the background (nothing is rebuilt: the APK is up to date) so the daemon
/// is warm by the time the user saves. OPT-127: it begins when Android is calm (the app that has
/// just opened needs the processors more), and not at all when the app is gone or is built then.
/// `package`: the app that shows the project.
pub fn warm_up(ctx: &AdapterContext, module: &str, package: &str) {
    // OPT-140, OPT-144: nobody asked for it, and a small PC needs its memory for the app, a
    // laptop its battery
    if tumr_device::pc::Pc::here().small() || tumr_device::pc::saving() {
        return;
    }
    let (ctx, module, package) = (ctx.clone(), module.to_string(), package.to_string());
    std::thread::spawn(move || {
        let (port, serial) = (ctx.device.adb.port, ctx.device.serial.clone());
        let wanted = || {
            !ctx.supervisor.is_running(&format!("gradle:{}", ctx.group))
                && tumr_device::app::pid(port, &serial, &package).is_some()
        };
        if tumr_device::load::wait_calm(port, &serial, tumr_device::load::LONGEST, wanted) {
            tumr_device::app::check_code_once(port, &serial, &package);
            start_warm_up(&ctx, &module);
        }
    });
}

fn start_warm_up(ctx: &AdapterContext, module: &str) {
    let name = warm_up_name(ctx);
    let log = ctx
        .log_dir
        .join(format!("gradle-warm-{}.log", ctx.group.replace(':', "-")));
    let mut spec = gradle_spec(ctx, module, Goal::Debug, &[], &name, &log);
    spec.restart = tumr_supervisor::RestartPolicy::Never;
    let _ = ctx.supervisor.start(spec);
}

/// OPT-140: longest wait of a build for an emulator that has just started.
const ANDROID_FIRST: Duration = Duration::from_secs(60);

/// OPT-140: right after its start the emulator takes half of an 8-core PC, and so does a build.
/// On a small PC they come one after the other.
fn wait_for_android(ctx: &AdapterContext, sink: &Sink) {
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    if !tumr_device::pc::Pc::here().small()
        || !serial.starts_with("emulator-")
        || !tumr_device::load::now(port, serial).is_some_and(tumr_device::load::Load::busy)
    {
        return;
    }
    sink(Event::Phase {
        phase: Phase::Building,
        message: "Android is still starting up; on this PC the build begins when it is calm".into(),
    });
    // the wait ends early when the run is cancelled: its device is asked again by the caller
    tumr_device::load::wait_calm(port, serial, ANDROID_FIRST, || true);
}

/// A real build waits for a running warm-up: started next to it, Gradle would find its only
/// daemon busy and start a second, cold one.
fn wait_for_warm_up(ctx: &AdapterContext, sink: &Sink) {
    let name = warm_up_name(ctx);
    let running = |ctx: &AdapterContext| {
        matches!(
            ctx.supervisor.status(&name).map(|s| s.state),
            Some(RunState::Running | RunState::Restarting)
        )
    };
    if !running(ctx) {
        return;
    }
    sink(Event::Phase {
        phase: Phase::Building,
        message: "Gradle is still starting up; the build follows".into(),
    });
    let start = Instant::now();
    while running(ctx) && start.elapsed() < WARM_UP_WAIT {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Runs `gradlew :<module>:assembleDebug` in `ctx.project`; returns the APK.
///
/// # Errors
/// The build failed (with the problems found) or could not start.
pub fn build(ctx: &AdapterContext, module: &str, sink: &Sink) -> Result<PathBuf, AdapterError> {
    build_with(ctx, module, &[], sink)
}

/// [`build`] with extra Gradle arguments (e.g. `-PreactNativeArchitectures=x86_64`).
///
/// # Errors
/// The build failed (with the problems found) or could not start.
pub fn build_with(
    ctx: &AdapterContext,
    module: &str,
    extra: &[String],
    sink: &Sink,
) -> Result<PathBuf, AdapterError> {
    build_goal(ctx, module, Goal::Debug, extra, sink)
}

/// TB-01: the release APK and AAB of a module, signed as its build script says.
///
/// # Errors
/// The build failed (with the problems found) or could not start.
pub fn build_release(
    ctx: &AdapterContext,
    module: &str,
    sink: &Sink,
) -> Result<Vec<PathBuf>, AdapterError> {
    let outputs = build_goal(ctx, module, Goal::Release, &[], sink)?;
    let files = release_files(&outputs);
    if files.is_empty() {
        return Err(AdapterError::Failed(format!(
            "the build succeeded but no release file is in {}",
            outputs.display()
        )));
    }
    Ok(files)
}

/// `apk/[flavour/]release/*.apk` and `bundle/[flavour]release/*.aab` under a module's outputs.
fn release_files(outputs: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u8, ext: &str, found: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, ext, found);
                }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext))
                && dir
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with("release"))
            {
                found.push(p);
            }
        }
    }
    let mut v = Vec::new();
    walk(&outputs.join("apk"), 3, "apk", &mut v);
    walk(&outputs.join("bundle"), 3, "aab", &mut v);
    v.sort();
    v
}

/// What Gradle builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    /// The debug APK, for a device.
    Debug,
    /// The release APK and AAB, for a store.
    Release,
    /// TB-77: unit tests; the tasks are the extra arguments ([`unit_tests`]).
    Tests,
}

impl Goal {
    fn tasks(self, module: &str) -> Vec<String> {
        match self {
            Self::Debug => vec![format!(":{module}:assembleDebug")],
            Self::Release => vec![
                format!(":{module}:assembleRelease"),
                format!(":{module}:bundleRelease"),
            ],
            Self::Tests => Vec::new(),
        }
    }
}

/// The debug APK, or the folder with the release files ([`release_files`]).
fn build_goal(
    ctx: &AdapterContext,
    module: &str,
    goal: Goal,
    extra: &[String],
    sink: &Sink,
) -> Result<PathBuf, AdapterError> {
    // TB-33: a project that once needed a short path builds through it from then on; a deep
    // project with C++ parts (React Native: `node_modules` next to `android`) at once
    let deep_native = ctx.project.display().to_string().len() > DEEP_NATIVE_PATH
        && ctx
            .project
            .parent()
            .is_some_and(|p| p.join("node_modules").is_dir());
    if let Some(short) = short_context(ctx, deep_native) {
        if deep_native {
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!(
                    "the project's folder is deep for Windows' 260-character limit; building through the short link {}",
                    short.project.display()
                ),
            });
        }
        return build_short(ctx, &short, module, goal, extra, sink);
    }
    match build_with_repair(ctx, module, goal, extra, sink) {
        // TB-33: Windows' 260-character limit broke the C++ build of a deep project: build
        // again through a short link to the same folder (nothing is copied or moved)
        Err(AdapterError::BuildFailed { summary, problems })
            if too_long_paths(&std::fs::read_to_string(gradle_log(ctx)).unwrap_or_default()) =>
        {
            let Some(short) = short_context(ctx, true) else {
                return Err(too_long_error(ctx, summary, problems));
            };
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!(
                    "the project's folder is too deep for Windows' 260-character limit; building through the short link {}",
                    short.project.display()
                ),
            });
            build_short(ctx, &short, module, goal, extra, sink).map_err(|e| match e {
                AdapterError::BuildFailed { summary, problems }
                    if too_long_paths(
                        &std::fs::read_to_string(gradle_log(&short)).unwrap_or_default(),
                    ) =>
                {
                    too_long_error(ctx, summary, problems)
                }
                e => e,
            })
        }
        r => r,
    }
}

/// [`build_once`], plus TB-17's repair of output a stopped build left behind.
fn build_with_repair(
    ctx: &AdapterContext,
    module: &str,
    goal: Goal,
    extra: &[String],
    sink: &Sink,
) -> Result<PathBuf, AdapterError> {
    match build_once(ctx, module, goal, extra, sink) {
        // TB-17: a build stopped halfway leaves half-written files that break every later build;
        // clear this module's intermediate files once and build again
        Err(AdapterError::BuildFailed { .. })
            if broken_output(&std::fs::read_to_string(gradle_log(ctx)).unwrap_or_default()) =>
        {
            let dir = ctx.project.join(module).join("build").join("intermediates");
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!(
                    "an earlier stopped build left broken files; clearing {} and building again",
                    dir.display()
                ),
            });
            let _ = std::fs::remove_dir_all(&dir);
            build_once(ctx, module, goal, extra, sink)
        }
        // OPT-141: TUMR's limit for Java was too small for this project
        Err(AdapterError::BuildFailed { .. })
            if tumr_adapter::heap::own_value_instead(
                ctx,
                &ctx.project,
                &std::fs::read_to_string(gradle_log(ctx)).unwrap_or_default(),
                sink,
            ) =>
        {
            build_once(ctx, module, goal, extra, sink)
        }
        r => r,
    }
}

/// TB-14: waits while the process `name` runs (up to `limit`); `waiting` is called once if it
/// does. Returns whether it waited.
pub fn wait_until_free(
    sup: &tumr_supervisor::Supervisor,
    name: &str,
    limit: Duration,
    waiting: impl FnOnce(),
) -> bool {
    let busy = || {
        matches!(
            sup.status(name).map(|s| s.state),
            Some(RunState::Running | RunState::Restarting)
        )
    };
    if !busy() {
        return false;
    }
    waiting();
    let start = Instant::now();
    while busy() && start.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

/// TB-33: deeper than this (the Gradle project's folder), React Native's C++ build passes
/// Windows' 260-character limit (measured: 121 characters built, 175 did not).
pub const DEEP_NATIVE_PATH: usize = 80;

/// TB-33: the build tools' words when a path went over Windows' 260 characters: Gradle's own
/// message, or `CMake`'s compiler test failing because `Ninja` could not create its folder.
#[must_use]
pub fn too_long_paths(log: &str) -> bool {
    log.contains("Filename longer than 260 characters")
        || (log.contains("ninja: error: mkdir(")
            && log.contains("compiler identification is unknown"))
}

/// TB-33: the short link for a project: `<TUMR's folder>\s\<hash>` pointing at the project's
/// root (the folder above `android` when it holds `package.json` or `pubspec.yaml`, so
/// `../node_modules` resolves too). `create`: make it when it does not exist yet. The context
/// it returns builds through the link.
fn short_context(ctx: &AdapterContext, create: bool) -> Option<AdapterContext> {
    if !cfg!(windows) {
        return None;
    }
    let base = ctx.sdk.parent()?.join("s");
    let parent = ctx.project.parent()?;
    let js_root = ["package.json", "pubspec.yaml"]
        .iter()
        .any(|f| parent.join(f).is_file());
    let (root, inner) = if js_root {
        (
            parent.to_path_buf(),
            ctx.project.file_name().map(PathBuf::from),
        )
    } else {
        (ctx.project.clone(), None)
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root.to_string_lossy().to_lowercase().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let link = base.join(format!("{:08x}", h & 0xffff_ffff));
    let points_here = std::fs::canonicalize(&link)
        .ok()
        .zip(std::fs::canonicalize(&root).ok())
        .is_some_and(|(a, b)| a == b);
    if !points_here {
        if !create {
            return None;
        }
        std::fs::create_dir_all(&base).ok()?;
        let _ = std::fs::remove_dir(&link); // an old link: removes the link only, never files
        let ok = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&root)
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            return None;
        }
    }
    let mut short = ctx.clone();
    short.project = inner.map_or(link.clone(), |i| link.join(i));
    Some(short)
}

/// Builds through the short link; the APK and problems name the real folder.
fn build_short(
    ctx: &AdapterContext,
    short: &AdapterContext,
    module: &str,
    goal: Goal,
    extra: &[String],
    sink: &Sink,
) -> Result<PathBuf, AdapterError> {
    let real = |p: PathBuf| {
        p.strip_prefix(&short.project)
            .map_or(p.clone(), |rest| ctx.project.join(rest))
    };
    build_with_repair(short, module, goal, extra, sink).map(real)
}

/// TB-33: what to tell when even the short link did not help.
fn too_long_error(
    ctx: &AdapterContext,
    summary: String,
    mut problems: Vec<Problem>,
) -> AdapterError {
    let p = Problem {
        severity: Severity::Error,
        message: format!(
            "The project's folder is too deep for Windows' 260-character path limit (the C++ build of a module failed): {}. Move the project to a shorter folder (for example D:\\Projects\\{}), or switch on Windows' long paths (Settings › System › For developers › Enable long paths; needs an administrator)",
            ctx.project.display(),
            ctx.project.parent().and_then(|p| p.file_name()).map_or("app".into(), |n| n.to_string_lossy().to_string())
        ),
        file: None,
        line: None,
        column: None,
        source: "gradle".into(),
    };
    problems.insert(0, p);
    AdapterError::BuildFailed { summary, problems }
}

/// TB-17: Gradle's words for output a stopped build left half-written.
#[must_use]
pub fn broken_output(log: &str) -> bool {
    log.contains("already contains entry") || log.contains("cannot overwrite")
}

fn gradle_log(ctx: &AdapterContext) -> PathBuf {
    ctx.log_dir
        .join(format!("gradle-{}.log", ctx.group.replace(':', "-")))
}

#[allow(clippy::too_many_lines)] // start, follow the log, judge the result
fn build_once(
    ctx: &AdapterContext,
    module: &str,
    goal: Goal,
    extra: &[String],
    sink: &Sink,
) -> Result<PathBuf, AdapterError> {
    let root = &ctx.project;
    let name = format!("gradle:{}", ctx.group);
    let log = gradle_log(ctx);
    // EXPO-007: say so when this is the project's first native build (it takes minutes, once)
    let first = first_build(root, module);
    let spec = gradle_spec(ctx, module, goal, extra, &name, &log);
    wait_for_warm_up(ctx, sink);
    wait_for_android(ctx, sink);
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!(
            "gradlew {}",
            if goal == Goal::Tests {
                extra.to_vec()
            } else {
                goal.tasks(module)
            }
            .join(" ")
        ),
    });
    if first {
        // a phase, not a log line: `tumr run`, the app and VS Code show phases
        sink(Event::Phase {
            phase: Phase::Building,
            message: first_build_note(root, module).into(),
        });
    }
    // TB-14: a build of this project already runs (the watcher's, after a save): wait for it
    // instead of failing with "already running"; this build then starts on its result
    if wait_until_free(&ctx.supervisor, &name, BUILD_TIMEOUT, || {
        sink(Event::Phase {
            phase: Phase::Building,
            message: "another build of this project is running; waiting for it".into(),
        });
    }) {
        sink(Event::Log {
            line: "the other build ended; building now".into(),
        });
    }
    let start = Instant::now();
    let started_at = std::time::SystemTime::now();
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start Gradle: {e}")))?;

    // follow the log while Gradle runs
    let (mut pos, mut pending, mut problems, mut tasks) = (0u64, String::new(), Vec::new(), 0u32);
    let mut held: Held = None;
    let read_new = |pos: &mut u64,
                    pending: &mut String,
                    problems: &mut Vec<Problem>,
                    tasks: &mut u32,
                    held: &mut Held| {
        let Ok(mut f) = std::fs::File::open(&log) else {
            return;
        };
        if f.seek(SeekFrom::Start(*pos)).is_err() {
            return;
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_ok() {
            *pos += buf.len() as u64;
            pending.push_str(&String::from_utf8_lossy(&buf));
            while let Some(nl) = pending.find('\n') {
                let line: String = pending.drain(..=nl).collect();
                emit_line(line.trim_end(), root, sink, problems, tasks, held);
            }
        }
    };
    let status = loop {
        read_new(&mut pos, &mut pending, &mut problems, &mut tasks, &mut held);
        let st = ctx.supervisor.status(&name);
        match st.as_ref().map(|s| s.state) {
            Some(RunState::Running | RunState::Restarting) => {}
            _ => break st,
        }
        if start.elapsed() > BUILD_TIMEOUT {
            ctx.supervisor.stop(&name);
            return Err(AdapterError::BuildFailed {
                summary: format!(
                    "Gradle did not finish within {} min",
                    BUILD_TIMEOUT.as_secs() / 60
                ),
                problems,
            });
        }
        // OPT-121: goes on as soon as Gradle ends
        let _ = ctx.supervisor.wait_exit(&name, Duration::from_millis(300));
    };
    read_new(&mut pos, &mut pending, &mut problems, &mut tasks, &mut held);
    if !pending.trim().is_empty() {
        emit_line(
            pending.trim_end(),
            root,
            sink,
            &mut problems,
            &mut tasks,
            &mut held,
        );
    }
    flush_held(&mut held, sink, &mut problems);
    // TB-70: ended by TUMR; an error the compiler already reported stays one
    if tumr_adapter::was_stopped(status.as_ref())
        && !problems.iter().any(|p| p.severity == Severity::Error)
    {
        return Err(AdapterError::Stopped);
    }
    let code = status.and_then(|s| s.exit_code);
    let text = if code == Some(0) {
        String::new()
    } else {
        std::fs::read_to_string(&log).unwrap_or_default()
    };
    // TB-77: failed tests are a result, read from the reports, as long as everything compiled
    let tests_ran = goal == Goal::Tests
        && text.contains("There were failing tests")
        && !problems.iter().any(|p| p.severity == Severity::Error);
    if code != Some(0) && !tests_ran {
        // TB-34: a part Gradle may no longer download by itself: name it and the way to get it
        if let Some(part) = tumr_adapter::problems::missing_sdk_part(&text) {
            let p = Problem {
                severity: Severity::Error,
                message: format!(
                    "{part} is missing from TUMR's Android SDK. TUMR installs SDK parts itself, with size and licence shown first: run `tumr install` for this project (the Desktop app: Install step), then run it again"
                ),
                file: None,
                line: None,
                column: None,
                source: "gradle".into(),
            };
            sink(Event::Problem(p.clone()));
            problems.insert(0, p);
        }
        let summary = gradle_failure(&text)
            .unwrap_or_else(|| format!("Gradle exited with {code:?}; log: {}", log.display()));
        if problems.is_empty() {
            let p = Problem {
                severity: Severity::Error,
                message: summary.clone(),
                file: None,
                line: None,
                column: None,
                source: "gradle".into(),
            };
            sink(Event::Problem(p.clone()));
            problems.push(p);
        }
        return Err(AdapterError::BuildFailed { summary, problems });
    }
    sink(Event::Log {
        line: format!(
            "build finished in {:.1} s ({tasks} tasks)",
            start.elapsed().as_secs_f64()
        ),
    });
    if goal != Goal::Debug {
        return Ok(root.join(module).join("build").join("outputs"));
    }
    let apk = debug_apk(root, module).ok_or_else(|| {
        AdapterError::Failed(format!(
            "the build succeeded but no APK is in {module}/build/outputs/apk/debug"
        ))
    })?;
    stamp(&apk, started_at, signing::build_choice(&ctx.env).as_deref());
    Ok(apk)
}

/// Installs the APK on the run's device; returns its package.
///
/// # Errors
/// aapt2 is missing or adb refused the APK.
pub fn install(ctx: &AdapterContext, apk: &Path, sink: &Sink) -> Result<String, AdapterError> {
    sink(Event::Phase {
        phase: Phase::Installing,
        message: apk.display().to_string(),
    });
    let aapt2 = tumr_device::app::find_aapt2(&ctx.sdk)
        .ok_or_else(|| AdapterError::Missing("Android build-tools (aapt2)".into()))?;
    let package =
        tumr_device::app::apk_package(&aapt2, apk).map_err(AdapterError::InstallFailed)?;
    // USB-201: the APK must fit the device (CPU type, Android version) before adb tries
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    if let Ok(abis) = tumr_device::target_check::apk_abis(apk) {
        let device = tumr_device::target_check::device_abis(port, serial);
        if let Some(why) = tumr_device::target_check::abi_refusal(&abis, &device) {
            return Err(AdapterError::InstallFailed(why));
        }
    }
    if let (Some(min), Some(api)) = (
        tumr_device::target_check::apk_min_sdk(&aapt2, apk),
        tumr_device::target_check::device_api(port, serial),
    ) {
        if let Some(why) = tumr_device::target_check::api_refusal(min, api, "this device") {
            return Err(AdapterError::InstallFailed(why));
        }
    }
    // AUD-P1-45: after a device switch the emulator usually has this very APK already
    if tumr_device::app::installed_same(ctx.device.adb.port, &ctx.device.serial, &package, apk) {
        sink(Event::Log {
            line: format!("{package}: this APK is installed already"),
        });
        return Ok(package);
    }
    signing::install(ctx, &package, apk)?;
    Ok(package)
}

/// Starts the launcher activity and reports `AppStarted`.
///
/// # Errors
/// The activity could not be started.
pub fn launch(ctx: &AdapterContext, package: &str, sink: &Sink) -> Result<(), AdapterError> {
    sink(Event::Phase {
        phase: Phase::Launching,
        message: package.to_string(),
    });
    // USB-204: a run starts the app fresh. When the APK was installed already (no reinstall), an
    // old process may still live, stuck (seen on a phone: a React Native app sent to the
    // background before it loaded never asked Metro again); `am start` would only bring it back
    let _ = tumr_device::app::force_stop(ctx.device.adb.port, &ctx.device.serial, package);
    let l = tumr_device::app::launch(ctx.device.adb.port, &ctx.device.serial, package, None)
        .map_err(AdapterError::LaunchFailed)?;
    sink(Event::AppStarted {
        package: package.to_string(),
        pid: l.pid,
    });
    Ok(())
}

#[derive(Debug)]
struct GradleApp {
    ctx: AdapterContext,
    module: String,
    package: String,
}

impl RunningApp for GradleApp {
    fn package(&self) -> &str {
        &self.package
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        if kind != ReloadKind::Full {
            return Err(AdapterError::Unsupported(
                "native Android has no hot reload outside Android Studio; use a full reload (incremental build + reinstall)".into(),
            ));
        }
        let start = Instant::now();
        sink(Event::Phase {
            phase: Phase::Reloading,
            message: "full reload: incremental build, reinstall and restart".into(),
        });
        let apk = build(&self.ctx, &self.module, sink)?;
        let pkg = install(&self.ctx, &apk, sink)?;
        launch(&self.ctx, &pkg, sink)?;
        self.package = pkg;
        let took = start.elapsed();
        sink(Event::Reloaded {
            kind,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn is_alive(&mut self) -> bool {
        tumr_device::app::pid(
            self.ctx.device.adb.port,
            &self.ctx.device.serial,
            &self.package,
        )
        .is_some()
    }

    fn stop(self: Box<Self>) {
        let _ = tumr_device::app::force_stop(
            self.ctx.device.adb.port,
            &self.ctx.device.serial,
            &self.package,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_build_is_when_the_module_has_no_build_folder() {
        // EXPO-007
        let d = std::env::temp_dir().join(format!("tumr-gradle-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("app")).unwrap();
        assert!(first_build(&d, "app"));
        std::fs::create_dir_all(d.join("app").join("build")).unwrap();
        assert!(!first_build(&d, "app"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn javac_cannot_find_symbol_names_the_symbol() {
        let root = Path::new(r"C:\work\demo");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Problem>::new()));
        let s2 = seen.clone();
        let sink: Sink = std::sync::Arc::new(move |e| {
            if let Event::Problem(p) = e {
                s2.lock().unwrap().push(p);
            }
        });
        let (mut problems, mut tasks, mut held) = (Vec::new(), 0u32, None);
        for l in [
            r"C:\work\demo\app\src\main\java\x\Calculator.java:104: error: cannot find symbol",
            "            return Double.parseDoubl(display);",
            "                         ^",
            "  symbol:   method parseDoubl(String)",
            "  location: class Double",
            r"C:\work\demo\app\src\main\java\x\Main.java:7: error: cannot find symbol",
            "> Task :app:compileDebugJavaWithJavac FAILED",
        ] {
            emit_line(l, root, &sink, &mut problems, &mut tasks, &mut held);
        }
        flush_held(&mut held, &sink, &mut problems);
        let got: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.message.clone())
            .collect();
        assert_eq!(
            got,
            vec![
                "cannot find symbol: method parseDoubl(String)".to_string(),
                "cannot find symbol".to_string(), // no symbol line before the next task
            ]
        );
        assert_eq!(seen.lock().unwrap()[0].line, Some(104));
    }

    #[test]
    fn an_unchanged_project_reuses_its_apk() {
        // AUD-P1-45, TB-16
        let d = tmp("reuse");
        let at = |secs: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let set = |p: &Path, secs: u64| {
            let f = std::fs::OpenOptions::new().write(true).open(p).unwrap();
            f.set_modified(at(secs)).unwrap();
        };
        let src = d.join("app/src/main/java/Main.kt");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, "fun main() {}").unwrap();
        set(&src, 1_000);
        assert_eq!(
            up_to_date_apk(&d, "app", &[], None),
            None,
            "nothing built yet"
        );
        let out = d.join("app/build/outputs/apk/debug");
        std::fs::create_dir_all(&out).unwrap();
        let apk = out.join("app-debug.apk");
        std::fs::write(&apk, "apk").unwrap();
        set(&apk, 2_000);
        // TB-16: an APK no TUMR build stamped (built by hand, another app id) is not reused
        assert_eq!(up_to_date_apk(&d, "app", &[], None), None, "unstamped APK");
        // TUMR's build started at 1_500 and wrote the APK at 2_000
        stamp(&apk, at(1_500), None);
        // build output newer than the APK does not count
        let tmp_out = d.join("app/build/tmp/x.txt");
        std::fs::create_dir_all(tmp_out.parent().unwrap()).unwrap();
        std::fs::write(&tmp_out, "x").unwrap();
        assert_eq!(
            up_to_date_apk(&d, "app", &[], None).as_deref(),
            Some(apk.as_path())
        );
        // TB-16: saved while the build ran (after its start, before the APK): build again
        set(&src, 1_800);
        assert_eq!(
            up_to_date_apk(&d, "app", &[], None),
            None,
            "file saved during the build"
        );
        // a later edit of the sources: build again
        set(&src, 3_000);
        assert_eq!(up_to_date_apk(&d, "app", &[], None), None);
        // … unless a later no-change build confirmed the APK (its time stays old, the stamp is new)
        stamp(&apk, at(4_000), None);
        assert_eq!(
            up_to_date_apk(&d, "app", &[], None).as_deref(),
            Some(apk.as_path())
        );
        // TB-16: the APK replaced after TUMR's build (a build by hand): build again
        std::fs::write(&apk, "another app").unwrap();
        set(&apk, 4_500);
        assert_eq!(up_to_date_apk(&d, "app", &[], None), None, "APK replaced");
        // TB-25: another signing key chosen: build again, and again when it is taken back
        stamp(&apk, at(4_000), Some("k"));
        assert!(up_to_date_apk(&d, "app", &[], Some("k")).is_some());
        assert_eq!(up_to_date_apk(&d, "app", &[], None), None, "key taken back");
        stamp(&apk, at(4_000), None);
        set(&src, 1_000);
        // React Native: a newer package.json (native modules) also means a build
        let pkg = d.join("package.json");
        std::fs::write(&pkg, "{}").unwrap();
        set(&pkg, 5_000);
        assert_eq!(
            up_to_date_apk(&d, "app", std::slice::from_ref(&pkg), None),
            None
        );
        set(&pkg, 1_500);
        assert!(up_to_date_apk(&d, "app", &[pkg], None).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn release_files_are_found_with_and_without_flavours() {
        let d = tmp("release");
        for f in [
            "apk/debug/app-debug.apk",
            "apk/release/app-release-unsigned.apk",
            "apk/free/release/app-free-release.apk",
            "bundle/release/app-release.aab",
            "bundle/freeRelease/app-free-release.aab",
            "bundle/debug/app-debug.aab",
            "apk/release/output-metadata.json",
        ] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let names: Vec<String> = release_files(&d)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "app-free-release.apk",
                "app-release-unsigned.apk",
                "app-free-release.aab",
                "app-release.aab"
            ]
        );
        assert_eq!(release_files(&d.join("none")), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_second_build_waits_for_the_running_one() {
        // TB-14: before, the second start failed with "… is already running"
        let d = tmp("wait");
        let sup = tumr_supervisor::Supervisor::new();
        let spec = |tag: &str| {
            tumr_supervisor::ProcessSpec::new(
                "gradle:run:x",
                "cmd.exe",
                d.join(format!("{tag}.log")),
            )
            .args(["/d", "/c", "ping -n 3 127.0.0.1 >nul"])
        };
        sup.start(spec("first")).unwrap();
        assert!(sup.start(spec("clash")).is_err(), "the clash TB-14 saw");
        let t = Instant::now();
        let mut said = false;
        assert!(wait_until_free(
            &sup,
            "gradle:run:x",
            Duration::from_secs(30),
            || said = true
        ));
        assert!(
            said && t.elapsed() >= Duration::from_millis(1000),
            "it really waited"
        );
        sup.start(spec("second"))
            .expect("starts once the first ended");
        assert!(wait_until_free(
            &sup,
            "gradle:run:x",
            Duration::from_secs(30),
            || ()
        ));
        assert!(
            !wait_until_free(&sup, "gradle:run:x", Duration::from_secs(30), || ()),
            "free: no wait"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn too_long_paths_are_recognised() {
        // TB-33: both forms seen: POC-17 (Gradle) and the deep sample (CMake's compiler test)
        assert!(too_long_paths("C/C++: Filename longer than 260 characters"));
        assert!(too_long_paths(
            "ninja: error: mkdir(CMakeFiles/cmTC_33951.dir): No such file or directory\n-- The C compiler identification is unknown"
        ));
        assert!(!too_long_paths(
            "ninja: error: mkdir(x): No such file or directory"
        ));
        assert!(!too_long_paths("e: Main.kt:3:5 Unresolved reference: foo"));
    }

    #[test]
    fn half_written_output_is_recognised() {
        // TB-17: the words of POC-05, and nothing else
        assert!(broken_output(
            "> Task :app:compressDebugAssets FAILED\njava.util.zip.ZipException: \
             zip file already contains entry 'assets/flutter_assets/a.bin', cannot overwrite"
        ));
        assert!(!broken_output("e: Main.kt:3:5 Unresolved reference: foo"));
        assert!(!broken_output(""));
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-gradle-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_first_build_note_fits_the_project() {
        // TB-08: "compiles the native libraries" for a Kotlin app without native code
        let d = tmp("note").join("android");
        std::fs::create_dir_all(d.join("app")).unwrap();
        assert_eq!(first_build_note(&d, "app"), FIRST_BUILD_NOTE_PLAIN);
        std::fs::write(
            d.join("app").join("build.gradle.kts"),
            "android { externalNativeBuild { cmake { } } }",
        )
        .unwrap();
        assert_eq!(first_build_note(&d, "app"), FIRST_BUILD_NOTE, "own C++");
        std::fs::write(d.join("app").join("build.gradle.kts"), "android { }").unwrap();
        std::fs::create_dir_all(d.parent().unwrap().join("node_modules")).unwrap();
        assert_eq!(
            first_build_note(&d, "app"),
            FIRST_BUILD_NOTE,
            "React Native"
        );
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn the_plugin_version_of_old_projects_is_read() {
        // TB-41: Google's connectivity samples declare AGP in the buildscript block
        let d = tmp("agp");
        std::fs::write(
            d.join("build.gradle"),
            "buildscript { dependencies { classpath 'com.android.tools.build:gradle:4.2.2' } }",
        )
        .unwrap();
        assert_eq!(agp_major(&d), Some(4));
        std::fs::write(
            d.join("build.gradle"),
            "plugins { id 'com.android.application' version '8.13.1' apply false }",
        )
        .unwrap();
        assert_eq!(agp_major(&d), None, "the plugins form: a current plugin");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn finds_the_app_module_and_apk() {
        let d = tmp("mod");
        std::fs::create_dir_all(d.join("lib")).unwrap();
        std::fs::write(
            d.join("lib").join("build.gradle.kts"),
            "plugins { id(\"com.android.library\") }",
        )
        .unwrap();
        assert_eq!(app_module(&d), None);
        std::fs::create_dir_all(d.join("mobile")).unwrap();
        std::fs::write(
            d.join("mobile").join("build.gradle"),
            "plugins { alias(libs.plugins.android.application) }",
        )
        .unwrap();
        assert_eq!(app_module(&d).as_deref(), Some("mobile"));
        std::fs::create_dir_all(d.join("app")).unwrap();
        std::fs::write(
            d.join("app").join("build.gradle.kts"),
            "plugins { id(\"com.android.application\") }",
        )
        .unwrap();
        assert_eq!(app_module(&d).as_deref(), Some("app"), "`app` wins");
        // TB-02: every app module, `app` first; the chosen one, or a clear refusal
        assert_eq!(app_modules(&d), ["app", "mobile"]);
        let all = app_modules(&d);
        assert_eq!(
            pick_module(all.clone(), None).unwrap(),
            ("app".into(), vec!["mobile".into()])
        );
        assert_eq!(
            pick_module(all.clone(), Some("mobile")).unwrap(),
            ("mobile".into(), vec!["app".into()])
        );
        let e = pick_module(all, Some("lib")).unwrap_err().to_string();
        assert!(
            e.contains("'lib' is not an app module") && e.contains("app, mobile"),
            "{e}"
        );

        let out = d.join("app/build/outputs/apk/debug");
        std::fs::create_dir_all(&out).unwrap();
        assert!(debug_apk(&d, "app").is_none());
        std::fs::write(out.join("app-debug.apk"), b"x").unwrap();
        assert_eq!(
            debug_apk(&d, "app").unwrap().file_name().unwrap(),
            "app-debug.apk"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gradle_lines() {
        let root = Path::new(r"C:\p");
        assert_eq!(
            classify("> Task :app:compileDebugKotlin", root),
            LineKind::Task(":app:compileDebugKotlin".into())
        );
        assert_eq!(
            classify("> Task :app:preBuild UP-TO-DATE", root),
            LineKind::Task(":app:preBuild".into())
        );
        assert!(matches!(
            classify("e: file:///C:/p/app/src/main/java/x/A.kt:3:1 Syntax error", root),
            LineKind::Problem(p) if p.file.as_deref() == Some("app/src/main/java/x/A.kt")
        ));
        assert_eq!(classify("BUILD SUCCESSFUL in 4s", root), LineKind::Other);
    }

    #[test]
    fn changes_need_a_rebuild() {
        let g = GradleAndroid;
        assert_eq!(
            g.change_kind("app/src/main/kotlin/x/A.kt"),
            Some(ReloadKind::Full)
        );
        assert_eq!(
            g.change_kind("app/build.gradle.kts"),
            Some(ReloadKind::Full)
        );
        assert_eq!(g.change_kind("README.md"), None);
    }

    #[test]
    fn declares_full_reload_only() {
        let c = GradleAndroid.capabilities();
        assert!(!c.hot_reload && !c.hot_restart && c.incremental_build);
        assert_eq!(
            tumr_adapter::contract::check_static(&GradleAndroid),
            Vec::<String>::new()
        );
    }
}
