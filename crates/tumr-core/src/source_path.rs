//! TB-07: a crash names its source as `MainActivity.kt:90`, without a folder. This finds that
//! file in the project, so a crash points at the same path a compile error does.

use std::path::{Path, PathBuf};

/// Folder entries looked at before giving up (a project's own sources are far fewer).
const MAX_ENTRIES: usize = 40_000;

/// File name and line, and the package of the class, of `at a.b.Main$x$1.invoke(Main.kt:12)`.
fn parse_frame(frame: &str) -> Option<(&str, u32, String)> {
    let (method, rest) = frame
        .trim()
        .trim_start_matches("at ")
        .trim()
        .split_once('(')?;
    let (file, line) = rest.trim_end().strip_suffix(')')?.rsplit_once(':')?;
    let source = Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kt") || e.eq_ignore_ascii_case("java"));
    let class = method.rsplit_once('.')?.0;
    let package = class.rsplit_once('.').map_or("", |(p, _)| p);
    source.then_some((file, line.parse().ok()?, package.to_string()))
}

/// The files called `name` in the project, without generated and downloaded folders.
fn files_named(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = MAX_ENTRIES;
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if left == 0 {
                return Vec::new(); // an incomplete search could name the wrong file
            }
            left -= 1;
            let file_name = e.file_name();
            let file_name = file_name.to_string_lossy();
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !tumr_adapter::IGNORED_DIRS.contains(&&*file_name) {
                        dirs.push(e.path());
                    }
                }
                Ok(t) if t.is_file() && file_name == name => found.push(e.path()),
                _ => {}
            }
        }
    }
    found
}

/// Whether the file declares this package. Kotlin files need not lie in their package's folder,
/// so the declaration decides, not the path.
fn declares(file: &Path, package: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return false;
    };
    let declared = text.lines().find_map(|l| {
        let p = l
            .trim_start_matches('\u{feff}')
            .trim()
            .strip_prefix("package ")?;
        let end = p.find([';', '/']).unwrap_or(p.len());
        Some(p[..end].trim().replace('`', ""))
    });
    declared.unwrap_or_default() == package
}

/// The source file and line of the first stack frame that lies in the project; the path is
/// relative to it, with `/`. `None` when no frame does, or when several files fit equally well
/// (for example one per product flavour): a wrong path is worse than only the name.
#[must_use]
pub fn of_stack(root: &Path, stack: &[String]) -> Option<(String, u32)> {
    let mut asked: Vec<(String, String)> = Vec::new();
    for frame in stack
        .iter()
        .filter(|f| f.trim().starts_with("at ") && tumr_diagnostics::classify::is_app_frame(f))
    {
        let Some((name, line, package)) = parse_frame(frame) else {
            continue;
        };
        let key = (name.to_string(), package);
        if asked.contains(&key) {
            continue; // a deeper frame of a file that is not in the project
        }
        if asked.len() == 5 {
            return None;
        }
        let fits: Vec<String> = files_named(root, name)
            .into_iter()
            .filter(|f| declares(f, &key.1))
            .filter_map(|f| {
                Some(
                    f.strip_prefix(root)
                        .ok()?
                        .display()
                        .to_string()
                        .replace('\\', "/"),
                )
            })
            .collect();
        match fits.as_slice() {
            [] => asked.push(key),
            [one] => return Some((one.clone(), line)),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_frame_becomes_a_path_in_the_project() {
        let root = std::env::temp_dir().join(format!("tumr-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let main = "app/src/main/java/com/x/MainActivity.kt";
        write(main, "// note\npackage com.x\n");
        write(
            "lib/src/main/java/org/y/MainActivity.kt",
            "package org.y // other\n",
        );
        write(
            "app/build/generated/com/x/MainActivity.kt",
            "package com.x\n",
        );
        // Kotlin outside its package's folder; Java with a semicolon
        write("app/src/main/kotlin/Calc.kt", "package com.x.calc\n");
        write("app/src/main/java/com/x/Old.java", "package com.x;\n");
        let at = |frames: &[&str]| {
            let s: Vec<String> = frames.iter().map(ToString::to_string).collect();
            of_stack(&root, &s)
        };
        let hit = |f: &str, l: u32| Some((f.to_string(), l));
        assert_eq!(
            at(&[
                "at android.view.View.performClick(View.java:8)",
                "at com.x.MainActivity$onCreate$1$2.invoke(MainActivity.kt:90)",
            ]),
            hit(main, 90)
        );
        assert_eq!(
            at(&["at com.x.calc.CalcKt.parse(Calc.kt:8)"]),
            hit("app/src/main/kotlin/Calc.kt", 8)
        );
        assert_eq!(
            at(&["at com.x.Old.<init>(Old.java:3)"]),
            hit("app/src/main/java/com/x/Old.java", 3)
        );
        // a library's frame first: the project's own line counts
        assert_eq!(
            at(&[
                "at com.lib.Http.get(Http.kt:5)",
                "at com.lib.Http.go(Http.kt:9)",
                "at com.x.MainActivity.load(MainActivity.kt:12)",
            ]),
            hit(main, 12)
        );
        assert_eq!(at(&["at com.lib.Http.get(Http.kt:5)"]), None);
        assert_eq!(at(&["at com.x.Main.run(Unknown Source:4)"]), None);
        // one file per flavour: which one ran is not known
        write("app/src/free/java/com/x/Ads.kt", "package com.x\n");
        write("app/src/paid/java/com/x/Ads.kt", "package com.x\n");
        assert_eq!(at(&["at com.x.Ads.show(Ads.kt:2)"]), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
