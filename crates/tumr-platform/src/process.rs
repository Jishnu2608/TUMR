//! Process inspection.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

/// Basic information about a running process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
}

/// Snapshot of all processes on the machine.
pub fn list_processes() -> io::Result<Vec<ProcessInfo>> {
    // SAFETY: plain snapshot call; result checked below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    // SAFETY: PROCESSENTRY32W is plain data; zero is a valid initial value.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0);
    // SAFETY: `snap` is a valid snapshot handle and `entry.dwSize` is set.
    let mut ok = unsafe { Process32FirstW(snap, &raw mut entry) } != 0;
    while ok {
        out.push(ProcessInfo {
            pid: entry.th32ProcessID,
            parent_pid: entry.th32ParentProcessID,
            exe_name: crate::wide::from_wide_buf(&entry.szExeFile)
                .to_string_lossy()
                .into_owned(),
        });
        // SAFETY: same handle and initialised entry as above.
        ok = unsafe { Process32NextW(snap, &raw mut entry) } != 0;
    }
    // SAFETY: closes the snapshot handle exactly once.
    unsafe { CloseHandle(snap) };
    Ok(out)
}

/// Runs `f` with a handle that may only ask for basic facts about the process.
fn with_process<T>(pid: u32, f: impl FnOnce(HANDLE) -> io::Result<T>) -> io::Result<T> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain call; the result is checked below.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    let r = f(h);
    // SAFETY: closes the handle opened above exactly once.
    unsafe { CloseHandle(h) };
    r
}

/// The full path of a running process's program.
pub fn image_path(pid: u32) -> io::Result<PathBuf> {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    with_process(pid, |h| {
        let mut buf = vec![0u16; 32_768];
        let mut len = u32::try_from(buf.len()).unwrap_or(0);
        // SAFETY: `h` is valid; `buf` holds `len` characters.
        if unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &raw mut len) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(PathBuf::from(crate::wide::from_wide_buf(&buf)))
    })
}

/// When a running process started.
pub fn started_at(pid: u32) -> io::Result<SystemTime> {
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    /// 1601-01-01 to 1970-01-01 in the 100 ns steps of a FILETIME.
    const TO_UNIX: u64 = 116_444_736_000_000_000;
    with_process(pid, |h| {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: `h` is valid and all four results point at local values.
        if unsafe {
            GetProcessTimes(
                h,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        let unix = ticks.saturating_sub(TO_UNIX);
        Ok(SystemTime::UNIX_EPOCH + Duration::from_micros(unix / 10))
    })
}

/// The processor time of a process and everything it started, since their start. What ended or
/// cannot be asked counts as nothing.
#[must_use]
pub fn tree_cpu_time(pid: u32) -> Duration {
    let children = descendants(pid).unwrap_or_default();
    std::iter::once(pid)
        .chain(children.iter().map(|p| p.pid))
        .filter_map(|p| cpu_time(p).ok())
        .sum()
}

fn cpu_time(pid: u32) -> io::Result<Duration> {
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    with_process(pid, |h| {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: `h` is valid and all four results point at local values.
        let ok = unsafe {
            GetProcessTimes(
                h,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // steps of 100 ns
        let steps = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Ok(Duration::from_micros((steps(kernel) + steps(user)) / 10))
    })
}

/// All descendants (children, grandchildren, …) of `pid`.
pub fn descendants(pid: u32) -> io::Result<Vec<ProcessInfo>> {
    let all = list_processes()?;
    let mut result = Vec::new();
    let mut frontier = vec![pid];
    while let Some(parent) = frontier.pop() {
        for p in all
            .iter()
            .filter(|p| p.parent_pid == parent && p.pid != parent)
        {
            if !result.iter().any(|r: &ProcessInfo| r.pid == p.pid) {
                frontier.push(p.pid);
                result.push(p.clone());
            }
        }
    }
    Ok(result)
}

/// Stops this process's stdin/stdout/stderr handles from being inherited by children.
///
/// Needed before starting a long-lived background process (the Runtime Core) from a
/// short-lived one (the `tumr` CLI): Windows passes *all* inheritable handles to a child, so the
/// Core would otherwise keep the CLI's output pipe open and anything capturing `tumr start`
/// output (scripts, coding agents) would wait forever for end-of-file.
pub fn disinherit_std_handles() -> io::Result<()> {
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle has no preconditions; it may return null or INVALID_HANDLE_VALUE.
        let h = unsafe { GetStdHandle(which) };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            continue;
        }
        // SAFETY: `h` is a valid handle of this process; only the inherit flag is cleared.
        if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) } == 0 {
            let err = io::Error::last_os_error();
            // Console handles on some systems reject the call; that is harmless (consoles are not pipes).
            if err.raw_os_error() != Some(6) {
                return Err(err);
            }
        }
    }
    Ok(())
}

/// Whether a process with this id currently exists.
pub fn is_running(pid: u32) -> io::Result<bool> {
    Ok(list_processes()?.iter().any(|p| p.pid == pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_is_listed() {
        let me = std::process::id();
        let all = list_processes().unwrap();
        assert!(all.iter().any(|p| p.pid == me));
        assert!(is_running(me).unwrap());
    }

    #[test]
    fn program_and_start_time_of_a_process() {
        let me = std::process::id();
        let exe = std::env::current_exe().unwrap();
        assert_eq!(image_path(me).unwrap().file_name(), exe.file_name());
        let age = SystemTime::now()
            .duration_since(started_at(me).unwrap())
            .unwrap();
        assert!(age < Duration::from_secs(3600), "{age:?}");
    }

    #[test]
    fn child_is_found_as_descendant() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let mut found = false;
        for _ in 0..50 {
            if descendants(std::process::id())
                .unwrap()
                .iter()
                .any(|p| p.pid == child.id())
            {
                found = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        assert!(found);
    }
}
