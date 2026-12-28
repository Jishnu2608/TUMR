//! RES-004: the install plan — for each requirement, reuse an existing working install or
//! install a managed one; with approximate sizes, licences that need acceptance and admin
//! actions (Windows Hypervisor Platform, long paths). Read-only: nothing is installed here.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use tumr_env::model::{AndroidSdk, EnvReport};

use crate::pack::Pack;
use crate::resolve::{Requirement, Resolution, ResolveConflict};
use crate::version::Version;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Action {
    /// A working, compatible install exists; it is used read-only.
    Reuse {
        path: String,
        version: Option<String>,
    },
    /// Download into the managed folder.
    Install,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub component: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Lowest acceptable version (e.g. Flutter from pubspec), when the project gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    pub action: Action,
    /// Approximate; 0 when reused.
    pub approx_download_bytes: u64,
    pub approx_disk_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    pub reason: String,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLicence {
    pub id: String,
    pub title: String,
    pub url: String,
    pub requires_acceptance: bool,
}

/// A step that needs administrator rights (done only with explicit consent, never silently).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminAction {
    pub id: String,
    pub title: String,
    pub reason: String,
    pub reboot: bool,
    /// Without it the plan cannot reach a working preview.
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub project: String,
    pub profile: String,
    pub pack_version: String,
    pub items: Vec<PlanItem>,
    pub licences: Vec<PlanLicence>,
    pub admin_actions: Vec<AdminAction>,
    pub conflicts: Vec<ResolveConflict>,
    pub notes: Vec<String>,
    pub total_download_bytes: u64,
    pub total_disk_bytes: u64,
    pub disk_free_bytes: u64,
    /// Enough free space for the approximate total plus 10 %.
    pub disk_ok: bool,
    /// The one Android SDK folder all SDK packages come from (`None` without Android needs).
    /// A user SDK is reused read-only only when it already has every package; otherwise the
    /// managed SDK is used, so the emulator, platform and image always live together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub android_sdk: Option<String>,
}

/// HW-04: conflict id of a PC whose processor TUMR cannot run the emulator on (install refuses it).
pub const ARM_PC: &str = "unsupported-processor";

fn is_sdk_component(component: &str) -> bool {
    component.starts_with("android-")
}

fn sdk_has(s: &AndroidSdk, r: &Requirement) -> Option<Action> {
    if r.component == "android-cmdline-tools" {
        return s.cmdline_tools.then(|| Action::Reuse {
            path: format!("{}\\cmdline-tools", s.root),
            version: None,
        });
    }
    let pkg = r.package.as_ref()?;
    let p = s.packages.iter().find(|p| &p.path == pkg).or_else(|| {
        // UX-AUDIT-01 C-09: any installed image of the same kind (tag, ABI) whose API is at
        // least the project's own fits, so a second framework does not add a second image
        if r.component != "android-system-image" {
            return None;
        }
        let min = r.min.as_deref().and_then(Version::parse)?;
        let kind = pkg.split_once('/')?.1.split_once('/')?.1;
        s.packages
            .iter()
            .filter(|p| p.path.starts_with("system-images/") && p.path.ends_with(kind))
            .filter_map(|p| Some((api_of(&p.path).and_then(|a| Version::parse(&a))?, p)))
            .filter(|(a, _)| *a >= min)
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, p)| p)
    })?;
    let healthy = match pkg.as_str() {
        "platform-tools" => s.adb.is_ok(),
        "emulator" => s.emulator.is_ok(),
        _ => true,
    };
    healthy.then(|| Action::Reuse {
        path: format!("{}\\{}", s.root, p.path.replace('/', "\\")),
        version: p.version.clone(),
    })
}

