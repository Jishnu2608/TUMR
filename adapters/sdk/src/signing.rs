//! TB-25: installs only when the device can take the build without losing an app, and says which
//! keys are involved when it cannot. TUMR never removes an app to make room for a build.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tumr_device::signing::{self, Cert, DEBUG_ALIAS, DEBUG_PASSWORD};

use crate::{AdapterContext, AdapterError};

/// The Android Gradle plugin's own properties for signing with a given key, as variables: they
/// hold for every framework that runs Gradle, and no file of the project changes.
const STORE: &str = "ORG_GRADLE_PROJECT_android.injected.signing.store.file";

/// A child process's variables ([`AdapterContext::env`]).
type Env = HashMap<String, String>;

/// Makes builds sign with the debug key in `store`; the file is read where it is, never copied.
#[allow(clippy::implicit_hasher)] // the one map type of every child environment
pub fn use_key(env: &mut Env, store: &Path) {
    let p = "ORG_GRADLE_PROJECT_android.injected.signing.";
    env.insert(STORE.into(), store.display().to_string());
    env.insert(format!("{p}store.password"), DEBUG_PASSWORD.into());
    env.insert(format!("{p}key.alias"), DEBUG_ALIAS.into());
    env.insert(format!("{p}key.password"), DEBUG_PASSWORD.into());
}

/// TB-01: a chosen debug key never signs a release build: that is the project's own matter.
#[allow(clippy::implicit_hasher)]
pub fn forget_key(env: &mut Env) {
    env.retain(|k, _| !k.starts_with("ORG_GRADLE_PROJECT_android.injected.signing."));
}

/// The key chosen for the project; `None`: the project's own, else TUMR's.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn chosen_key(env: &Env) -> Option<&str> {
    env.get(STORE).map(String::as_str)
}

/// TMW-04: set in a run's environment: its debug build gets no launcher entry, so it has no icon on
/// the home screen; TUMR and TUMR Mate open it.
pub const NO_ICON: &str = "TUMR_NO_ICON";
const NO_ICON_SCRIPT: &str = include_str!("no-icon.init.gradle");

/// Whether this run builds without a launcher entry.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn no_icon(env: &Env) -> bool {
    env.contains_key(NO_ICON)
}

/// Gradle's arguments for a build without a launcher entry; none for an ordinary one. The script is
/// written into `dir`.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn icon_args(env: &Env, dir: &Path) -> Vec<String> {
    let file = dir.join("no-icon.init.gradle");
    if !no_icon(env) || std::fs::write(&file, NO_ICON_SCRIPT).is_err() {
        return Vec::new();
    }
    vec!["--init-script".into(), file.display().to_string()]
}

/// What a finished debug APK depends on besides the project's files: the chosen signing key, and
/// whether it was built without a launcher entry. `None`: the plain build.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn build_choice(env: &Env) -> Option<String> {
    let key = chosen_key(env).unwrap_or_default();
    let icon = if no_icon(env) { "no-icon" } else { "" };
    let both = [key, icon].join(" ").trim().to_string();
    (!both.is_empty()).then_some(both)
}

/// Android Studio's debug key on this PC (it may not exist).
#[must_use]
pub fn studio_key() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".android").join("debug.keystore"))
}

/// Installs `apk` unless another key signed the app on the device.
///
/// # Errors
/// Another key signed it (nothing was changed), or the install failed.
pub fn install(ctx: &AdapterContext, package: &str, apk: &Path) -> Result<(), AdapterError> {
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    if let (Some(new), Some(old)) = (
        signing::apk_cert(apk),
        signing::installed_short(port, serial, package),
    ) {
        if new.short() != old {
            return Err(AdapterError::InstallFailed(conflict(
                package,
                &project_root(&ctx.project),
                &new,
                old,
                &known_keys(ctx),
                chosen_key(&ctx.env).is_some(),
            )));
        }
    }
    tumr_device::app::install(&ctx.device.adb, serial, apk).map_err(AdapterError::InstallFailed)
}

/// The folder the user knows: a React Native app's root, not its `android` folder.
fn project_root(project: &Path) -> PathBuf {
    match project.parent() {
        Some(up) if project.ends_with("android") && up.join("package.json").is_file() => up.into(),
        _ => project.into(),
    }
}

