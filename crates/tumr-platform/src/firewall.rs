//! Whether Windows Firewall lets a phone in the local network reach a program of this PC. Read from
//! the registry, where Windows keeps its rules in one form in every language; changed only by the
//! consented elevated helper (`allow-phones`).

use std::path::Path;

use crate::registry::{read_dword, string_values, Hive};

const POLICY: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
/// A company's network, home and work networks, and those of strangers, with the number Windows
/// gives each kind. Windows calls a new network "public".
const NETWORKS: [(i32, &str, &str); 3] = [
    (1, "Domain", "DomainProfile"),
    (2, "Private", "StandardProfile"),
    (4, "Public", "PublicProfile"),
];

/// Whether paired phones can call this program in private and in public networks. When Windows does
/// not say, the answer is yes: a warning without a reason helps nobody.
#[must_use]
pub fn lets_phones_in() -> bool {
    lets_in(2 | 4)
}

/// Whether Windows Firewall keeps phones out of a network this PC is in now. Other networks do not
/// count: nobody should allow what they do not need.
#[must_use]
pub fn keeps_phones_out_now() -> bool {
    networks_now().is_some_and(|kinds| !lets_in(kinds))
}

/// The kinds of the networks this PC is in, as in [`NETWORKS`], from Windows Firewall itself.
fn networks_now() -> Option<i32> {
    use std::ffi::c_void;
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    /// `HNetCfg.FwPolicy2` and its interface `INetFwPolicy2`.
    const POLICY2: GUID = GUID::from_u128(0xe2b3_c97f_6ae1_41ac_817a_f6f9_2166_d7dd);
    const INTERFACE: GUID = GUID::from_u128(0x9832_5047_c671_4174_8d81_defc_d3f0_3186);
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type CurrentProfileTypes = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;

    // SAFETY: COM as documented: every successful start is ended on the same thread, the object is
    // released once, and both functions are read from its table at their documented places
    // (`Release` third in `IUnknown`; `get_CurrentProfileTypes` first after `IDispatch`'s seven).
    unsafe {
        let started = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) >= 0;
        let mut policy: *mut c_void = std::ptr::null_mut();
        let made = CoCreateInstance(
            &POLICY2,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &INTERFACE,
            &raw mut policy,
        );
        let mut kinds = 0;
        let mut told = false;
        if made >= 0 && !policy.is_null() {
            let table = *policy.cast::<*const *const c_void>();
            let types: CurrentProfileTypes = std::mem::transmute(*table.add(7));
            let release: Release = std::mem::transmute(*table.add(2));
            told = types(policy, &raw mut kinds) >= 0;
            release(policy);
        }
        if started {
            CoUninitialize();
        }
        (told && kinds != 0).then_some(kinds)
    }
}

fn lets_in(kinds: i32) -> bool {
    let Ok(me) = std::env::current_exe() else {
        return true;
    };
    let Ok(rules) = string_values(Hive::LocalMachine, &format!(r"{POLICY}\FirewallRules")) else {
        return true;
    };
    let asked = NETWORKS.iter().filter(|(kind, ..)| kinds & kind != 0);
    asked.into_iter().all(|(_, name, key)| {
        let key = format!(r"{POLICY}\{key}");
        let off = matches!(
            read_dword(Hive::LocalMachine, &key, "EnableFirewall"),
            Ok(Some(0))
        );
        off || open(&rules, &me, name)
    })
}

/// A rule: `v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\…|Name=…|`.
/// What it does not name (a protocol, a profile), it means all of.
fn open(rules: &[String], program: &Path, network: &str) -> bool {
    let program = program.to_string_lossy();
    let mut allowed = false;
    for rule in rules {
        let has = |key: &str| {
            rule.split('|')
                .filter_map(|p| p.split_once('='))
                .filter(|(k, _)| *k == key)
                .map(|(_, v)| v)
                .collect::<Vec<_>>()
        };
        let all_or = |key: &str, want: &str| {
            let v = has(key);
            v.is_empty() || v.iter().any(|v| v.eq_ignore_ascii_case(want))
        };
        let ours = has("App").iter().any(|a| a.eq_ignore_ascii_case(&program));
        if !ours
            || has("Active") != ["TRUE"]
            || has("Dir") != ["In"]
            || !all_or("Protocol", "6")
            || !all_or("Profile", network)
        {
            continue;
        }
        if has("Action") == ["Block"] {
            return false; // it wins over every other rule
        }
        // one for a single port is not ours: TUMR's port is its own on every PC
        allowed |= has("LPort").is_empty();
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\you\AppData\Local\TUMR\tumr-core.exe";

    fn rule(action: &str, rest: &str) -> String {
        format!("v2.33|Action={action}|Active=TRUE|Dir=In|{rest}App={EXE}|Name=x|")
    }

    fn both(rules: &[String]) -> (bool, bool) {
        let p = Path::new(EXE);
        (open(rules, p, "Private"), open(rules, p, "Public"))
    }

    #[test]
    fn what_windows_own_question_leaves() {
        // "allow" ticked for public networks only, as on the PC where this was found
        let public = rule("Allow", "Protocol=6|Profile=Public|");
        assert_eq!(both(std::slice::from_ref(&public)), (false, true));
        // dismissed: a rule that blocks, and blocking wins
        let no = rule("Block", "Protocol=6|Profile=Public|");
        assert_eq!(both(&[public, no]), (false, false));
        assert_eq!(both(&[]), (false, false));
    }

    #[test]
    fn windows_names_the_networks_of_now() {
        // whatever this PC is in, or nothing when it does not say
        if let Some(kinds) = networks_now() {
            assert!(kinds & !7 == 0, "{kinds}");
        }
    }

    #[test]
    fn our_own_rule_is_enough() {
        let ours = rule("Allow", "Protocol=6|RA4=LocalSubnet|RA6=LocalSubnet|");
        assert_eq!(both(&[ours]), (true, true));
        let two = rule("Allow", "Protocol=6|Profile=Private|Profile=Public|").to_lowercase();
        assert_eq!(
            both(&[two]),
            (false, false),
            "keys are as Windows writes them"
        );
    }

    #[test]
    fn rules_that_do_not_count() {
        let off = rule("Allow", "").replace("Active=TRUE", "Active=FALSE");
        let out = rule("Allow", "").replace("Dir=In", "Dir=Out");
        let other = rule("Allow", "").replace("tumr-core", "node");
        let udp = rule("Allow", "Protocol=17|");
        let port = rule("Allow", "Protocol=6|LPort=80|");
        assert_eq!(both(&[off, out, other, udp, port]), (false, false));
    }
}
