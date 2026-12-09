//! HW-06: the hardware capability profile — one place that turns host facts into what TUMR can
//! do on this PC, with a reason for each answer.
//!
//! Detection lives in the probes (`host`, `tumr_platform::system`); this module only decides.
//! Services ask it instead of checking architectures or accelerators themselves:
//! [`emulator_abi`] for system images and AVDs, [`crate::readiness`] for setup, the resolver's
//! plan for the Arm PC block. Statuses describe what was detected, never what the hardware could
//! do in theory: the preview's drawing is only known once its window opens, so it is `unknown`
//! here.

use serde::{Deserialize, Serialize};

use crate::model::HostInfo;
use crate::readiness::{host_arch_supported, UNSUPPORTED_ARCH};

/// How a capability stands on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Supported,
    /// Works with a limit (slower, a fallback).
    Degraded,
    Unsupported,
    /// Not decided by a scan (checked when used).
    Unknown,
    /// Not built into TUMR yet.
    NotImplemented,
}

/// One capability and why it has its status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    /// `android_build`, `android_emulator`, `emulator_acceleration`, `software_rendering`,
    /// `preview`, `physical_device`.
    pub id: String,
    pub status: Status,
    pub reason: String,
}

/// HW-07: an active display adapter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gpu {
    pub name: String,
    /// `Intel`, `NVIDIA`, `AMD`, `Qualcomm`, `Microsoft`, or the PCI vendor id.
    pub vendor: Option<String>,
    pub driver_version: Option<String>,
    /// Microsoft Basic Display Adapter: no graphics driver for this device.
    pub basic: bool,
}

/// Vendor name for a PCI vendor id.
#[must_use]
pub fn vendor_name(id: &str) -> String {
    match id.to_ascii_uppercase().as_str() {
        "8086" => "Intel".into(),
        "10DE" => "NVIDIA".into(),
        "1002" | "1022" => "AMD".into(),
        "5143" | "4D4F" => "Qualcomm".into(),
        "1414" => "Microsoft".into(),
        other => format!("PCI vendor {other}"),
    }
}

/// HW-07: only Windows' fallback display driver is active: the emulator's `host` mode cannot
/// work. `false` when no adapter was found (unknown, never a block).
#[must_use]
pub fn basic_display_only(gpus: &[Gpu]) -> bool {
    !gpus.is_empty() && gpus.iter().all(|g| g.basic)
}

/// HW-07: one text for "which graphics drivers": the versions of the real adapters, sorted and
/// joined (hybrid laptops have two). `None` without a real driver.
#[must_use]
pub fn driver_fingerprint(gpus: &[Gpu]) -> Option<String> {
    let mut v: Vec<&str> = gpus
        .iter()
        .filter(|g| !g.basic)
        .filter_map(|g| g.driver_version.as_deref())
        .collect();
    v.sort_unstable();
    v.dedup();
    (!v.is_empty()).then(|| v.join("+"))
}

/// The display adapters on this PC.
#[must_use]
pub fn system_gpus() -> Vec<Gpu> {
    tumr_platform::system::display_adapters()
        .into_iter()
        .map(|a| Gpu {
            vendor: a.vendor_id.as_deref().map(vendor_name),
            name: a.name,
            driver_version: a.driver_version,
            basic: a.basic,
        })
        .collect()
}

/// HW-09: one render check (filled in by the Core from its history file).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderCheck {
    pub at_unix: u64,
    /// `boot`, `app`, `restart`, `software`.
    pub what: String,
    pub gpu: Option<String>,
    pub ok: bool,
    pub detail: String,
}

/// The emulator's GPU mode as the Core last used or remembered it (filled in by the Core).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmulatorGraphics {
    pub mode: Option<String>,
    /// `requested`, `settings`, `remembered`, `default`, `fallback`.
    pub source: Option<String>,
}

/// Everything TUMR knows about this PC's hardware, and what follows from it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capabilities {
    /// The machine's architecture (`x86_64`, `aarch64`, `x86`, `unknown`).
    pub native_arch: String,
    /// The architecture TUMR itself was built for.
    pub process_arch: String,
    /// TUMR runs under Windows' emulation (for example x64 TUMR on an Arm PC).
    pub emulated: bool,
    pub cpu_vendor: Option<String>,
    pub cpu_model: Option<String>,
    pub logical_processors: u32,
    /// HW-07: active display adapters (empty when Windows listed none).
    pub gpus: Vec<Gpu>,
    /// The system image ABI the emulator uses here; `None` where no emulator can run.
    pub emulator_abi: Option<String>,
    pub emulator_graphics: EmulatorGraphics,
    /// HW-09: the last render checks, oldest first (filled in by the Core).
    pub render_checks: Vec<RenderCheck>,
    pub items: Vec<Capability>,
}