/// The Android API level in an SDK package path: `platforms/android-37.0` → `37.0`,
/// `system-images/android-36/google_apis/x86_64` → `36`.
#[must_use]
pub fn api_of(package: &str) -> Option<String> {
    let at = package.find("android-")? + "android-".len();
    let api: String = package[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    (!api.is_empty()).then_some(api)
}

/// AUD-P2-16: platform and system-image rows show the Android API level; the package's own
/// version is only its revision ("Android SDK Platform 2" read like the wrong platform).
fn api_version(package: Option<&str>, version: Option<String>) -> Option<String> {
    let Some(pkg) =
        package.filter(|p| p.starts_with("platforms/") || p.starts_with("system-images/"))
    else {
        return version;
    };
    let Some(api) = api_of(pkg) else {
        return version;
    };
    let api = api.strip_suffix(".0").unwrap_or(&api).to_string();
    Some(match version {
        Some(rev) => format!("API {api} · revision {rev}"),
        None => format!("API {api}"),
    })
}

/// A note when the emulator's Android is older than the API the app compiles against.
fn old_image_note(items: &[PlanItem]) -> Option<String> {
    let num = |pkg: &str| api_of(pkg).and_then(|a| a.split('.').next()?.parse::<u32>().ok());
    let platform = items
        .iter()
        .filter_map(|i| i.package.as_deref())
        .filter(|p| p.starts_with("platforms/"))
        .filter_map(num)
        .max()?;
    let image = items
        .iter()
        .filter_map(|i| i.package.as_deref())
        .filter(|p| p.starts_with("system-images/"))
        .filter_map(num)
        .max()?;
    (image < platform).then(|| {
        format!(
            "The emulator runs Android API {image}; your app compiles against API {platform}. It runs, but features new in API {platform} cannot be tried on it."
        )
    })
}

fn same_dir(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        s.trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    n(a) == n(b)
}

/// Picks the SDK root: a complete existing SDK, else the managed one.
fn choose_sdk<'e>(
    res: &Resolution,
    env: &'e EnvReport,
    managed_sdk: &str,
) -> Option<(String, Option<&'e AndroidSdk>)> {
    let needed: Vec<&Requirement> = res
        .requirements
        .iter()
        .filter(|r| is_sdk_component(&r.component))
        .collect();
    if needed.is_empty() {
        return None;
    }
    if let Some(s) = env
        .android_sdks
        .iter()
        .filter(|s| !same_dir(&s.root, managed_sdk))
        .find(|s| needed.iter().all(|r| sdk_has(s, r).is_some()))
    {
        return Some((s.root.clone(), Some(s)));
    }
    Some((
        managed_sdk.to_string(),
        env.android_sdks
            .iter()
            .find(|s| same_dir(&s.root, managed_sdk)),
    ))
}

