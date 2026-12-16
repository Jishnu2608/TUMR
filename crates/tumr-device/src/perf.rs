//! USB-404: a basic performance view of one app on a device — memory (`dumpsys meminfo`), CPU
//! (`top`), and the last start-up time Android logged ("Displayed <pkg>/…: +345ms"). Basic on
//! purpose: a snapshot, not a profiler (no traces, no per-thread or per-frame data, no history).

use serde::Serialize;

use crate::adb;

/// What TUMR says about the numbers (shown with them).
pub const LIMITS: &str = "Basic snapshot, not a profiler: memory from `dumpsys meminfo` (PSS/RSS), CPU from one `top` sample, start-up time from Android's \"Displayed\" log line. For traces, frames and allocations use Android Studio's profiler.";

/// A snapshot of one app.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AppPerf {
    pub package: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Proportional set size, all of the app (KB).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pss_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rss_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub java_heap_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_heap_kb: Option<u64>,
    /// CPU in percent of one core, from one `top` sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f32>,
    /// TB-24: each process of the app (`com.x`, `com.x:rn1`, …); the fields above are their sums.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub processes: Vec<ProcessPerf>,
}

/// One process of the app (TB-24).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ProcessPerf {
    pub name: String,
    pub pid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pss_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rss_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f32>,
}

/// One measured process with its Java and native heap (KB), for [`totals`].
pub type Measured = (ProcessPerf, Option<u64>, Option<u64>);

/// TB-24: the app's totals from its processes, in an [`AppPerf`] without package or list
/// (a field stays empty when no process has it).
#[must_use]
pub fn totals(procs: &[Measured]) -> AppPerf {
    fn sum<T: std::iter::Sum + Copy>(v: impl Iterator<Item = Option<T>>) -> Option<T> {
        let v: Vec<T> = v.flatten().collect();
        (!v.is_empty()).then(|| v.into_iter().sum())
    }
    AppPerf {
        pss_kb: sum(procs.iter().map(|(p, _, _)| p.pss_kb)),
        rss_kb: sum(procs.iter().map(|(p, _, _)| p.rss_kb)),
        java_heap_kb: sum(procs.iter().map(|(_, j, _)| *j)),
        native_heap_kb: sum(procs.iter().map(|(_, _, n)| *n)),
        cpu_percent: sum(procs.iter().map(|(p, _, _)| p.cpu_percent)),
        ..AppPerf::default()
    }
}