impl Capabilities {
    /// The status of one capability (`Unknown` when it is not listed).
    #[must_use]
    pub fn status(&self, id: &str) -> Status {
        self.items
            .iter()
            .find(|c| c.id == id)
            .map_or(Status::Unknown, |c| c.status)
    }
}

/// The emulator system image ABI for a machine architecture: `x86_64` on Intel / AMD PCs; `None`
/// on PCs where the Android Emulator does not run (Arm, 32-bit), see [`host_arch_supported`].
#[must_use]
pub fn emulator_abi(native_arch: &str) -> Option<&'static str> {
    host_arch_supported(native_arch).then_some("x86_64")
}

/// Host facts that are not part of [`HostInfo`] (probed by `tumr_platform`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probed {
    pub process_arch: String,
    pub cpu_vendor: Option<String>,
    pub cpu_model: Option<String>,
    pub logical_processors: u32,
    pub gpus: Vec<Gpu>,
}

impl Probed {
    /// Reads them on this PC.
    #[must_use]
    pub fn system() -> Self {
        let cpu = tumr_platform::system::cpu_info();
        Self {
            process_arch: tumr_platform::system::process_arch().to_string(),
            cpu_vendor: cpu.vendor,
            cpu_model: cpu.model,
            logical_processors: cpu.logical_processors,
            gpus: system_gpus(),
        }
    }
}

/// The `android_emulator` capability: the processor, then hardware virtualization.
fn emulator_item(host: &HostInfo, arch_ok: bool, arm_reason: &str) -> Capability {
    let cap = |id: &str, status, reason: &str| Capability {
        id: id.into(),
        status,
        reason: reason.into(),
    };
    if !arch_ok {
        cap("android_emulator", Status::Unsupported, arm_reason)
    } else if host.virtualization.acceleration_available {
        cap(
            "android_emulator",
            Status::Supported,
            "hardware virtualization is available (WHPX or AEHD)",
        )
    } else if let Some(note) = &host.virtualization.note {
        cap(
            "android_emulator",
            Status::Unsupported,
            &format!("no hardware virtualization: {note}"),
        )
    } else {
        cap(
            "android_emulator",
            Status::Unsupported,
            "no hardware virtualization: turn on Windows Hypervisor Platform (`tumr admin enable-whpx`) or VT-x / AMD-V in the firmware settings",
        )
    }
}

