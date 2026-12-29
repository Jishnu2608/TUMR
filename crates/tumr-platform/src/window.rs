//! Top-level windows of another process (AUD-P1-5: one preview window, brought to the front
//! instead of opening a second one).

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, EnumWindows, GetForegroundWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SendMessageW, SetForegroundWindow,
    ShowWindow, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, SW_RESTORE,
    WM_SETICON,
};

struct Search {
    pid: u32,
    found: HWND,
}

unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `Search` passed to `EnumWindows` below, alive for the whole call.
    let s = unsafe { &mut *(lparam as *mut Search) };
    let mut pid = 0u32;
    // SAFETY: plain query on a window handle given by EnumWindows.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    // SAFETY: as above.
    if pid == s.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
        s.found = hwnd;
        return 0; // stop
    }
    1
}

/// Brings the first visible top-level window of process `pid` to the front (restored if it
/// was minimised). Returns whether such a window exists.
#[must_use]
pub fn focus_window_of(pid: u32) -> bool {
    let mut s = Search {
        pid,
        found: std::ptr::null_mut(),
    };
    // SAFETY: `visit` only reads `s` through the pointer while EnumWindows runs.
    unsafe { EnumWindows(Some(visit), (&raw mut s) as LPARAM) };
    if s.found.is_null() {
        return false;
    }
    // SAFETY: a window handle just returned by EnumWindows; failures are harmless.
    unsafe {
        if IsIconic(s.found) != 0 {
            ShowWindow(s.found, SW_RESTORE);
        }
        SetForegroundWindow(s.found);
    }
    true
}

/// Gives the title bar of `hwnd` its own colours (`0xRRGGBB`), so it is one surface with the
/// window below. Windows 11 only: Windows 10 keeps its title bar. Returns whether it was done.
#[must_use]
pub fn set_title_bar(hwnd: isize, back: u32, text: u32) -> bool {
    let set = |what: i32, rgb: u32| {
        // Windows keeps a colour as 0x00BBGGRR
        let bgr = (rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16 & 0xff;
        // SAFETY: the pointer is to a u32 alive for the call, with its size; an unknown window
        // or attribute is answered with an error code.
        unsafe {
            DwmSetWindowAttribute(
                hwnd as HWND,
                what.cast_unsigned(),
                (&raw const bgr).cast(),
                4,
            ) == 0
        }
    };
    set(DWMWA_CAPTION_COLOR, back) && set(DWMWA_TEXT_COLOR, text)
}

/// The picture in an `.ico` file for `size` pixels: that size, else the next larger one, else the
/// largest.
fn picture(ico: &[u8], size: u32) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    // a 6-byte header (its last number is the count), then 16 bytes per picture: the width
    // (0 means 256), and at 8 and 12 the length and the place of the data
    let mut all = Vec::new();
    for i in 0..usize::from(u16_at(4)?) {
        let entry = 6 + 16 * i;
        let width = match *ico.get(entry)? {
            0 => 256,
            w => u32::from(w),
        };
        let (len, at) = (u32_at(entry + 8)? as usize, u32_at(entry + 12)? as usize);
        all.push((width, ico.get(at..at.checked_add(len)?)?));
    }
    all.sort_by_key(|(w, _)| *w);
    let fits = all.iter().find(|(w, _)| *w >= size);
    fits.or(all.last()).map(|(_, data)| *data)
}

