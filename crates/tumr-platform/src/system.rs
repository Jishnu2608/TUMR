//! Host hardware and hypervisor facts (ENV-001, ENV-007).

use std::io;
use std::path::Path;

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::{
    GetNativeSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, PROCESSOR_ARCHITECTURE_AMD64,
    PROCESSOR_ARCHITECTURE_ARM64, PROCESSOR_ARCHITECTURE_INTEL, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::IsProcessorFeaturePresent;

use crate::wide::to_wide;

/// Physical memory in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

/// Physical memory of the machine.
pub fn memory() -> io::Result<Memory> {
    // SAFETY: plain-data struct; dwLength is set before the call as required.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(0);
    // SAFETY: `m` is a valid, correctly sized MEMORYSTATUSEX.
    if unsafe { GlobalMemoryStatusEx(&raw mut m) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Memory {
        total_bytes: m.ullTotalPhys,
        available_bytes: m.ullAvailPhys,
    })
}

/// Whether the PC runs on its battery now. False without a battery or when Windows does not know.
#[must_use]
pub fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: plain-data struct; zero is a valid initial value.
    let mut p: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: `p` is a valid out-pointer. 0: not plugged in; 1: plugged in; 255: not known.
    unsafe { GetSystemPowerStatus(&raw mut p) != 0 && p.ACLineStatus == 0 }
}

/// How long nobody has touched keyboard, mouse or touch screen in this Windows session.
#[must_use]
pub fn idle_for() -> std::time::Duration {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut last = LASTINPUTINFO {
        cbSize: u32::try_from(std::mem::size_of::<LASTINPUTINFO>()).unwrap_or(0),
        dwTime: 0,
    };
    // SAFETY: `last` is a valid, correctly sized LASTINPUTINFO.
    if unsafe { GetLastInputInfo(&raw mut last) } == 0 {
        return std::time::Duration::ZERO; // not known: as if somebody were there
    }
    // SAFETY: no preconditions. Both values begin again after 49 days, the difference holds.
    let now = unsafe { GetTickCount() };
    std::time::Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime)))
}

/// Disk space of the volume holding `path` (the path must exist).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    /// Free bytes available to the current user (respects quotas).
    pub free_bytes: u64,
    pub total_bytes: u64,
}

pub fn disk_space(path: &Path) -> io::Result<DiskSpace> {
    let w = to_wide(path.as_os_str());
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    // SAFETY: NUL-terminated path; three valid out-pointers.
    if unsafe {
        GetDiskFreeSpaceExW(
            w.as_ptr(),
            &raw mut free,
            &raw mut total,
            &raw mut total_free,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(DiskSpace {
        free_bytes: free,
        total_bytes: total,
    })
}

/// Native CPU architecture of the machine (not of this process): `x86_64`, `aarch64`, `x86`, or `unknown`.
#[must_use]
pub fn native_arch() -> &'static str {
    // USB-705: an x64 program emulated on an Arm PC is told "x64" by GetNativeSystemInfo;
    // IsWow64Process2 reports the real hardware in its native-machine value
    {
        use windows_sys::Win32::System::SystemInformation::{
            IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
            IMAGE_FILE_MACHINE_I386,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
        let (mut process, mut native): (IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE) = (0, 0);
        // SAFETY: the pseudo handle of this process and two valid out-pointers.
        let ok = unsafe { IsWow64Process2(GetCurrentProcess(), &raw mut process, &raw mut native) };
        if ok != 0 {
            match native {
                IMAGE_FILE_MACHINE_ARM64 => return "aarch64",
                IMAGE_FILE_MACHINE_AMD64 => return "x86_64",
                IMAGE_FILE_MACHINE_I386 => return "x86",
                _ => {}
            }
        }
    }
    // SAFETY: plain-data out struct, filled by the call.
    let mut si: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: `si` is a valid out-pointer.
    unsafe { GetNativeSystemInfo(&raw mut si) };
    // SAFETY: reading the architecture field of the union written by GetNativeSystemInfo.
    let arch = unsafe { si.Anonymous.Anonymous.wProcessorArchitecture };
    match arch {
        PROCESSOR_ARCHITECTURE_AMD64 => "x86_64",
        PROCESSOR_ARCHITECTURE_ARM64 => "aarch64",
        PROCESSOR_ARCHITECTURE_INTEL => "x86",
        _ => "unknown",
    }
}

/// HW-06: architecture this process was built for (`x86_64`, `aarch64`, `x86`). When it differs
/// from [`native_arch`], Windows runs the process under emulation (for example x64 TUMR on an Arm
/// PC).
#[must_use]
pub const fn process_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "unknown"
    }
}

