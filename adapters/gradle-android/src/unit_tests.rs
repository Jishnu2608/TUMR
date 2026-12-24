//! TB-77: the unit tests of a Gradle project: every module of its own with a `src/test…` folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tumr_adapter::testing::{from_junit, junit, Case, Outcome, Tested};
use tumr_adapter::{AdapterContext, AdapterError, Event, Sink};

use super::{build_goal, Goal, NOT_INPUTS};

/// Android modules without flavours: the debug build's tests.
const DEBUG: &str = "testDebugUnitTest";
/// Kotlin and Java library modules, and Android modules with flavours (every variant's tests).
const ALL: &str = "test";

/// Modules with tests (`app`, `core:data`), and their task.
fn modules(root: &Path) -> BTreeMap<String, &'static str> {
    fn walk(
        root: &Path,
        dir: &Path,
        depth: u8,
        settings: &str,
        found: &mut BTreeMap<String, &'static str>,
    ) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if !p.is_dir()
                || name.starts_with('.')
                || name == "src"
                || name == "node_modules"
                || NOT_INPUTS.contains(&name.as_str())
            {
                continue;
            }
            let script = ["build.gradle.kts", "build.gradle"]
                .iter()
                .find_map(|f| std::fs::read_to_string(p.join(f)).ok());
            let has_tests = std::fs::read_dir(p.join("src")).is_ok_and(|r| {
                r.flatten().any(|s| {
                    let n = s.file_name().to_string_lossy().into_owned();
                    n.starts_with("test") && n != "testFixtures" && s.path().is_dir()
                })
            });
            if let (Some(script), true, Ok(rel)) = (script, has_tests, p.strip_prefix(root)) {
                let module = rel.display().to_string().replace(['\\', '/'], ":");
                if settings.contains(&module) {
                    let all = [
                        "productFlavors",
                        "kotlin.jvm",
                        "kotlin(\"jvm\")",
                        "java-library",
                    ]
                    .iter()
                    .any(|w| script.contains(w));
                    found.insert(module, if all { ALL } else { DEBUG });
                }
            }
            if depth > 0 {
                walk(root, &p, depth - 1, settings, found);
            }
        }
    }
    let settings = ["settings.gradle.kts", "settings.gradle"]
        .iter()
        .find_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .unwrap_or_default();
    let mut found = BTreeMap::new();
    walk(root, root, 3, &settings, &mut found);
    found
}

/// The module Gradle did not find a task in: `task 'testDebugUnitTest' not found in project ':core'`.
fn without_task(summary: &str) -> Option<&str> {
    let rest = summary.split("not found in project ':").nth(1)?;
    rest.split('\'').next()
}

/// The reports of a module's task. `test` stands for one task per variant.
fn reports(root: &Path, module: &str, task: &str) -> Vec<PathBuf> {
    let base = module
        .split(':')
        .fold(root.to_path_buf(), |p, m| p.join(m))
        .join("build")
        .join("test-results");
    let xml = |dir: PathBuf| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "xml"))
            .collect::<Vec<_>>()
    };
    if task == DEBUG {
        return xml(base.join(DEBUG));
    }
    let dirs = std::fs::read_dir(base).into_iter().flatten().flatten();
    dirs.flat_map(|e| xml(e.path())).collect()
}

/// A test that ran for several variants counts once; a failure in one of them counts.
fn once(cases: Vec<Case>) -> Vec<Case> {
    let mut by_name: BTreeMap<(String, String), Case> = BTreeMap::new();
    for c in cases {
        let key = (c.class.clone(), c.name.clone());
        let failed = matches!(c.outcome, Outcome::Failed(..));
        if failed || !by_name.contains_key(&key) {
            by_name.insert(key, c);
        }
    }
    by_name.into_values().collect()
}