/// Decides the profile (pure: unit-tested with made-up hosts).
#[must_use]
pub fn evaluate(host: &HostInfo, probed: &Probed) -> Capabilities {
    let arch_ok = host_arch_supported(&host.arch);
    let cap = |id: &str, status, reason: &str| Capability {
        id: id.into(),
        status,
        reason: reason.into(),
    };
    let arm_reason = format!("needs {UNSUPPORTED_ARCH}");
    let mut items = vec![if arch_ok {
        cap(
            "android_build",
            Status::Supported,
            "x64 processor: TUMR's JDK, Node, Flutter and Android tools run here",
        )
    } else {
        cap("android_build", Status::Unsupported, &arm_reason)
    }];
    let emulator = emulator_item(host, arch_ok, &arm_reason);
    let emulator_ok = emulator.status == Status::Supported;
    items.push(emulator);
    let basic = basic_display_only(&probed.gpus);
    items.push(if emulator_ok && basic {
        cap(
            "emulator_acceleration",
            Status::Unsupported,
            "no graphics driver is installed (Microsoft Basic Display Adapter): the emulator uses software graphics; install your graphics card's driver for full speed",
        )
    } else if emulator_ok {
        cap(
            "emulator_acceleration",
            Status::Supported,
            "the emulator draws with the graphics card (`host`); TUMR restarts it, or switches to software graphics, when that fails",
        )
    } else {
        cap(
            "emulator_acceleration",
            Status::Unsupported,
            "the emulator cannot run on this PC",
        )
    });
    items.push(if emulator_ok {
        cap(
            "software_rendering",
            Status::Degraded,
            "available as a fallback (`swiftshader`): works, but the preview is slower",
        )
    } else {
        cap(
            "software_rendering",
            Status::Unsupported,
            "the emulator cannot run on this PC",
        )
    });
    items.push(cap(
        "preview",
        if emulator_ok {
            Status::Unknown
        } else {
            Status::Unsupported
        },
        if emulator_ok {
            "decided when the preview window opens: WebGL2, else a plain 2D canvas"
        } else {
            "needs a running emulator"
        },
    ));
    // UX-AUDIT-01 C-01: USB phones work on x64 PCs since 0.1.37 (`tumr doctor` lists them)
    items.push(if arch_ok {
        cap(
            "physical_device",
            Status::Supported,
            "Android 10 or later on USB, with USB debugging on (`tumr device list`)",
        )
    } else {
        // the build tools TUMR installs need an x64 PC; phones on Arm PCs are not supported yet
        cap(
            "physical_device",
            Status::NotImplemented,
            "physical Android phones on Arm PCs are not supported yet",
        )
    });
    Capabilities {
        native_arch: host.arch.clone(),
        process_arch: probed.process_arch.clone(),
        emulated: !probed.process_arch.is_empty()
            && host.arch != "unknown"
            && probed.process_arch != host.arch,
        cpu_vendor: probed.cpu_vendor.clone(),
        cpu_model: probed.cpu_model.clone(),
        logical_processors: probed.logical_processors,
        gpus: probed.gpus.clone(),
        emulator_abi: emulator_abi(&host.arch).map(str::to_string),
        emulator_graphics: EmulatorGraphics::default(),
        render_checks: Vec::new(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(arch: &str, accel: bool) -> HostInfo {
        let mut h = crate::readiness::tests::empty_report().host;
        h.arch = arch.into();
        h.virtualization.acceleration_available = accel;
        h
    }

    fn probed(arch: &str) -> Probed {
        Probed {
            process_arch: arch.into(),
            cpu_vendor: Some("GenuineIntel".into()),
            cpu_model: Some("Some CPU".into()),
            logical_processors: 8,
            gpus: vec![gpu("Intel(R) Arc(TM) 140V GPU", "32.0.101.8860", false)],
        }
    }

    fn gpu(name: &str, driver: &str, basic: bool) -> Gpu {
        Gpu {
            name: name.into(),
            vendor: None,
            driver_version: Some(driver.into()),
            basic,
        }
    }

    #[test]
    fn intel_or_amd_with_virtualization_runs_everything() {
        let c = evaluate(&host("x86_64", true), &probed("x86_64"));
        assert_eq!(c.status("android_build"), Status::Supported);
        assert_eq!(c.status("android_emulator"), Status::Supported);
        assert_eq!(c.status("software_rendering"), Status::Degraded);
        assert_eq!(
            c.status("preview"),
            Status::Unknown,
            "known only in the window"
        );
        assert_eq!(c.status("physical_device"), Status::Supported);
        assert_eq!(c.emulator_abi.as_deref(), Some("x86_64"));
        assert!(!c.emulated);
    }

    #[test]
    fn graphics_drivers() {
        let arc = gpu("Arc", "32.0.101.8860", false);
        let nv = gpu("RTX", "32.0.15.6094", false);
        let basic = gpu("Microsoft Basic Display Adapter", "10.0.26100", true);
        assert!(!basic_display_only(&[]), "nothing found is not a block");
        assert!(basic_display_only(std::slice::from_ref(&basic)));
        assert!(!basic_display_only(&[arc.clone(), basic.clone()]));
        assert_eq!(
            driver_fingerprint(&[nv.clone(), arc.clone()]).as_deref(),
            Some("32.0.101.8860+32.0.15.6094")
        );
        assert_eq!(
            driver_fingerprint(&[arc, nv]).as_deref(),
            Some("32.0.101.8860+32.0.15.6094")
        );
        assert_eq!(driver_fingerprint(std::slice::from_ref(&basic)), None);
        assert_eq!(vendor_name("10de"), "NVIDIA");
        let mut p = probed("x86_64");
        p.gpus = vec![basic];
        let c = evaluate(&host("x86_64", true), &p);
        assert_eq!(c.status("emulator_acceleration"), Status::Unsupported);
        assert_eq!(
            c.status("android_emulator"),
            Status::Supported,
            "software graphics still runs it"
        );
    }

    #[test]
    fn no_virtualization_still_builds() {
        let c = evaluate(&host("x86_64", false), &probed("x86_64"));
        assert_eq!(c.status("android_build"), Status::Supported);
        assert_eq!(c.status("android_emulator"), Status::Unsupported);
        assert!(c.items[1].reason.contains("enable-whpx"));
        assert_eq!(c.status("preview"), Status::Unsupported);
    }

    #[test]
    fn arm_pc_under_emulation() {
        let c = evaluate(&host("aarch64", false), &probed("x86_64"));
        assert!(c.emulated, "x64 TUMR on an Arm PC");
        assert_eq!(c.status("android_build"), Status::Unsupported);
        assert_eq!(c.status("android_emulator"), Status::Unsupported);
        assert!(c.items[0].reason.contains("Arm"));
        assert_eq!(c.emulator_abi, None);
        // C-01: phones are supported on x64 PCs only
        assert_eq!(c.status("physical_device"), Status::NotImplemented);
        // an unknown answer from Windows is never a block, and never "emulated"
        let u = evaluate(&host("unknown", true), &probed("x86_64"));
        assert!(!u.emulated);
        assert_eq!(u.status("android_emulator"), Status::Supported);
    }

    #[test]
    fn older_reports_without_the_profile_still_load() {
        let c: Capabilities = serde_json::from_str("{}").unwrap();
        assert_eq!(c.status("android_emulator"), Status::Unknown);
    }
}