/// HW-06: processor vendor and model as Windows records them (first processor), plus the number
/// of logical processors. Read-only; missing values stay `None` / 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CpuInfo {
    /// `GenuineIntel`, `AuthenticAMD`, `Qualcomm Technologies Inc`, …
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub logical_processors: u32,
}

/// Reads [`CpuInfo`] from `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`.
#[must_use]
pub fn cpu_info() -> CpuInfo {
    use crate::registry::{read_string, Hive};
    const KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    let read = |v: &str| {
        read_string(Hive::LocalMachine, KEY, v)
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    CpuInfo {
        vendor: read("VendorIdentifier"),
        model: read("ProcessorNameString"),
        logical_processors: std::thread::available_parallelism()
            .map_or(0, |n| u32::try_from(n.get()).unwrap_or(u32::MAX)),
    }
}

/// HW-07: an active display adapter, as Windows' video device map lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayAdapter {
    pub name: String,
    /// PCI vendor id (`8086` Intel, `10DE` NVIDIA, `1002` AMD, `5143` Qualcomm, `1414`
    /// Microsoft), from the driver's matching device id.
    pub vendor_id: Option<String>,
    pub driver_version: Option<String>,
    pub driver_provider: Option<String>,
    /// Microsoft Basic Display Adapter: no graphics driver installed for this device.
    pub basic: bool,
}