/// A key on this PC: its name for `tumr key use`, what it is, its certificate.
type Known = (&'static str, &'static str, Cert);

fn known_keys(ctx: &AdapterContext) -> Vec<Known> {
    let Some(jdk) = &ctx.jdk_home else {
        return Vec::new();
    };
    let keytool = jdk.join("bin").join("keytool.exe");
    let own = ctx
        .env
        .get("ANDROID_USER_HOME")
        .map(|h| Path::new(h).join("debug.keystore"));
    [
        ("tumr", "TUMR's debug key", own),
        (
            "studio",
            "Android Studio's debug key on this PC",
            studio_key(),
        ),
    ]
    .into_iter()
    .filter_map(|(id, what, store)| Some((id, what, signing::keystore_cert(&keytool, &store?)?)))
    .collect()
}

fn conflict(
    package: &str,
    project: &Path,
    new: &Cert,
    old: u32,
    known: &[Known],
    chosen: bool,
) -> String {
    let build = known
        .iter()
        .find(|k| k.2 == *new)
        .map_or("another key", |k| k.1);
    let (whose, keep) = match known.iter().find(|k| k.2.short() == old) {
        Some((id, what, cert)) => (
            format!("{what} (SHA-1 {})", cert.sha1()),
            format!("run `tumr key use {id} \"{}\"`", project.display()),
        ),
        // the project's own key signs until another is chosen (React Native's template has one)
        None if chosen => (
            "another key, probably the project's own".into(),
            format!("run `tumr key use tumr \"{}\"`", project.display()),
        ),
        None => (
            "a key that is not on this PC's usual places (an app-store version, or a build from another PC)".into(),
            format!(
                "choose the debug key that signed it: `tumr key use <file> \"{}\"`",
                project.display()
            ),
        ),
    };
    format!(
        "{package} is already on the device, signed with {whose}. This build is signed with {build} (SHA-1 {}), and Android updates an app only with the same key. Nothing was removed. To keep the app and its data, {keep}, then run again. Or uninstall it with `tumr app uninstall {package}`, which deletes its data (INSTALL_FAILED_UPDATE_INCOMPATIBLE)",
        new.sha1()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_names_both_keys_and_the_way_out() {
        let (own, studio) = (Cert(vec![1]), Cert(vec![2]));
        let known = [
            ("tumr", "TUMR's debug key", own.clone()),
            ("studio", "Android Studio's debug key", studio.clone()),
        ];
        let p = Path::new(r"C:\my app");
        let m = conflict("com.x", p, &own, studio.short(), &known, false);
        assert!(m.contains(&own.sha1()) && m.contains(&studio.sha1()), "{m}");
        assert!(m.contains(r#"`tumr key use studio "C:\my app"`"#), "{m}");
        assert!(m.contains("Nothing was removed") && m.contains("com.x"));
        // a stranger's key: no false hint
        let m = conflict("com.x", p, &own, 7, &known, false);
        assert!(
            m.contains("key use <file>") && !m.contains("use studio"),
            "{m}"
        );
        // another key was chosen for a project that has its own
        let m = conflict("com.x", p, &studio, 7, &known, true);
        assert!(m.contains("key use tumr") && !m.contains("<file>"), "{m}");
    }

    #[test]
    fn a_chosen_key_goes_to_gradle_whole() {
        let mut env = HashMap::new();
        assert_eq!(chosen_key(&env), None);
        use_key(&mut env, Path::new(r"C:\k\debug.keystore"));
        assert_eq!(chosen_key(&env), Some(r"C:\k\debug.keystore"));
        // TMW-04: a build without an icon is another build
        assert_eq!(build_choice(&env).as_deref(), chosen_key(&env));
        env.insert(NO_ICON.into(), "1".into());
        assert_eq!(
            build_choice(&env).as_deref(),
            Some(r"C:\k\debug.keystore no-icon")
        );
        env.remove(NO_ICON);
        // the plugin ignores the key unless all four are there
        assert_eq!(env.len(), 4);
        env.insert("PATH".into(), "x".into());
        forget_key(&mut env);
        assert_eq!(env.len(), 1, "nothing of it reaches a release build");
    }
}
