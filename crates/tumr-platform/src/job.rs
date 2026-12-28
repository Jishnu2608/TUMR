//! Windows Job Objects: a process group that is killed as a whole.
//!
//! The Supervisor (DEV-004) puts every tool it starts (emulator, Gradle, Metro, Flutter)
//! into a job with "kill on close". When the job is dropped — or the Core crashes and the
//! OS closes the handle — the whole process tree ends, so no orphans are left behind.
//! Processes started by a member are automatically members too.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// A Job Object that terminates all member processes when dropped.
#[derive(Debug)]
pub struct KillOnCloseJob {
    handle: HANDLE,
}

// SAFETY: a job handle may be used from any thread; the Windows job APIs are thread-safe.
unsafe impl Send for KillOnCloseJob {}
// SAFETY: see above; methods take &self and only pass the handle to thread-safe APIs.
unsafe impl Sync for KillOnCloseJob {}

impl KillOnCloseJob {
    /// Creates an anonymous job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and name create an anonymous job; result checked below.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self { handle };
        // SAFETY: plain-data struct; zero is valid before setting the flag.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(std::mem::size_of_val(&info)).unwrap_or(0);
        // SAFETY: `info` is the struct type that matches JobObjectExtendedLimitInformation and `size` is its size.
        let ok = unsafe {
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Adds a spawned child process (and its future descendants) to the job.
    pub fn assign(&self, child: &Child) -> io::Result<()> {
        let process: HANDLE = child.as_raw_handle().cast();
        // SAFETY: both handles are valid for the duration of this call.
        if unsafe { AssignProcessToJobObject(self.handle, process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Terminates every process in the job immediately.
    pub fn terminate(&self, exit_code: u32) -> io::Result<()> {
        // SAFETY: valid job handle.
        if unsafe { TerminateJobObject(self.handle, exit_code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// How many processes are still in the job (`None` if the query fails).
    #[must_use]
    pub fn active_processes(&self) -> Option<u32> {
        // SAFETY: plain-data struct; zero is a valid initial value.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let size = u32::try_from(std::mem::size_of_val(&info)).unwrap_or(0);
        // SAFETY: `info` matches JobObjectBasicAccountingInformation and `size` is its size.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(info.ActiveProcesses)
    }

    /// OPT-138: the members of the job: what was put in and everything that was started from
    /// there. Whoever is on this list is certainly ours. Empty if the query fails.
    #[must_use]
    pub fn pids(&self) -> Vec<u32> {
        // two counts, then the ids; pointer-sized elements keep the alignment Windows wants
        const HEAD: usize = 8 / std::mem::size_of::<usize>();
        let mut room = 256usize;
        loop {
            let mut buf = vec![0usize; HEAD + room];
            let size = u32::try_from(buf.len() * std::mem::size_of::<usize>()).unwrap_or(0);
            // SAFETY: `buf` is `size` bytes, aligned for JOBOBJECT_BASIC_PROCESS_ID_LIST.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.handle,
                    JobObjectBasicProcessIdList,
                    buf.as_mut_ptr().cast(),
                    size,
                    std::ptr::null_mut(),
                )
            };
            // SAFETY: the buffer begins with the two u32 counts of the struct.
            let [all, listed] = unsafe { *buf.as_ptr().cast::<[u32; 2]>() };
            if ok != 0 {
                return buf[HEAD..]
                    .iter()
                    .take(listed as usize)
                    .filter_map(|p| u32::try_from(*p).ok())
                    .collect();
            }
            // ERROR_MORE_DATA: the list is longer than the room for it
            if io::Error::last_os_error().raw_os_error() != Some(234) || room > 60_000 {
                return Vec::new();
            }
            room = (all as usize + 64).max(room * 2);
        }
    }

    /// Waits until no process is left in the job (termination is asynchronous: files and the
    /// working folder of a terminated process stay in use for a moment). False on timeout.
    #[must_use]
    pub fn wait_empty(&self, limit: std::time::Duration) -> bool {
        let end = std::time::Instant::now() + limit;
        loop {
            match self.active_processes() {
                Some(0) => return true,
                None => return false,
                Some(_) if std::time::Instant::now() >= end => return false,
                Some(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        // SAFETY: closes our only handle; with KILL_ON_JOB_CLOSE this ends all members.
        unsafe { CloseHandle(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{descendants, is_running};
    use std::process::Command;
    use std::time::{Duration, Instant};

    fn wait_until(mut cond: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// OPT-138: what our program starts is on the list; what somebody else starts is not. The
    /// functions of OPT-136, 137 and 139 work on such a program.
    #[test]
    fn the_list_has_ours_and_only_ours() {
        use crate::process::{cpu_time, end, leave_free, private_bytes};
        let ping = || {
            let mut c = Command::new("cmd.exe");
            c.args(["/C", "ping -n 60 127.0.0.1 >NUL"]);
            c.spawn().unwrap()
        };
        let job = KillOnCloseJob::new().unwrap();
        // into the job at once: what a program started before does not follow it
        let mut ours = ping();
        job.assign(&ours).unwrap();
        let mut other = ping();
        assert!(wait_until(|| job.pids().len() >= 2), "cmd and its ping");
        let pids = job.pids();
        assert!(pids.contains(&ours.id()) && !pids.contains(&other.id()));
        assert!(pids.iter().all(|p| private_bytes(*p).unwrap() > 0));
        assert!(pids.iter().all(|p| cpu_time(*p).is_ok()));
        for free in [1, 0] {
            for p in &pids {
                leave_free(*p, free).unwrap();
            }
        }
        for p in &pids {
            end(*p).unwrap();
        }
        assert!(wait_until(|| job.pids().is_empty()));
        assert!(is_running(other.id()).unwrap(), "not ours: untouched");
        for p in descendants(other.id()).unwrap() {
            let _ = end(p.pid);
        }
        let _ = (other.kill(), other.wait(), ours.wait());
    }

    /// cmd.exe starts a ping grandchild; dropping the job must end both.
    #[test]
    fn dropping_job_kills_child_and_grandchild() {
        let job = KillOnCloseJob::new().unwrap();
        let mut child = Command::new("cmd.exe")
            .args(["/c", "ping -n 60 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        job.assign(&child).unwrap();

        let mut grandchild = None;
        assert!(
            wait_until(|| {
                grandchild = descendants(child.id())
                    .unwrap()
                    .into_iter()
                    .find(|p| p.exe_name.eq_ignore_ascii_case("PING.EXE"));
                grandchild.is_some()
            }),
            "ping grandchild did not start"
        );
        let grandchild = grandchild.unwrap();

        drop(job);

        assert!(
            wait_until(|| child.try_wait().unwrap().is_some()),
            "child still running"
        );
        assert!(
            wait_until(|| !is_running(grandchild.pid).unwrap()),
            "grandchild still running"
        );
    }

    #[test]
    fn wait_empty_sees_the_members_go() {
        let job = KillOnCloseJob::new().unwrap();
        assert_eq!(job.active_processes(), Some(0));
        let mut child = Command::new("cmd.exe")
            .args(["/c", "ping -n 60 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        job.assign(&child).unwrap();
        assert!(job.active_processes().unwrap() >= 1);
        assert!(!job.wait_empty(std::time::Duration::from_millis(100)));
        job.terminate(1).unwrap();
        assert!(job.wait_empty(std::time::Duration::from_secs(10)));
        let _ = child.wait();
    }

    #[test]
    fn terminate_ends_members_with_exit_code() {
        let job = KillOnCloseJob::new().unwrap();
        let mut child = Command::new("cmd.exe")
            .args(["/c", "ping -n 60 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        job.assign(&child).unwrap();
        job.terminate(7).unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(7));
    }
}
