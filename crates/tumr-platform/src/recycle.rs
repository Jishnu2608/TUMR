//! Moves a folder to the Windows Recycle Bin.

use std::io;
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
};

use crate::wide::to_wide;

/// `DRIVE_FIXED`: network and removable drives have no Recycle Bin, there Windows deletes for good.
const FIXED: u32 = 3;

/// The folder goes to the Recycle Bin as a whole, or nothing happens. Windows asks by itself when it
/// is too large for the bin.
///
/// # Errors
/// It is not a plain folder on a drive of this PC, a program uses it, or somebody said no.
pub fn folder(path: &Path) -> io::Result<()> {
    let refuse = |m: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, m));
    let Some(Component::Prefix(drive)) = path.components().next() else {
        return refuse("not a full path");
    };
    let Prefix::Disk(letter) = drive.kind() else {
        return refuse("this folder is not on a drive of this PC, so it has no Recycle Bin");
    };
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return refuse("not a plain path");
    }
    let kind = std::fs::symlink_metadata(path)?;
    if !kind.is_dir() || kind.file_type().is_symlink() {
        return refuse("not a folder of its own");
    }
    let root = to_wide(format!("{}:\\", char::from(letter)));
    // SAFETY: `root` is a NUL-terminated string that lives through the call.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != FIXED {
        return refuse("this drive has no Recycle Bin");
    }
    let mut from = to_wide(path.as_os_str());
    while from.len() > 2 && from[from.len() - 2] == u16::from(b'\\') {
        from.remove(from.len() - 2);
    }
    // a list of paths, which ends with a second NUL
    from.push(0);
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    // SAFETY: all fields are plain data; zero is valid for each of them.
    let mut what: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    what.wFunc = FO_DELETE;
    what.pFrom = from.as_ptr();
    #[allow(clippy::cast_possible_truncation)] // the flags are 16 bits wide
    {
        what.fFlags = flags as u16;
    }
    // SAFETY: `what` and the buffer it points to live through the call.
    let code = unsafe { SHFileOperationW(&raw mut what) };
    if code != 0 {
        return Err(io::Error::other(format!(
            "Windows could not move it (code {code}); a program may still use a file in it"
        )));
    }
    if what.fAnyOperationsAborted != 0 || path.exists() {
        return Err(io::Error::other("it was not moved to the Recycle Bin"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_of_its_own_goes() {
        let dir = crate::test_dirs::fresh("recycle");
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(folder(&file).is_err());
        assert!(folder(&dir.join("not there")).is_err());
        assert!(folder(Path::new("relative")).is_err());
        assert!(folder(Path::new(r"\\server\share\x")).is_err());
        assert!(folder(&dir.join("..")).is_err());
        assert!(file.exists());
    }

    /// Leaves a small folder in the Recycle Bin: run by hand.
    #[test]
    #[ignore = "puts a folder into the Recycle Bin"]
    fn a_folder_goes_to_the_bin() {
        let dir = crate::test_dirs::fresh("recycle-real").join("tumr recycle test");
        std::fs::create_dir_all(dir.join("in it")).unwrap();
        std::fs::write(dir.join("in it").join("a.txt"), "x").unwrap();
        // what a link in it points to (pnpm makes such links) stays
        let other = dir.with_file_name("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("keep.txt"), "x").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(dir.join("link"))
            .arg(&other)
            .output()
            .unwrap();
        assert!(made.status.success());
        folder(&dir).unwrap();
        assert!(!dir.exists() && other.join("keep.txt").exists());
    }
}
