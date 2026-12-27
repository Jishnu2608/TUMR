//! OPT-117: the last debug APK for each CPU type. A build makes only the type of the device it is
//! for, so the phone's build (`arm64-v8a`) took the place of the emulator's (`x86_64`), and every
//! change of the device cost a build. Before the build that would replace it, the APK is put aside
//! here; when its device comes back it returns to its place, with its notes and its times. Whether
//! it is still up to date is decided afterwards by the same rules as ever.

use std::path::{Path, PathBuf};

/// The CPU type an APK was built for; `None` when it has no native code or cannot be read.
fn cpu_of(apk: &Path) -> Option<String> {
    let abis = tumr_device::target_check::apk_abis(apk).ok()?;
    abis.into_iter().next()
}

/// The place for `cpu`'s files below the project's build folder.
fn place(build: &Path, cpu: &str) -> PathBuf {
    build.join("tumr-per-cpu").join(cpu)
}

/// Makes sure the APK at `apk` is the one for `cpu` when an earlier build made one. `notes` are
/// the names of the files next to it that belong to it. `fits`: whether the APK that is there runs
/// on the device. Returns whether another APK was brought back.
pub fn bring_back(
    apk: &Path,
    notes: &[&str],
    build: &Path,
    cpu: &str,
    fits: impl Fn(&Path) -> bool,
) -> bool {
    if !apk.is_file() || fits(apk) {
        return false;
    }
    let Some(other) = cpu_of(apk).filter(|c| c != cpu) else {
        return false;
    };
    let (Some(dir), Some(name)) = (apk.parent(), apk.file_name()) else {
        return false;
    };
    let aside = place(build, &other);
    let _ = std::fs::remove_dir_all(&aside);
    if std::fs::create_dir_all(&aside).is_err() {
        return false;
    }
    let kept = place(build, cpu);
    let there = kept.join(name).is_file();
    // a file that belongs to no build of the other type must not stay next to it
    let mut done = true;
    for file in notes.iter().map(|n| std::ffi::OsStr::new(*n)).chain([name]) {
        let (from, to) = (dir.join(file), aside.join(file));
        if from.is_file() {
            // without one to bring back, the present APK stays until the build replaces it
            done &= if there {
                std::fs::rename(&from, &to).is_ok()
            } else {
                copy_with_time(&from, &to)
            };
        }
    }
    if !there || !done {
        return false;
    }
    for file in notes.iter().map(|n| std::ffi::OsStr::new(*n)).chain([name]) {
        if kept.join(file).is_file() {
            done &= std::fs::rename(kept.join(file), dir.join(file)).is_ok();
        }
    }
    done
}

/// A copy with the time of the original: it decides whether the APK is up to date.
fn copy_with_time(from: &Path, to: &Path) -> bool {
    let Ok(time) = std::fs::metadata(from).and_then(|m| m.modified()) else {
        return false;
    };
    std::fs::copy(from, to).is_ok()
        && std::fs::OpenOptions::new()
            .write(true)
            .open(to)
            .and_then(|f| f.set_modified(time))
            .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip with one stored, empty entry: enough to be an APK with native code for `cpu`.
    fn apk(path: &Path, cpu: &str) {
        let name = format!("lib/{cpu}/libx.so");
        let len = u16::try_from(name.len()).unwrap().to_le_bytes();
        let mut zip = b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        zip.extend(len);
        zip.extend([0, 0]);
        zip.extend(name.as_bytes());
        let at = u32::try_from(zip.len()).unwrap();
        zip.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        zip.extend(len);
        zip.extend([0; 16]);
        zip.extend(name.as_bytes());
        let size = u32::try_from(zip.len()).unwrap() - at;
        zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        zip.extend(size.to_le_bytes());
        zip.extend(at.to_le_bytes());
        zip.extend([0, 0]);
        std::fs::write(path, zip).unwrap();
    }

    #[test]
    fn each_device_type_gets_its_apk_back() {
        let d = std::env::temp_dir().join(format!("tumr-per-cpu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("out")).unwrap();
        let (file, note) = (d.join("out/app-debug.apk"), d.join("out/.note"));
        let store = d.join("build");
        let on = |cpu: &'static str| move |a: &Path| cpu_of(a).as_deref() == Some(cpu);
        let time = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        assert!(!bring_back(
            &file,
            &[".note"],
            &store,
            "x86_64",
            on("x86_64")
        ));

        // the emulator's build, then the phone: nothing to bring back, but the APK is put aside
        apk(&file, "x86_64");
        std::fs::write(&note, "emulator").unwrap();
        let built = (time(&file), time(&note));
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(!bring_back(
            &file,
            &[".note"],
            &store,
            "arm64-v8a",
            on("arm64-v8a")
        ));
        assert!(on("x86_64")(&file), "stays until the build replaces it");
        apk(&file, "arm64-v8a");
        std::fs::write(&note, "phone").unwrap();

        // back to the emulator: its APK, with its note and its times
        assert!(bring_back(
            &file,
            &[".note"],
            &store,
            "x86_64",
            on("x86_64")
        ));
        assert!(on("x86_64")(&file));
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "emulator");
        assert_eq!((time(&file), time(&note)), built);
        // and to the phone again
        assert!(bring_back(
            &file,
            &[".note"],
            &store,
            "arm64-v8a",
            on("arm64-v8a")
        ));
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "phone");
        // the same device again: nothing moves
        assert!(!bring_back(
            &file,
            &[".note"],
            &store,
            "arm64-v8a",
            on("arm64-v8a")
        ));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