/// Builds the plan for a resolution against the scanned environment.
/// `managed_sdk` is the managed Android SDK folder (`<root>\android-sdk`).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build(
    project: &str,
    res: &Resolution,
    env: &EnvReport,
    pack: &Pack,
    managed_sdk: &str,
) -> Plan {
    let sdk = choose_sdk(res, env, managed_sdk);
    let mut items = Vec::new();
    for r in &res.requirements {
        let comp = pack.components.get(&r.component);
        let action = if is_sdk_component(&r.component) {
            sdk.as_ref()
                .and_then(|(_, s)| s.and_then(|s| sdk_has(s, r)))
                .unwrap_or(Action::Install)
        } else {
            find_reusable(r, env)
        };
        let install = matches!(action, Action::Install);
        // C-09: a reused image may be another API than the one asked for; show the one used
        let package = match (&action, r.package.as_deref(), sdk.as_ref()) {
            (Action::Reuse { path, .. }, Some(p), Some((root, _)))
                if p.starts_with("system-images/") =>
            {
                path.strip_prefix(root.as_str())
                    .map(|rel| rel.trim_start_matches('\\').replace('\\', "/"))
                    .or_else(|| r.package.clone())
            }
            _ => r.package.clone(),
        };
        items.push(PlanItem {
            component: r.component.clone(),
            title: comp.map_or_else(|| r.component.clone(), |c| c.title.clone()),
            package: package.clone(),
            min: r.min.clone(),
            version: api_version(
                package.as_deref(),
                match &action {
                    Action::Reuse {
                        version: Some(v), ..
                    } => Some(v.clone()),
                    _ => r.version.clone(),
                },
            ),
            approx_download_bytes: if install {
                comp.map_or(0, |c| c.approx_download_bytes)
            } else {
                0
            },
            approx_disk_bytes: if install {
                comp.map_or(0, |c| c.approx_disk_bytes)
            } else {
                0
            },
            licence: if install {
                comp.and_then(|c| c.licence.clone())
            } else {
                None
            },
            action,
            reason: r.reason.clone(),
            sources: r.sources.clone(),
        });
    }

    let ids: BTreeSet<&String> = items.iter().filter_map(|i| i.licence.as_ref()).collect();
    let licences = ids
        .into_iter()
        .filter_map(|id| {
            pack.licences.get(id).map(|l| PlanLicence {
                id: id.clone(),
                title: l.title.clone(),
                url: l.url.clone(),
                requires_acceptance: l.requires_acceptance,
            })
        })
        .collect();

    let mut admin_actions = Vec::new();
    let mut conflicts = res.conflicts.clone();
    let x64 = tumr_env::readiness::host_arch_supported(&env.host.arch);
    if !x64 {
        // HW-04: nothing to install or switch on would make it work
        conflicts.insert(
            0,
            ResolveConflict {
                id: ARM_PC.into(),
                message: format!(
                    "This PC has an {} processor; TUMR needs {}.",
                    if env.host.arch == "aarch64" { "Arm (aarch64)" } else { "x86 (32-bit)" },
                    tumr_env::readiness::UNSUPPORTED_ARCH
                ),
                hint: "Use a Windows 11 PC with an Intel or AMD processor. Physical Android phones, which would work on Arm PCs, are not supported yet.".into(),
                sources: vec!["https://learn.microsoft.com/en-us/dotnet/maui/android/emulator/hardware-acceleration".into()],
            },
        );
    }
    let v = &env.host.virtualization;
    if x64 && !v.acceleration_available {
        let (title, reason) = if let Some(note) = v.note.as_deref() {
            ("Turn on Windows Hypervisor Platform", note)
        } else if v.whpx == "not-installed" || v.whpx == "no-hypervisor" {
            ("Turn on Windows Hypervisor Platform", "the Android emulator needs hardware acceleration (WHPX); this is a Windows optional feature")
        } else {
            ("Enable CPU virtualization", "the Android emulator needs hardware acceleration; enable VT-x / AMD-V in the firmware (BIOS/UEFI) settings")
        };
        admin_actions.push(AdminAction {
            id: "enable-whpx".into(),
            title: title.into(),
            reason: reason.into(),
            reboot: true,
            required: true,
        });
    }
    if !env.host.long_paths_enabled
        && matches!(
            res.profile.as_str(),
            "react-native-android" | "flutter-android" | "expo-go" | "web-mobile"
        )
    {
        admin_actions.push(AdminAction {
            id: "enable-long-paths".into(),
            title: "Enable Win32 long paths".into(),
            reason: "node_modules and native builds can exceed 260 characters".into(),
            reboot: false,
            required: false,
        });
    }

    let mut notes = res.notes.clone();
    notes.extend(old_image_note(&items));
    // UX-AUDIT-01 C-11: say why a user SDK (Android Studio's) is not used when TUMR installs its own
    if let Some((root, _)) = &sdk {
        if same_dir(root, managed_sdk)
            && items
                .iter()
                .any(|i| is_sdk_component(&i.component) && matches!(i.action, Action::Install))
        {
            if let Some(user) = env
                .android_sdks
                .iter()
                .find(|s| !same_dir(&s.root, managed_sdk))
            {
                notes.push(format!(
                    "Your Android SDK at {} (Android Studio's, for example) is left as it is: it lacks some packages this project needs, and TUMR never installs into it. TUMR builds and runs with its own SDK in its managed folder instead.",
                    user.root
                ));
            }
        }
    }
    let total_download_bytes = items.iter().map(|i| i.approx_download_bytes).sum();
    let total_disk_bytes: u64 = items.iter().map(|i| i.approx_disk_bytes).sum();
    let disk_free_bytes = env.host.disk_free_bytes;
    // OPT-10: download sizes are now the real (smaller) archive sizes; the check stays on the
    // installed size, plus the largest archive (it sits next to its unpacked files until the
    // unpack ends), plus 10 %
    let largest_download = items
        .iter()
        .map(|i| i.approx_download_bytes)
        .max()
        .unwrap_or(0);
    let disk_needed = total_disk_bytes + largest_download + total_disk_bytes / 10;
    Plan {
        project: project.into(),
        profile: res.profile.clone(),
        pack_version: res.pack_version.clone(),
        items,
        licences,
        admin_actions,
        conflicts,
        notes,
        total_download_bytes,
        total_disk_bytes,
        disk_free_bytes,
        disk_ok: disk_free_bytes >= disk_needed,
        android_sdk: sdk.map(|(root, _)| root),
    }
}