/// Memory numbers from `dumpsys meminfo <package>` (App Summary / totals).
#[must_use]
pub fn parse_meminfo(text: &str) -> (Option<u64>, Option<u64>, Option<u64>, Option<u64>) {
    let num_after = |line: &str, key: &str| -> Option<u64> {
        let i = line.find(key)?;
        line[i + key.len()..]
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let (mut pss, mut rss, mut java, mut native) = (None, None, None, None);
    for l in text.lines() {
        let t = l.trim();
        if pss.is_none() {
            pss = num_after(t, "TOTAL PSS:");
        }
        if rss.is_none() {
            rss = num_after(t, "TOTAL RSS:");
        }
        // older Android: `TOTAL:  45923 …` (PSS first)
        if pss.is_none() && t.starts_with("TOTAL:") {
            pss = num_after(t, "TOTAL:");
        }
        if java.is_none() && t.starts_with("Java Heap:") {
            java = num_after(t, "Java Heap:");
        }
        if native.is_none() && t.starts_with("Native Heap:") {
            native = num_after(t, "Native Heap:");
        }
    }
    (pss, rss, java, native)
}

/// %CPU of `pid` from `top -b -n 1 -p <pid>` (toybox: the column after the state letter).
#[must_use]
pub fn parse_top(text: &str, pid: u32) -> Option<f32> {
    let header = text
        .lines()
        .find(|l| l.contains("PID") && l.contains("CPU"))?;
    let cols: Vec<&str> = header.split_whitespace().collect();
    // `S[%CPU]` is one header word but two value columns (state, CPU)
    let mut idx = None;
    let mut offset = 0;
    for (i, c) in cols.iter().enumerate() {
        if c.contains("%CPU") {
            idx = Some(i + offset + usize::from(c.starts_with("S[")));
            break;
        }
        if c.starts_with("S[") {
            offset += 1;
        }
    }
    let idx = idx?;
    let row = text.lines().find(|l| {
        l.split_whitespace()
            .next()
            .is_some_and(|p| p.parse::<u32>().ok() == Some(pid))
    })?;
    row.split_whitespace().nth(idx)?.parse().ok()
}

/// Android's start-up time of `package` from a log line
/// (`ActivityTaskManager: Displayed com.x/.Main for user 0: +345ms` or `+1s234ms`).
#[must_use]
pub fn parse_displayed(line: &str, package: &str) -> Option<u64> {
    let rest = line.split("Displayed ").nth(1)?;
    if !rest.starts_with(&format!("{package}/")) {
        return None;
    }
    let t = rest.rsplit('+').next()?.trim();
    let t = t.split_whitespace().next()?.trim_end_matches(')');
    // `345ms`, `1s234ms`, `2s`
    let (secs, ms) = if let Some(body) = t.strip_suffix("ms") {
        match body.split_once('s') {
            Some((s, m)) => (s, m),
            None => ("0", body),
        }
    } else {
        (t.strip_suffix('s')?, "0")
    };
    Some(secs.parse::<u64>().ok()? * 1000 + ms.parse::<u64>().ok()?)
}

/// A snapshot of `package` on `serial` (fields stay empty where the device does not answer).
#[must_use]
pub fn app_perf(port: u16, serial: &str, package: &str) -> AppPerf {
    let mut p = AppPerf {
        package: package.to_string(),
        ..AppPerf::default()
    };
    if !crate::app::valid_package(package) {
        return p;
    }
    // TB-24: every process of the app, not only the one named like the package
    let procs = crate::app::pids(port, serial, package);
    p.pid = procs.first().map(|(pid, _)| *pid);
    if procs.is_empty() {
        return p;
    }
    let list: Vec<String> = procs.iter().map(|(pid, _)| pid.to_string()).collect();
    let top =
        adb::shell(port, serial, &format!("top -b -n 1 -p {}", list.join(","))).unwrap_or_default();
    let measured: Vec<Measured> = procs
        .iter()
        .map(|(pid, name)| {
            let mem =
                adb::shell(port, serial, &format!("dumpsys meminfo {pid}")).unwrap_or_default();
            let (pss, rss, java, native) = parse_meminfo(&mem);
            let proc = ProcessPerf {
                name: name.clone(),
                pid: *pid,
                pss_kb: pss,
                rss_kb: rss,
                cpu_percent: parse_top(&top, *pid),
            };
            (proc, java, native)
        })
        .collect();
    let t = totals(&measured);
    p.pss_kb = t.pss_kb;
    p.rss_kb = t.rss_kb;
    p.java_heap_kb = t.java_heap_kb;
    p.native_heap_kb = t.native_heap_kb;
    p.cpu_percent = t.cpu_percent;
    p.processes = measured.into_iter().map(|(pr, _, _)| pr).collect();
    p
}

#[cfg(test)]
mod tests {

    /// TB-24: the app's memory is the sum of its processes, each listed.
    #[test]
    fn memory_of_all_processes_is_summed() {
        let pr = |name: &str, pid, pss, cpu| ProcessPerf {
            name: name.into(),
            pid,
            pss_kb: pss,
            rss_kb: pss.map(|v| v * 2),
            cpu_percent: cpu,
        };
        let main = (
            pr("com.x", 1, Some(80_000), Some(1.5)),
            Some(10_000),
            Some(20_000),
        );
        let dart = (
            pr("com.x:dart", 2, Some(195_000), Some(4.0)),
            Some(5_000),
            Some(150_000),
        );
        let t = totals(&[main.clone(), dart]);
        assert_eq!(t.pss_kb, Some(275_000), "195 MB of :dart counted");
        assert_eq!(
            (t.rss_kb, t.java_heap_kb, t.native_heap_kb),
            (Some(550_000), Some(15_000), Some(170_000))
        );
        assert_eq!(t.cpu_percent, Some(5.5));
        assert_eq!(totals(&[main]).pss_kb, Some(80_000));
        assert_eq!(totals(&[]).pss_kb, None);
    }

    use super::*;

    const MEMINFO: &str = "Applications Memory Usage (in Kilobytes):\n** MEMINFO in pid 4242 [com.x.calc] **\n                   Pss  Private  Private  SwapPss      Rss\n                 Total    Dirty    Clean    Dirty    Total\n  Native Heap     5068     5000        0       12     5560\n  Dalvik Heap     3120     3100        0        0     8000\n        TOTAL    45923    20000    10000      123   130608\n\n App Summary\n                       Pss(KB)                        Rss(KB)\n                        ------                         ------\n           Java Heap:     4312                          16620\n         Native Heap:     5068                           5560\n               TOTAL PSS:    45923            TOTAL RSS:   130608       TOTAL SWAP PSS:      123\n";

    #[test]
    fn memory() {
        assert_eq!(
            parse_meminfo(MEMINFO),
            (Some(45923), Some(130_608), Some(4312), Some(5068))
        );
        let old = "  TOTAL:    30000      TOTAL SWAP PSS:      0\n";
        assert_eq!(parse_meminfo(old).0, Some(30000));
        assert_eq!(
            parse_meminfo("No process found for: com.x"),
            (None, None, None, None)
        );
    }

    #[test]
    fn cpu() {
        let top = "Tasks: 1 total\n  PID USER         PR  NI VIRT  RES  SHR S[%CPU] %MEM     TIME+ ARGS\n 4242 u0_a301      10 -10  16G 130M  90M S 12.3   1.0   0:01.23 com.x.calc\n";
        assert_eq!(parse_top(top, 4242), Some(12.3));
        assert_eq!(parse_top(top, 1), None);
    }

    #[test]
    fn startup() {
        let l =
            "1.0 1 1 I ActivityTaskManager: Displayed com.x.calc/.MainActivity for user 0: +345ms";
        assert_eq!(parse_displayed(l, "com.x.calc"), Some(345));
        let l2 = "I ActivityTaskManager: Displayed com.x.calc/.MainActivity: +1s234ms";
        assert_eq!(parse_displayed(l2, "com.x.calc"), Some(1234));
        assert_eq!(parse_displayed(l, "com.other"), None);
    }
}

/// USB-502-Q1: how much of its log a device keeps (`logcat -g`) and how many seconds that is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LogWindow {
    pub buffer_kib: u64,
    pub seconds: u64,
}