pub fn run(ctx: &AdapterContext, sink: &Sink) -> Result<Tested, AdapterError> {
    let mut modules = modules(&ctx.project);
    if let Some(m) = &ctx.module {
        let wanted = m.trim_start_matches(':');
        if !modules.contains_key(wanted) && !modules.is_empty() {
            let all: Vec<_> = modules.into_keys().collect();
            return Err(AdapterError::Unsupported(format!(
                "'{m}' has no unit tests; modules with tests: {}",
                all.join(", ")
            )));
        }
        modules.retain(|k, _| k == wanted);
    }
    let Some(first) = modules.keys().next().cloned() else {
        return Ok(Tested::default());
    };
    // problems are part of the answer; the first try may only be the wrong task name
    let quiet: Sink = {
        let sink = sink.clone();
        std::sync::Arc::new(move |e| {
            if !matches!(e, Event::Problem(_)) {
                sink(e);
            }
        })
    };
    loop {
        let mut args: Vec<String> = modules.iter().map(|(m, t)| format!(":{m}:{t}")).collect();
        args.push("--continue".into());
        match build_goal(ctx, &first, Goal::Tests, &args, &quiet) {
            Ok(_) => break,
            Err(AdapterError::BuildFailed { summary, problems }) => {
                let task = without_task(&summary).and_then(|m| modules.get_mut(m));
                match task {
                    Some(t) if *t == DEBUG => *t = ALL,
                    _ => return Err(AdapterError::BuildFailed { summary, problems }),
                }
            }
            Err(e) => return Err(e),
        }
    }
    let (mut cases, mut sources) = (Vec::new(), Vec::new());
    for (m, task) in &modules {
        let here = reports(&ctx.project, m, task)
            .into_iter()
            .filter_map(|f| std::fs::read_to_string(f).ok())
            .flat_map(|t| junit(&t))
            .collect();
        cases.extend(once(here));
        let dir = m.split(':').fold(ctx.project.clone(), |p, d| p.join(d));
        sources.push(dir.join("src"));
    }
    Ok(from_junit(&cases, &ctx.project, &sources))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_with_tests_and_their_task() {
        let root = std::env::temp_dir().join(format!("tumr-unit-tests-{}", std::process::id()));
        let module = |m: &str, script: &str, tests: bool| {
            let dir = root.join(m);
            let src = if tests { "src/test/kotlin" } else { "src/main" };
            std::fs::create_dir_all(dir.join(src)).unwrap();
            std::fs::write(dir.join("build.gradle.kts"), script).unwrap();
        };
        module("app", "id(\"com.android.application\")", true);
        module("core/data", "id(\"com.android.library\")", true);
        module("core/model", "kotlin(\"jvm\")", true);
        module("shop", "productFlavors { }", true);
        module("plain", "", false);
        module("not-included", "", true);
        module("node_modules/lib", "", true);
        std::fs::write(
            root.join("settings.gradle.kts"),
            "include(\":app\", \":core:data\", \":core:model\", \":shop\", \":plain\", \":lib\")",
        )
        .unwrap();
        let got: Vec<_> = modules(&root).into_iter().collect();
        assert_eq!(
            got,
            [
                ("app".to_string(), DEBUG),
                ("core:data".into(), DEBUG),
                ("core:model".into(), ALL),
                ("shop".into(), ALL)
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            without_task("Cannot locate tasks that match ':core:testDebugUnitTest' as task 'testDebugUnitTest' not found in project ':core'."),
            Some("core")
        );
        assert_eq!(without_task("Compilation error"), None);
    }

    #[test]
    fn a_test_of_two_variants_counts_once() {
        let case = |name: &str, outcome| Case {
            class: "c".into(),
            name: name.into(),
            outcome,
        };
        let failed = Outcome::Failed("m".into(), String::new());
        let got = once(vec![
            case("a", Outcome::Passed),
            case("a", failed.clone()),
            case("a", Outcome::Passed),
            case("b", Outcome::Passed),
        ]);
        assert_eq!(got, [case("a", failed), case("b", Outcome::Passed)]);
    }
}