fn find_reusable(r: &Requirement, env: &EnvReport) -> Action {
    let min = r.min.as_deref().and_then(Version::parse);
    let max = r.max.as_deref().and_then(Version::parse);
    let fits = |v: &Version| {
        min.as_ref().is_none_or(|m| v >= m) && max.as_ref().is_none_or(|m| v.major() <= m.major())
    };
    match r.component.as_str() {
        "jdk" => {
            let preferred = r.version.as_deref().and_then(|v| v.parse::<u32>().ok());
            let mut ok: Vec<_> = env
                .jdks
                .iter()
                .filter(|j| j.is_jdk && j.health.is_ok())
                .filter(|j| j.major.is_some_and(|m| fits(&Version(vec![u64::from(m)]))))
                .collect();
            ok.sort_by_key(|j| (j.major != preferred, std::cmp::Reverse(j.major)));
            ok.first().map_or(Action::Install, |j| Action::Reuse {
                path: j.home.clone(),
                version: j.version.clone(),
            })
        }
        "node" | "git" | "flutter" => env
            .tools
            .iter()
            // the pinned version, when it is among several
            .find(|t| {
                t.name == r.component
                    && t.health.is_ok()
                    && r.version.is_some()
                    && t.version == r.version
            })
            .or_else(|| env.tool(&r.component))
            .filter(|t| t.health.is_ok())
            .filter(|t| {
                t.version
                    .as_deref()
                    .and_then(Version::parse)
                    .is_some_and(|v| fits(&v))
                    || (min.is_none() && max.is_none())
            })
            .map_or(Action::Install, |t| Action::Reuse {
                path: t.path.clone(),
                version: t.version.clone(),
            }),
        // SDK components are handled by `choose_sdk` / `sdk_has`.
        _ => Action::Install,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{AndroidFacts, Framework, ProjectFacts};
    use tumr_env::model::{
        AndroidSdk, Health, HostInfo, Jdk, Origin, Proxy, SdkPackage, Tool, Virtualization,
    };

    const MANAGED: &str = r"C:\TUMR\android-sdk";

    fn pack() -> Pack {
        serde_json::from_str(crate::pack::BUNDLED_PACK).unwrap()
    }

    fn env(accel: bool) -> EnvReport {
        EnvReport {
            scanned_unix: 0,
            tumr: String::new(),
            duration_ms: 0,
            probes: vec![],
            host: HostInfo {
                windows_build: 26300,
                windows_display_version: None,
                windows_11: true,
                arch: "x86_64".into(),
                ram_total_bytes: 16 << 30,
                ram_available_bytes: 8 << 30,
                disk_free_bytes: 100 << 30,
                disk_total_bytes: 500 << 30,
                long_paths_enabled: false,
                virtualization: Virtualization {
                    firmware_enabled: true,
                    hypervisor_present: accel,
                    whpx: if accel {
                        "usable".into()
                    } else {
                        "not-installed".into()
                    },
                    aehd_installed: false,
                    emulator_accel_check: None,
                    acceleration_available: accel,
                    note: None,
                },
                proxy: Proxy::default(),
            },
            jdks: vec![Jdk {
                home: "C:\\jdk21".into(),
                major: Some(21),
                version: Some("21.0.5".into()),
                vendor: None,
                is_jdk: true,
                origins: vec![Origin::Path],
                health: Health::Ok,
            }],
            android_sdks: vec![AndroidSdk {
                root: "C:\\Sdk".into(),
                origins: vec![Origin::CommonDir],
                packages: vec![
                    SdkPackage {
                        path: "platform-tools".into(),
                        version: Some("36.0.0".into()),
                    },
                    SdkPackage {
                        path: "platforms/android-36".into(),
                        version: Some("2".into()),
                    },
                ],
                licenses: vec![],
                adb: Health::Ok,
                emulator: Health::Broken("missing".into()),
                cmdline_tools: false,
            }],
            tools: vec![Tool {
                name: "node".into(),
                path: "C:\\node\\node.exe".into(),
                version: Some("24.15.0".into()),
                origins: vec![Origin::Path],
                health: Health::Ok,
            }],
            conflicts: vec![],
            readiness: vec![],
            capabilities: tumr_env::capabilities::Capabilities::default(),
        }
    }

    fn native() -> ProjectFacts {
        ProjectFacts {
            root: "C:\\p".into(),
            framework: Framework::AndroidNative,
            android: Some(AndroidFacts {
                dir: ".".into(),
                gradle: Some("9.1.0".into()),
                agp: Some("9.0.1".into()),
                compile_sdk: Some("36".into()),
                target_sdk: Some("36".into()),
                ..AndroidFacts::default()
            }),
            flutter_constraint: None,
            dart_constraint: None,
            flutter_pinned: None,
            react_native: None,
            expo: None,
            node_constraint: None,
            package_manager: None,
            notes: vec![],
        }
    }

    fn item<'a>(p: &'a Plan, c: &str) -> &'a PlanItem {
        p.items.iter().find(|i| i.component == c).unwrap()
    }

    /// MATE-127: the user's own Flutter comes first, but not before the one a project pins.
    #[test]
    fn a_pinned_flutter_is_found_among_several() {
        let mut e = env(true);
        for v in ["3.50.4", "3.50.0"] {
            e.tools.push(Tool {
                name: "flutter".into(),
                path: format!("C:\\{v}"),
                version: Some(v.into()),
                origins: vec![Origin::Path],
                health: Health::Ok,
            });
        }
        let path = |version: Option<&str>| {
            let r = Requirement {
                component: "flutter".into(),
                package: None,
                version: version.map(Into::into),
                min: version.map(Into::into),
                max: None,
                reason: String::new(),
                sources: Vec::new(),
            };
            match find_reusable(&r, &e) {
                Action::Reuse { path, .. } => path,
                Action::Install => "install".into(),
            }
        };
        assert_eq!(path(Some("3.50.0")), "C:\\3.50.0");
        assert_eq!(path(None), "C:\\3.50.4");
    }

    #[test]
    fn reuses_compatible_installs_and_installs_the_rest() {
        let pk = pack();
        let res = crate::resolve::resolve(&native(), &pk);
        let p = build("C:\\p", &res, &env(true), &pk, MANAGED);
        assert!(
            matches!(&item(&p, "jdk").action, Action::Reuse { path, .. } if path == "C:\\jdk21"),
            "JDK 21 fits 17..25"
        );
        // The user SDK lacks the emulator (broken), image and cmdline-tools: managed SDK for all.
        assert_eq!(p.android_sdk.as_deref(), Some(MANAGED));
        // C-11: the plan says why the user's SDK is not used
        assert!(
            p.notes.iter().any(|n| n.contains("is left as it is")),
            "{:?}",
            p.notes
        );
        for c in [
            "android-platform-tools",
            "android-platform",
            "android-emulator",
            "android-system-image",
        ] {
            assert!(
                matches!(item(&p, c).action, Action::Install),
                "{c} must not mix SDK roots"
            );
        }
        assert_eq!(item(&p, "jdk").approx_download_bytes, 0);
        // OPT-10: the download is the archive size (image ~2.2 GB), the disk size the installed
        // one (image ~4.6 GB); the disk check uses the larger
        assert!(
            p.total_download_bytes > 2_000_000_000 && p.total_download_bytes < 4_000_000_000,
            "system image dominates the download: {}",
            p.total_download_bytes
        );
        assert!(p.total_disk_bytes > p.total_download_bytes);
        assert_eq!(
            p.licences.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["android-sdk"]
        );
        assert!(
            p.admin_actions.is_empty(),
            "accel available; long paths only for RN/Flutter"
        );
        assert!(p.disk_ok);
    }

    #[test]
    fn aehd_conflict_explains_the_whpx_step() {
        let pk = pack();
        let res = crate::resolve::resolve(&native(), &pk);
        let mut e = env(false);
        e.host.virtualization.aehd_installed = true;
        e.host.virtualization.note = Some(tumr_env::host::AEHD_BLOCKED.into());
        let p = build(r"C:\p", &res, &e, &pk, MANAGED);
        let a = p
            .admin_actions
            .iter()
            .find(|a| a.id == "enable-whpx")
            .unwrap();
        assert_eq!(a.title, "Turn on Windows Hypervisor Platform");
        assert!(a.reason.contains("AEHD"), "{}", a.reason);
    }

    #[test]
    fn arm_pc_gets_a_blocking_conflict_and_no_hypervisor_step() {
        let pk = pack();
        let res = crate::resolve::resolve(&native(), &pk);
        let mut e = env(false);
        e.host.arch = "aarch64".into();
        let p = build(r"C:\p", &res, &e, &pk, MANAGED);
        assert_eq!(p.conflicts[0].id, ARM_PC);
        assert!(
            p.conflicts[0].message.contains("Arm"),
            "{}",
            p.conflicts[0].message
        );
        assert!(
            !p.admin_actions.iter().any(|a| a.id == "enable-whpx"),
            "turning on WHPX would not help"
        );
        let x64 = build(r"C:\p", &res, &env(true), &pk, MANAGED);
        assert!(!x64.conflicts.iter().any(|c| c.id == ARM_PC));
    }

    #[test]
    fn jdk_outside_range_is_not_reused_and_admin_action_listed() {
        let pk = pack();
        let mut f = native();
        f.android.as_mut().unwrap().agp = Some("7.4.2".into());
        f.android.as_mut().unwrap().gradle = Some("7.5".into());
        let res = crate::resolve::resolve(&f, &pk);
        let mut e = env(false);
        e.host.disk_free_bytes = 1 << 30;
        let p = build("C:\\p", &res, &e, &pk, MANAGED);
        assert!(
            matches!(item(&p, "jdk").action, Action::Install),
            "Gradle 7.5 runs only up to Java 17"
        );
        assert!(p.licences.iter().any(|l| l.id == "temurin"));
        assert!(p
            .admin_actions
            .iter()
            .any(|a| a.id == "enable-whpx" && a.required && a.reboot));
        assert!(!p.disk_ok);
    }

    #[test]
    fn expo_plan_reuses_node() {
        let pk = pack();
        let f = ProjectFacts {
            framework: Framework::Expo,
            android: None,
            expo: Some("~58.0.24".into()),
            ..native()
        };
        let res = crate::resolve::resolve(&f, &pk);
        let p = build("C:\\p", &res, &env(true), &pk, MANAGED);
        assert!(matches!(item(&p, "node").action, Action::Reuse { .. }));
        assert!(p
            .admin_actions
            .iter()
            .any(|a| a.id == "enable-long-paths" && !a.required));
    }

    #[test]
    fn complete_user_sdk_is_reused_as_a_whole() {
        let pk = pack();
        let res = crate::resolve::resolve(&native(), &pk);
        let mut e = env(true);
        let s = &mut e.android_sdks[0];
        s.emulator = Health::Ok;
        s.cmdline_tools = true;
        for p in [
            "emulator",
            "build-tools/36.0.0",
            "system-images/android-36/google_apis/x86_64",
        ] {
            s.packages.push(SdkPackage {
                path: p.into(),
                version: Some("1".into()),
            });
        }
        let p = build("C:\\p", &res, &e, &pk, MANAGED);
        assert_eq!(p.android_sdk.as_deref(), Some("C:\\Sdk"));
        assert!(p
            .items
            .iter()
            .filter(|i| i.component.starts_with("android-"))
            .all(|i| matches!(i.action, Action::Reuse { .. })));
        assert_eq!(p.licences, Vec::<PlanLicence>::new());
    }

    #[test]
    fn platform_and_image_rows_name_the_api_not_the_revision() {
        assert_eq!(api_of("platforms/android-37.0").as_deref(), Some("37.0"));
        assert_eq!(
            api_of("system-images/android-36/google_apis/x86_64").as_deref(),
            Some("36")
        );
        assert_eq!(api_of("build-tools/37.0.0"), None);
        assert_eq!(
            api_version(Some("platforms/android-37.0"), Some("2".into())).as_deref(),
            Some("API 37 · revision 2")
        );
        assert_eq!(
            api_version(
                Some("system-images/android-36/google_apis/x86_64"),
                Some("7".into())
            )
            .as_deref(),
            Some("API 36 · revision 7")
        );
        assert_eq!(
            api_version(Some("platforms/android-36"), None).as_deref(),
            Some("API 36")
        );
        // other packages keep their own version
        assert_eq!(
            api_version(Some("build-tools/37.0.0"), Some("37.0.0".into())).as_deref(),
            Some("37.0.0")
        );
        assert_eq!(
            api_version(None, Some("17.0.21".into())).as_deref(),
            Some("17.0.21")
        );
    }

    #[test]
    fn an_older_emulator_image_than_the_compile_api_is_noted() {
        let item = |pkg: &str| PlanItem {
            component: "x".into(),
            title: "x".into(),
            package: Some(pkg.into()),
            version: None,
            min: None,
            action: Action::Install,
            approx_download_bytes: 0,
            approx_disk_bytes: 0,
            licence: None,
            reason: String::new(),
            sources: Vec::new(),
        };
        let older = [
            item("platforms/android-37.0"),
            item("system-images/android-36/google_apis/x86_64"),
        ];
        assert_eq!(
            old_image_note(&older).as_deref(),
            Some("The emulator runs Android API 36; your app compiles against API 37. It runs, but features new in API 37 cannot be tried on it.")
        );
        let same = [
            item("platforms/android-36"),
            item("system-images/android-36/google_apis/x86_64"),
        ];
        assert_eq!(old_image_note(&same), None);
        assert_eq!(old_image_note(&[item("platforms/android-37.0")]), None);
    }
}
