//! USB-104: the USB devices Windows sees (present only), for telling why a phone does not show
//! up in adb. Only vendor/product IDs, interface number, class, name and problem code are kept:
//! the device instance ID (which usually contains the phone's serial) never leaves this module.

/// One present USB device node (a whole device or one of its interfaces).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbNode {
    pub vid: u16,
    pub pid: u16,
    /// Interface number (`MI_xx`) for an interface of a composite device.
    pub interface: Option<u8>,
    /// Device class name (`AndroidUsbDeviceClass`, `USBDevice`, `WPD`, …).
    pub class: String,
    /// Friendly name or description (`ADB Interface`, `Example Phone`, …).
    pub name: String,
    /// Device Manager problem code (28 = no driver) when the node has a problem.
    pub problem: Option<u32>,
}

/// Parses `USB\VID_22D9&PID_1F01&MI_01\…` into vendor, product and interface.
#[must_use]
pub fn parse_instance_id(id: &str) -> Option<(u16, u16, Option<u8>)> {
    let mut parts = id.split('\\');
    if !parts.next()?.eq_ignore_ascii_case("USB") {
        return None;
    }
    let hw = parts.next()?.to_ascii_uppercase();
    let (mut vid, mut pid, mut mi) = (None, None, None);
    for f in hw.split('&') {
        if let Some(v) = f.strip_prefix("VID_") {
            vid = u16::from_str_radix(v, 16).ok();
        } else if let Some(v) = f.strip_prefix("PID_") {
            pid = u16::from_str_radix(v, 16).ok();
        } else if let Some(v) = f.strip_prefix("MI_") {
            mi = u8::from_str_radix(v, 16).ok();
        }
    }
    Some((vid?, pid?, mi))
}

/// Present USB device nodes (empty on other systems or on error).
#[must_use]
pub fn usb_nodes() -> Vec<UsbNode> {
    #[cfg(windows)]
    {
        win::nodes()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
mod win {
    use super::{parse_instance_id, UsbNode};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW,
        CR_SUCCESS, DIGCF_ALLCLASSES, DIGCF_PRESENT, DN_HAS_PROBLEM, SPDRP_CLASS, SPDRP_DEVICEDESC,
        SPDRP_FRIENDLYNAME, SP_DEVINFO_DATA,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn property(set: isize, data: &SP_DEVINFO_DATA, prop: u32) -> Option<String> {
        let mut buf = vec![0u16; 512];
        let mut needed = 0u32;
        // SAFETY: `buf` is valid for the byte length passed; `set` and `data` come from
        // SetupDiGetClassDevsW / SetupDiEnumDeviceInfo.
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                set,
                std::ptr::from_ref(data),
                prop,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                u32::try_from(buf.len() * 2).unwrap_or(0),
                &raw mut needed,
            )
        };
        (ok != 0).then(|| from_wide(&buf)).filter(|s| !s.is_empty())
    }

    pub fn nodes() -> Vec<UsbNode> {
        let enumerator = wide("USB");
        // SAFETY: valid null-terminated enumerator; no class GUID, no window.
        let set = unsafe {
            SetupDiGetClassDevsW(
                std::ptr::null(),
                enumerator.as_ptr(),
                std::ptr::null_mut(),
                DIGCF_ALLCLASSES | DIGCF_PRESENT,
            )
        };
        if set == -1 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for index in 0..4096u32 {
            let mut data = SP_DEVINFO_DATA {
                cbSize: u32::try_from(std::mem::size_of::<SP_DEVINFO_DATA>()).unwrap_or(0),
                // SAFETY: SP_DEVINFO_DATA is plain data; all-zero is valid before the call fills it
                ..unsafe { std::mem::zeroed() }
            };
            // SAFETY: `data.cbSize` is set; `set` is a valid device information set.
            if unsafe { SetupDiEnumDeviceInfo(set, index, &raw mut data) } == 0 {
                break;
            }
            let mut id = vec![0u16; 512];
            let mut needed = 0u32;
            // SAFETY: `id` is valid for its length in characters.
            let ok = unsafe {
                SetupDiGetDeviceInstanceIdW(
                    set,
                    &raw const data,
                    id.as_mut_ptr(),
                    u32::try_from(id.len()).unwrap_or(0),
                    &raw mut needed,
                )
            };
            if ok == 0 {
                continue;
            }
            let Some((vid, pid, interface)) = parse_instance_id(&from_wide(&id)) else {
                continue;
            };
            let (mut status, mut problem) = (0u32, 0u32);
            // SAFETY: plain out-parameters; `DevInst` comes from the enumeration.
            let cr = unsafe {
                CM_Get_DevNode_Status(&raw mut status, &raw mut problem, data.DevInst, 0)
            };
            let problem = (cr == CR_SUCCESS && status & DN_HAS_PROBLEM != 0).then_some(problem);
            out.push(UsbNode {
                vid,
                pid,
                interface,
                class: property(set, &data, SPDRP_CLASS).unwrap_or_default(),
                name: property(set, &data, SPDRP_FRIENDLYNAME)
                    .or_else(|| property(set, &data, SPDRP_DEVICEDESC))
                    .unwrap_or_default(),
                problem,
            });
        }
        // SAFETY: `set` was returned by SetupDiGetClassDevsW and is destroyed once.
        unsafe { SetupDiDestroyDeviceInfoList(set) };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_ids() {
        assert_eq!(
            parse_instance_id(r"USB\VID_22D9&PID_1F01&MI_01\FAKE&0&0001"),
            Some((0x22D9, 0x1F01, Some(1)))
        );
        assert_eq!(
            parse_instance_id(r"usb\vid_18d1&pid_4ee7\SERIAL"),
            Some((0x18D1, 0x4EE7, None))
        );
        assert_eq!(parse_instance_id(r"USB\ROOT_HUB30\4&1"), None);
        assert_eq!(parse_instance_id(r"PCI\VEN_8086&DEV_1234"), None);
    }

    #[test]
    #[cfg(windows)]
    fn enumerates_without_failing() {
        // the machine always has some USB node (hubs are skipped, devices may be none)
        let _ = usb_nodes();
    }
}