/// The vendor id in a device id such as `PCI\VEN_8086&DEV_64A0&…`.
#[must_use]
pub fn vendor_id_of(device_id: &str) -> Option<String> {
    let up = device_id.to_ascii_uppercase();
    let i = up.find("VEN_")?;
    let id: String = up[i + 4..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    (id.len() == 4).then_some(id)
}

/// Whether an adapter entry is Windows' fallback driver.
#[must_use]
pub fn is_basic_display(name: &str, device_id: &str, vendor_id: Option<&str>) -> bool {
    name.to_ascii_lowercase().contains("basic display")
        || name.to_ascii_lowercase().contains("basic render")
        || device_id.to_ascii_lowercase().contains("basicdisplay")
        || vendor_id == Some("1414")
}

/// Active display adapters (`HKLM\HARDWARE\DEVICEMAP\VIDEO` → each device's driver key), one per
/// adapter (a GPU with several outputs is listed once). Read-only; empty when nothing is found.
#[must_use]
pub fn display_adapters() -> Vec<DisplayAdapter> {
    use crate::registry::{read_dword, read_string, Hive};
    const MAP: &str = r"HARDWARE\DEVICEMAP\VIDEO";
    let max = read_dword(Hive::LocalMachine, MAP, "MaxObjectNumber")
        .ok()
        .flatten()
        .unwrap_or(0)
        .min(32);
    let mut out: Vec<DisplayAdapter> = Vec::new();
    for n in 0..=max {
        let Some(target) = read_string(Hive::LocalMachine, MAP, &format!(r"\Device\Video{n}"))
            .ok()
            .flatten()
        else {
            continue;
        };
        let Some(key) = machine_key(&target) else {
            continue;
        };
        let read = |v: &str| {
            read_string(Hive::LocalMachine, &key, v)
                .ok()
                .flatten()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        // the BasicDisplay service entry is always listed; only device keys have a description
        let Some(name) = read("DriverDesc") else {
            continue;
        };
        let device_id = read("MatchingDeviceId").unwrap_or_default();
        let vendor_id = vendor_id_of(&device_id);
        let a = DisplayAdapter {
            basic: is_basic_display(&name, &device_id, vendor_id.as_deref()),
            name,
            vendor_id,
            driver_version: read("DriverVersion"),
            driver_provider: read("ProviderName"),
        };
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// `\Registry\Machine\System\…` → `System\…` (keys outside HKLM are skipped).
fn machine_key(target: &str) -> Option<String> {
    const PREFIX: &str = r"\registry\machine\";
    let lower = target.to_ascii_lowercase();
    lower
        .starts_with(PREFIX)
        .then(|| target[PREFIX.len()..].to_string())
}

/// `PF_VIRT_FIRMWARE_ENABLED`: VT-x / AMD-V enabled in firmware.
///
/// Note (POC-000): Windows reports **false** while a hypervisor (Hyper-V/WHPX) is already
/// running, because the CPU feature is then owned by the hypervisor. Combine with
/// [`hypervisor_present`] and [`whpx_status`].
#[must_use]
pub fn virtualization_firmware_enabled() -> bool {
    const PF_VIRT_FIRMWARE_ENABLED: u32 = 21;
    // SAFETY: no preconditions.
    unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) != 0 }
}

/// Whether this OS runs on top of a hypervisor (CPUID leaf 1, ECX bit 31).
#[must_use]
pub fn hypervisor_present() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        #[allow(unused_unsafe)]
        // SAFETY: CPUID is always available on x86_64.
        let r = unsafe { std::arch::x86_64::__cpuid(1) };
        (r.ecx >> 31) & 1 == 1
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Windows Hypervisor Platform (the emulator's preferred accelerator) state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhpxStatus {
    /// API present and reports a running hypervisor: the emulator can use it.
    Usable,
    /// `WinHvPlatform.dll` exists but no hypervisor is running (feature on, but not active — reboot or firmware setting).
    NoHypervisor,
    /// The optional feature "Windows Hypervisor Platform" is not installed.
    NotInstalled,
    /// The capability query failed.
    Error(String),
}

/// Asks `WinHvPlatform.dll` (loaded dynamically, so a missing feature is not a crash) whether
/// a hypervisor is present.
#[must_use]
pub fn whpx_status() -> WhpxStatus {
    type WHvGetCapability =
        unsafe extern "system" fn(u32, *mut core::ffi::c_void, u32, *mut u32) -> i32;
    const WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT: u32 = 0;

    let name = to_wide("WinHvPlatform.dll");
    // SAFETY: NUL-terminated module name; the result is checked for null.
    let module = unsafe { LoadLibraryW(name.as_ptr()) };
    if module.is_null() {
        return WhpxStatus::NotInstalled;
    }
    // SAFETY: valid module handle and NUL-terminated ANSI symbol name.
    let proc = unsafe { GetProcAddress(module, c"WHvGetCapability".as_ptr().cast()) };
    let status = match proc {
        None => WhpxStatus::Error("WHvGetCapability not exported".into()),
        Some(p) => {
            // SAFETY: the export has exactly this documented signature.
            let f: WHvGetCapability = unsafe { std::mem::transmute(p) };
            let mut present: i32 = 0;
            let mut written = 0u32;
            // SAFETY: output buffer is a 4-byte BOOL as required for this capability code.
            let hr = unsafe {
                f(
                    WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT,
                    (&raw mut present).cast(),
                    4,
                    &raw mut written,
                )
            };
            if hr < 0 {
                WhpxStatus::Error(format!("WHvGetCapability failed: 0x{hr:08x}"))
            } else if present != 0 {
                WhpxStatus::Usable
            } else {
                WhpxStatus::NoHypervisor
            }
        }
    };
    // SAFETY: releases the reference taken by LoadLibraryW.
    unsafe { FreeLibrary(module) };
    status
}

/// Whether the Android Emulator Hypervisor Driver (AEHD) service is installed.
#[must_use]
pub fn aehd_installed() -> bool {
    crate::registry::read_string(
        crate::registry::Hive::LocalMachine,
        r"SYSTEM\CurrentControlSet\Services\aehd",
        "ImagePath",
    )
    .ok()
    .flatten()
    .is_some()
}

/// The IPv4 gateways of this PC's networks. On a phone's hotspot and over USB tethering, the phone.
#[must_use]
pub fn gateways() -> Vec<std::net::Ipv4Addr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpForwardTable, MIB_IPFORWARDROW, MIB_IPFORWARDTABLE,
    };

    let mut size = 0u32;
    // SAFETY: without a buffer it only says how large one must be.
    unsafe { GetIpForwardTable(std::ptr::null_mut(), &raw mut size, 0) };
    // u32 cells: the table starts with one and holds nothing with a stricter alignment
    let mut buffer = vec![0u32; (size as usize).div_ceil(4) + 64];
    size = u32::try_from(buffer.len() * 4).unwrap_or(0);
    let table = buffer.as_mut_ptr().cast::<MIB_IPFORWARDTABLE>();
    // SAFETY: `buffer` holds `size` bytes, aligned for the table.
    if unsafe { GetIpForwardTable(table, &raw mut size, 0) } != 0 {
        return Vec::new();
    }
    // SAFETY: Windows filled the table: the count, then as many rows, all inside `buffer`.
    let rows: &[MIB_IPFORWARDROW] = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*table).table).cast(),
            (*table).dwNumEntries as usize,
        )
    };
    let mut all: Vec<_> = rows
        .iter()
        .filter(|r| r.dwForwardDest == 0 && r.dwForwardMask == 0 && r.dwForwardNextHop != 0)
        // in the order of the network: its first byte is the first part of the address
        .map(|r| std::net::Ipv4Addr::from(r.dwForwardNextHop.to_ne_bytes()))
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_plausible() {
        let m = memory().unwrap();
        assert!(m.total_bytes > 1 << 30, "{m:?}");
        assert!(m.available_bytes <= m.total_bytes);
    }

    #[test]
    fn disk_space_of_temp_dir() {
        let d = disk_space(&std::env::temp_dir()).unwrap();
        assert!(d.total_bytes > 0 && d.free_bytes <= d.total_bytes, "{d:?}");
    }

    #[test]
    fn arch_is_known() {
        assert_ne!(native_arch(), "unknown");
        // HW-06: TUMR is built for x64 and CI / development PCs are x64
        assert_eq!(process_arch(), native_arch());
        let cpu = cpu_info();
        assert!(cpu.vendor.is_some() && cpu.model.is_some(), "{cpu:?}");
        assert!(cpu.logical_processors >= 1);
        // CI machines may have none (no GPU); whatever is listed has a name
        assert!(display_adapters().iter().all(|g| !g.name.is_empty()));
    }

    #[test]
    fn display_adapter_parsing() {
        assert_eq!(
            vendor_id_of(r"PCI\VEN_8086&DEV_64A0&SUBSYS_00000000").as_deref(),
            Some("8086")
        );
        assert_eq!(
            vendor_id_of(r"pci\ven_10de&dev_2820").as_deref(),
            Some("10DE")
        );
        assert_eq!(vendor_id_of(r"root\basicdisplay"), None);
        assert!(is_basic_display(
            "Microsoft Basic Display Adapter",
            "",
            None
        ));
        assert!(is_basic_display("x", r"ROOT\BasicDisplay", None));
        assert!(is_basic_display("x", "", Some("1414")));
        assert!(!is_basic_display(
            "Intel(R) Arc(TM) 140V GPU (16GB)",
            r"PCI\VEN_8086&DEV_64A0",
            Some("8086")
        ));
        assert_eq!(
            machine_key(r"\Registry\Machine\System\CurrentControlSet\Control\Video\{X}\0000")
                .as_deref(),
            Some(r"System\CurrentControlSet\Control\Video\{X}\0000")
        );
        assert_eq!(machine_key(r"\REGISTRY\USER\x"), None);
    }

    #[test]
    fn virtualization_queries_do_not_crash() {
        let _ = virtualization_firmware_enabled();
        let _ = hypervisor_present();
        let _ = aehd_installed();
        match whpx_status() {
            WhpxStatus::Error(e) => panic!("WHPX query error: {e}"),
            s => eprintln!("WHPX: {s:?}"),
        }
    }
}