/// Gives a window of this process its icons from `.ico` files, in the sizes Windows shows at the
/// window's scaling: `heading` for its heading, `taskbar` for the taskbar and Alt+Tab. Each gets
/// the drawing made for that size, not a large picture shrunk by Windows. Returns whether both
/// were set. The few icons it replaces live until the process ends.
#[must_use]
pub fn set_icons(hwnd: isize, heading: &[u8], taskbar: &[u8]) -> bool {
    let hwnd = hwnd as HWND;
    // SAFETY: a plain query; a stale window handle gives 0.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return false;
    }
    let mut both = true;
    for (which, metric, ico) in [
        (ICON_SMALL, SM_CXSMICON, heading),
        (ICON_BIG, SM_CXICON, taskbar),
    ] {
        // SAFETY: a plain query.
        let size = unsafe { GetSystemMetricsForDpi(metric, dpi) };
        let data = picture(ico, size.unsigned_abs());
        let icon = data.map_or(std::ptr::null_mut(), |d| {
            let len = u32::try_from(d.len()).unwrap_or(0);
            // SAFETY: `d` is readable for `len` bytes; Windows copies what it needs from it.
            unsafe {
                CreateIconFromResourceEx(
                    d.as_ptr(),
                    len,
                    1,
                    0x0003_0000,
                    size,
                    size,
                    LR_DEFAULTCOLOR,
                )
            }
        });
        if icon.is_null() {
            both = false;
        } else {
            // SAFETY: the icon is never destroyed, so the window's handle to it stays valid.
            unsafe { SendMessageW(hwnd, WM_SETICON, which as usize, icon as LPARAM) };
        }
    }
    both
}

/// The process that owns the window the user works in; `None` when no window is in front. Windows
/// can keep a window as the foreground one after it was minimised: that one does not count.
#[must_use]
pub fn foreground_pid() -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: plain queries; a null or stale handle leaves `pid` at 0.
    unsafe {
        let hwnd = GetForegroundWindow();
        if IsIconic(hwnd) == 0 {
            GetWindowThreadProcessId(hwnd, &raw mut pid);
        }
    }
    (pid != 0).then_some(pid)
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `Vec` passed to `EnumWindows` in `visible_titles`, alive for the
    // whole call.
    let out = unsafe { &mut *(lparam as *mut Vec<(u32, String)>) };
    // SAFETY: plain queries on a window handle given by EnumWindows.
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let mut buf = [0u16; 512];
    // SAFETY: `buf` is writable for its full length, which is passed as the limit.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), 512) };
    let Ok(n) = usize::try_from(n) else {
        return 1;
    };
    if n == 0 {
        return 1;
    }
    let mut pid = 0u32;
    // SAFETY: as above.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    out.push((pid, String::from_utf16_lossy(&buf[..n.min(512)])));
    1
}

/// The visible top-level windows that have a title: `(process id, title)`. CRT-D uses it to see
/// whether an editor opened the project folder (its window title names the folder).
#[must_use]
pub fn visible_titles() -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = Vec::new();
    // SAFETY: `collect` only touches `out` through the pointer while EnumWindows runs.
    unsafe { EnumWindows(Some(collect), (&raw mut out) as LPARAM) };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_have_text() {
        // a headless test run may have no windows at all; every listed one has a title
        assert!(visible_titles().iter().all(|(_, t)| !t.is_empty()));
    }

    #[test]
    fn a_window_that_is_gone_gets_no_icon() {
        assert!(!set_icons(0, &[], &[]));
        assert!(!set_title_bar(0, 0x20_252b, 0xf2_f0ea));
    }

    #[test]
    fn the_picture_for_a_size_is_found() {
        // two pictures, 16 and 32 px wide, with the data "a" and "bc"
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        for (width, len, at) in [(32u8, 2u8, 39u8), (16, 1, 38)] {
            ico.extend([width, width, 0, 0, 1, 0, 32, 0, len, 0, 0, 0, at, 0, 0, 0]);
        }
        ico.extend(b"abc");
        assert_eq!(picture(&ico, 16), Some(&b"a"[..]));
        assert_eq!(picture(&ico, 20), Some(&b"bc"[..]));
        assert_eq!(picture(&ico, 64), Some(&b"bc"[..]));
        assert_eq!(picture(&ico[..30], 16), None);
    }

    #[test]
    fn a_process_without_windows_is_not_found() {
        // the test runner has no visible top-level window; pid 0 never has one
        assert!(!focus_window_of(0));
    }
}
