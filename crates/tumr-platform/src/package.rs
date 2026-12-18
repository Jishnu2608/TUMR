//! STORE-004: whether this copy of TUMR runs from an app package (the Microsoft Store's MSIX).
//! Such a copy is updated by the Store and reached through its App Execution Alias, so TUMR's
//! own updater, `tumr agent repoint` and `tumr path` stay off in it.

use std::path::Path;

/// `true` when `exe` lies in an installed app package (`C:\Program Files\WindowsApps\…`).
#[must_use]
pub fn in_package(exe: &Path) -> bool {
    exe.display()
        .to_string()
        .to_ascii_lowercase()
        .contains("\\program files\\windowsapps\\")
}

/// `true` when this process runs from an app package (see [`in_package`]).
#[must_use]
pub fn store_install() -> bool {
    std::env::current_exe().is_ok_and(|p| in_package(&p))
}

/// What TUMR says where a Store copy skips its own updater, `agent repoint` or `tumr path`.
pub const STORE_NOTE: &str = "This copy of TUMR comes from the Microsoft Store: the Store keeps it up to date, and the `tumr` command is already available in every terminal.";

#[cfg(test)]
mod tests {
    use super::in_package;
    use std::path::Path;

    #[test]
    fn store_packages_are_told_apart() {
        assert!(in_package(Path::new(
            r"C:\Program Files\WindowsApps\TUMR_0.1.40.0_x64__abc\tumr.exe"
        )));
        assert!(!in_package(Path::new(
            r"C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime\tumr.exe"
        )));
        // the alias folder is not the package
        assert!(!in_package(Path::new(
            r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\tumr.exe"
        )));
    }
}