/// The main buffer's size from `logcat -g -b main` (`… ring buffer is 256 KiB (…`).
#[must_use]
pub fn parse_buffer_kib(text: &str) -> Option<u64> {
    let rest = text.split("ring buffer is ").nth(1)?;
    let mut it = rest.split_whitespace();
    let n: u64 = it.next()?.parse().ok()?;
    Some(match it.next()? {
        "MiB" => n * 1024,
        "KiB" => n,
        "B" => n / 1024,
        _ => return None,
    })
}

/// Unix seconds of a `-v epoch` line (`1700000000.512  4242 …`).
#[must_use]
pub fn epoch_of(line: &str) -> Option<u64> {
    line.split_whitespace()
        .next()?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Measures the device's log window (read only).
#[must_use]
pub fn log_window(port: u16, serial: &str) -> Option<LogWindow> {
    let kib = parse_buffer_kib(&adb::shell(port, serial, "logcat -g -b main").ok()?)?;
    let first = adb::shell(port, serial, "logcat -d -b main -v epoch | head -n 5").ok()?;
    let last = adb::shell(port, serial, "logcat -d -b main -v epoch -t 1").ok()?;
    let a = first.lines().find_map(epoch_of)?;
    let b = last.lines().rev().find_map(epoch_of)?;
    Some(LogWindow {
        buffer_kib: kib,
        seconds: b.saturating_sub(a),
    })
}

/// The note shown with a device's log when it keeps less than two minutes.
#[must_use]
pub fn log_window_note(w: LogWindow) -> Option<String> {
    (w.seconds < 120).then(|| {
        format!(
            "This phone keeps only about {} s of log ({} KiB). TUMR reads it live while a session runs, so lines are kept from then on; older lines are gone. To keep more on the phone, raise Developer options → Logger buffer sizes (TUMR never changes it).",
            w.seconds.max(1),
            w.buffer_kib
        )
    })
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn log_window() {
        let g = "main: ring buffer is 256 KiB (245 KiB consumed, 770 KiB readable), max entry is 5120 B";
        assert_eq!(parse_buffer_kib(g), Some(256));
        assert_eq!(
            parse_buffer_kib("main: ring buffer is 16 MiB (1 MiB consumed)"),
            Some(16384)
        );
        assert_eq!(
            epoch_of("1700000000.512  4242  4242 I TumrHw: x"),
            Some(1_700_000_000)
        );
        assert_eq!(epoch_of("--------- beginning of main"), None);
        let w = LogWindow {
            buffer_kib: 256,
            seconds: 11,
        };
        assert!(log_window_note(w).unwrap().contains("about 11 s"));
        assert!(log_window_note(LogWindow {
            buffer_kib: 16384,
            seconds: 900
        })
        .is_none());
    }
}
