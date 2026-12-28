//! ENV-008 / ENV-009: the environment every tool started by the runtime gets.
//!
//! Goals (from POC-001/006 findings):
//! - **No global changes**: user/system variables are never modified; only child processes
//!   get these values.
//! - **Our tools first**: chosen JDK / SDK / Node / Flutter `bin` folders lead PATH; other
//!   `java.exe` folders are removed from the child PATH so a stray JRE is never picked.
//! - **Isolation**: Android user state (AVDs, emulator config, adb keys), temp files (netsimd,
//!   Android CLI build logs, Java unix-socket files) go below the managed root instead of
//!   `%USERPROFILE%\.android` and `%TEMP%`.
//! - **JVM loopback fix (ENV-009)**: `-Djdk.net.unixdomain.tmpdir=<managed>\tmp\jvm` is appended
//!   to `JAVA_TOOL_OPTIONS`; without it Android CLI and Gradle fail with
//!   "Unable to establish loopback connection" on some machines.
//! - **No telemetry** from Flutter, Dart, Expo, Android CLI unless the user opts in.
//!
//! Caches (ENV-008/010, step 1.11): the Gradle cache stays in `%USERPROFILE%\.gradle` (shared
//! with the user's other projects; not under `AppData`). The pub and npm caches default to
//! `%LOCALAPPDATA%`, which Windows redirects for processes started from packaged apps such as
//! Claude Desktop (CORE-007), so they go to `<managed>\cache\{pub,npm}`. Expo's home
//! (`~/.expo`, login token cache) goes to `<managed>\expo-home`. With
//! [`Selection::isolate_appdata`] (Flutter adapter, Phase 3) `APPDATA` points to
//! `<managed>\appdata`, which keeps `.flutter_settings` and Dart's telemetry files there, and
//! `LOCALAPPDATA` points to `<managed>\localappdata`: the Dart Tooling Daemon that `flutter run`
//! starts writes `%LOCALAPPDATA%\Dart\dtd\<pid>` and never removes it (ENV-010, found
//! 2026-11-15).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::context::ScanContext;
use crate::pathsearch::normalize;

/// The JVM option that fixes the loopback-socket crash.
pub const JVM_TMPDIR_PROPERTY: &str = "-Djdk.net.unixdomain.tmpdir=";

/// OPT-138: Gradle finds its running programs in a list; TUMR's own list is in its folder. So a
/// build of TUMR never joins a Gradle of Android Studio or of the user (it would not be TUMR's to
/// end), and theirs never join one of TUMR's.
pub const GRADLE_REGISTRY_PROPERTY: &str = "-Dorg.gradle.daemon.registry.base=";
/// OPT-137: ten minutes instead of Gradle's three hours.
const GRADLE_IDLE: &str = "-Dorg.gradle.daemon.idletimeout=600000";

/// What a child process should run with.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub jdk_home: Option<PathBuf>,
    pub android_sdk: Option<PathBuf>,
    pub node_dir: Option<PathBuf>,
    pub flutter_root: Option<PathBuf>,
    /// Extra folders to put first on PATH.
    pub extra_path: Vec<PathBuf>,
    /// Point `APPDATA` at `<managed>\appdata` and `LOCALAPPDATA` at `<managed>\localappdata`
    /// (tools that keep settings or state there: Flutter, Dart, the Dart Tooling Daemon).
    pub isolate_appdata: bool,
    /// The product's private adb server port (`ANDROID_ADB_SERVER_PORT`), so every tool the
    /// product starts uses its adb server and never the one on 5037 (DEV-007).
    pub adb_port: Option<u16>,
}

/// What `openssl req` needs to run at all.
const OPENSSL_CONF: &str = "[req]\ndistinguished_name = dn\n[dn]\n";

/// Managed folders used by the recipe.
#[derive(Debug, Clone)]
pub struct IsolationDirs {
    /// OPT-138: the list of TUMR's own running Gradle programs, and their logs.
    pub gradle_daemons: PathBuf,
    pub android_user_home: PathBuf,
    pub avd_home: PathBuf,
    pub tmp: PathBuf,
    pub jvm_tmp: PathBuf,
    pub pub_cache: PathBuf,
    pub npm_cache: PathBuf,
    pub expo_home: PathBuf,
    pub appdata: PathBuf,
    pub local_appdata: PathBuf,
    /// TB-36: a minimal, valid configuration for openssl.
    pub openssl_conf: PathBuf,
}

impl IsolationDirs {
    #[must_use]
    pub fn under(managed_root: &Path) -> Self {
        let android_user_home = managed_root.join("android-user-home");
        let tmp = managed_root.join("tmp");
        let cache = managed_root.join("cache");
        Self {
            gradle_daemons: managed_root.join("gradle-daemons"),
            avd_home: android_user_home.join("avd"),
            jvm_tmp: tmp.join("jvm"),
            pub_cache: cache.join("pub"),
            npm_cache: cache.join("npm"),
            expo_home: managed_root.join("expo-home"),
            appdata: managed_root.join("appdata"),
            local_appdata: managed_root.join("localappdata"),
            openssl_conf: managed_root.join("openssl.cnf"),
            android_user_home,
            tmp,
        }
    }

    /// Creates the folders (tools fail if they do not exist).
    pub fn create(&self) -> std::io::Result<()> {
        for d in [
            &self.android_user_home,
            &self.avd_home,
            &self.tmp,
            &self.jvm_tmp,
            &self.pub_cache,
            &self.npm_cache,
            &self.expo_home,
            &self.appdata,
            &self.local_appdata,
        ] {
            std::fs::create_dir_all(d)?;
        }
        if !self.openssl_conf.is_file() {
            std::fs::write(&self.openssl_conf, OPENSSL_CONF)?;
        }
        Ok(())
    }
}

/// Builds the variables to set on a child process (on top of the inherited environment).
#[must_use]
pub fn child_env(ctx: &ScanContext, sel: &Selection) -> HashMap<String, String> {
    let dirs = IsolationDirs::under(&ctx.managed_root);
    let mut env = HashMap::new();
    let s = |p: &Path| p.display().to_string();

    // Tool locations
    if let Some(jdk) = &sel.jdk_home {
        env.insert("JAVA_HOME".into(), s(jdk));
    }
    if let Some(sdk) = &sel.android_sdk {
        env.insert("ANDROID_HOME".into(), s(sdk));
        env.insert("ANDROID_SDK_ROOT".into(), s(sdk));
    }
    if let Some(f) = &sel.flutter_root {
        env.insert("FLUTTER_ROOT".into(), s(f));
    }

    // Isolation of Android user state and temp files
    env.insert("ANDROID_USER_HOME".into(), s(&dirs.android_user_home));
    env.insert("ANDROID_EMULATOR_HOME".into(), s(&dirs.android_user_home));
    env.insert("ANDROID_AVD_HOME".into(), s(&dirs.avd_home));
    env.insert("TEMP".into(), s(&dirs.tmp));
    env.insert("TMP".into(), s(&dirs.tmp));
    if let Some(port) = sel.adb_port {
        env.insert("ANDROID_ADB_SERVER_PORT".into(), port.to_string());
        // USB-D12a (owner 2026-12-03): no `ADB_LIBUSB` — the libusb backend gave contradicting
        // device lists after `detach` and a server stuck in USB I/O; TUMR uses adb's default
        // backend and tells the user to replug instead (USB-D12 a + b + c)
    }

    // TB-34: SDK parts come only through TUMR's plan (size and licence first). The Android
    // Gradle plugin reads this as a project property, so it holds for every framework that
    // runs Gradle (Kotlin, Java, React Native, Expo, Flutter): a missing part is an error
    // that TUMR names, never a silent download into TUMR's SDK
    env.insert(
        "ORG_GRADLE_PROJECT_android.builder.sdkDownload".into(),
        "false".into(),
    );

    // Caches and settings that would otherwise land in AppData or ~/.expo (step 1.11)
    env.insert("PUB_CACHE".into(), s(&dirs.pub_cache));
    env.insert("npm_config_cache".into(), s(&dirs.npm_cache));
    env.insert("__UNSAFE_EXPO_HOME_DIRECTORY".into(), s(&dirs.expo_home));
    if sel.isolate_appdata {
        env.insert("APPDATA".into(), s(&dirs.appdata));
        env.insert("LOCALAPPDATA".into(), s(&dirs.local_appdata));
    }

    // TB-36: other software (a PostgreSQL install) leaves OPENSSL_CONF pointing to a file that is
    // gone; every openssl call then fails. A setting that works is the user's and stays
    if ctx
        .var("OPENSSL_CONF")
        .is_some_and(|p| !Path::new(p.trim_matches('"')).is_file())
    {
        env.insert("OPENSSL_CONF".into(), s(&dirs.openssl_conf));
    }

    // ENV-009: JVM loopback fix, keeping the user's own options
    let fix = format!("{JVM_TMPDIR_PROPERTY}{}", s(&dirs.jvm_tmp));
    let jto = match ctx.var("JAVA_TOOL_OPTIONS") {
        Some(existing) if existing.contains(JVM_TMPDIR_PROPERTY) => existing.to_string(),
        Some(existing) => format!("{existing} {fix}"),
        None => fix,
    };
    // TB-37: the proxy for tools that only read variables (Android CLI, npm, Flutter) or JVM
    // options (Gradle), also when Windows' own proxy setting is the only one
    let (proxy_vars, jvm_proxy) = proxy_env(&crate::host::proxy(ctx), &jto);
    env.extend(proxy_vars);
    let jto = if jvm_proxy.is_empty() {
        jto
    } else {
        format!("{jto} {jvm_proxy}")
    };
    env.insert("JAVA_TOOL_OPTIONS".into(), jto);

    // every framework's Gradle reads these, also when Flutter starts it. The user's own options
    // stay, and win where they set the same
    let user = ctx.var("GRADLE_OPTS").unwrap_or_default();
    let ours = format!(
        "\"{GRADLE_REGISTRY_PROPERTY}{}\" {GRADLE_IDLE}",
        s(&dirs.gradle_daemons)
    );
    env.insert(
        "GRADLE_OPTS".into(),
        format!("{ours} {user}").trim_end().into(),
    );

    // No telemetry by default
    env.insert("FLUTTER_SUPPRESS_ANALYTICS".into(), "true".into());
    env.insert("DART_SUPPRESS_ANALYTICS".into(), "true".into());
    env.insert("EXPO_NO_TELEMETRY".into(), "1".into());
    env.insert("NEXT_TELEMETRY_DISABLED".into(), "1".into());

    env.insert("PATH".into(), child_path(ctx, sel));
    env
}

/// Loopback stays direct: Metro, adb, the web dev server and the browser tools are on this PC.
const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// TB-37: `http://host:port` from Windows' proxy setting (`ProxyServer`): one `host:port`
/// for every protocol, or `http=…;https=…` per protocol (the HTTPS one wins).
#[must_use]
pub fn system_proxy_url(server: &str) -> Option<String> {
    let parts: Vec<&str> = server
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let pick = parts
        .iter()
        .find_map(|p| p.strip_prefix("https="))
        .or_else(|| parts.iter().find_map(|p| p.strip_prefix("http=")))
        .or_else(|| parts.iter().find(|p| !p.contains('=')).copied())?;
    let pick = pick.trim();
    if pick.is_empty() {
        return None;
    }
    Some(if pick.contains("://") {
        pick.to_string()
    } else {
        format!("http://{pick}")
    })
}

/// TB-37: what children get for a proxy. Variables: `HTTPS_PROXY` / `HTTP_PROXY` from
/// Windows' setting when the user set none (theirs are inherited unchanged), and `NO_PROXY`
/// with this PC's own addresses added. JVM options (Gradle reads no variables): proxy host,
/// port and local exceptions, unless `JAVA_TOOL_OPTIONS` already sets a proxy.
#[must_use]
pub fn proxy_env(p: &crate::model::Proxy, jto: &str) -> (Vec<(String, String)>, String) {
    let mut vars = Vec::new();
    let url = p
        .https_proxy
        .clone()
        .or_else(|| p.http_proxy.clone())
        .or_else(|| p.system_proxy.as_deref().and_then(system_proxy_url));
    let Some(url) = url else {
        return (vars, String::new());
    };
    if p.https_proxy.is_none() && p.http_proxy.is_none() {
        vars.push(("HTTPS_PROXY".into(), url.clone()));
        vars.push(("HTTP_PROXY".into(), url.clone()));
    }
    let mut no: Vec<String> = p
        .no_proxy
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    for h in LOCAL_HOSTS {
        if !no.iter().any(|x| x.eq_ignore_ascii_case(h)) {
            no.push(h.into());
        }
    }
    vars.push(("NO_PROXY".into(), no.join(",")));
    let jvm = if jto.contains("proxyHost") {
        String::new()
    } else {
        let rest = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
        let hostport = rest
            .rsplit('@')
            .next()
            .unwrap_or(rest)
            .trim_end_matches('/');
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h, p),
            _ => (hostport, "80"),
        };
        let non = "localhost|127.0.0.1|[::1]";
        format!(
            "-Dhttps.proxyHost={host} -Dhttps.proxyPort={port} -Dhttp.proxyHost={host} -Dhttp.proxyPort={port} -Dhttp.nonProxyHosts={non}"
        )
    };
    (vars, jvm)
}

/// Folders where a running emulator writes its discovery file (`pid_<n>.ini`, holds the gRPC
/// port and token). With the recipe, `%TEMP%` is the managed `tmp`, so the file appears under
/// `<managed>\tmp\avd\running`; the default location is checked as a fallback.
#[must_use]
pub fn emulator_discovery_dirs(ctx: &ScanContext) -> Vec<PathBuf> {
    let dirs = IsolationDirs::under(&ctx.managed_root);
    let mut out = vec![dirs.tmp.join("avd").join("running")];
    if let Some(local) = &ctx.local_app_data {
        out.push(local.join("Temp").join("avd").join("running"));
    }
    out
}

/// PATH for children: chosen tool folders first, then the user's PATH minus other Java folders.
#[must_use]
pub fn child_path(ctx: &ScanContext, sel: &Selection) -> String {
    let mut first: Vec<PathBuf> = Vec::new();
    first.extend(sel.extra_path.iter().cloned());
    if let Some(j) = &sel.jdk_home {
        first.push(j.join("bin"));
    }
    if let Some(sdk) = &sel.android_sdk {
        first.push(sdk.join("platform-tools"));
        first.push(sdk.join("emulator"));
        first.push(sdk.join("cmdline-tools").join("latest").join("bin"));
    }
    if let Some(n) = &sel.node_dir {
        first.push(n.clone());
    }
    if let Some(f) = &sel.flutter_root {
        first.push(f.join("bin"));
    }
    let chosen_java = sel.jdk_home.as_ref().map(|j| normalize(&j.join("bin")));
    let mut out: Vec<PathBuf> = Vec::new();
    for p in first.into_iter().chain(ctx.path_entries()) {
        let is_other_java = p.join("java.exe").is_file()
            && Some(normalize(&p)) != chosen_java
            && sel.jdk_home.is_some();
        if is_other_java {
            continue;
        }
        if !out.iter().any(|o| normalize(o) == normalize(&p)) {
            out.push(p);
        }
    }
    out.iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    /// TB-36: a setting that points nowhere is replaced for TUMR's children, a working one kept.
    #[test]
    fn a_broken_openssl_setting_does_not_reach_the_tools() {
        let d = std::env::temp_dir().join(format!("tumr-ossl-{}", std::process::id()));
        super::IsolationDirs::under(&d).create().unwrap();
        let env = |conf: Option<std::path::PathBuf>| {
            let mut c = crate::ScanContext::from_system(d.clone());
            c.env.remove("OPENSSL_CONF");
            if let Some(f) = conf {
                c.env.insert("OPENSSL_CONF".into(), f.display().to_string());
            }
            super::child_env(&c, &super::Selection::default()).remove("OPENSSL_CONF")
        };
        let own = d.join("openssl.cnf");
        assert!(own.is_file());
        assert_eq!(
            env(Some(d.join("gone.cnf"))),
            Some(own.display().to_string())
        );
        assert_eq!(env(Some(own)), None, "a working setting is the user's");
        assert_eq!(env(None), None, "nothing is set where nothing was");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_proxy_reaches_every_tool() {
        use crate::model::Proxy;
        // Windows' setting only: variables and JVM options from it, loopback direct
        assert_eq!(
            super::system_proxy_url("proxy.corp:8080").as_deref(),
            Some("http://proxy.corp:8080")
        );
        assert_eq!(
            super::system_proxy_url("http=a:1;https=b:2;ftp=c:3").as_deref(),
            Some("http://b:2")
        );
        assert_eq!(super::system_proxy_url(""), None);
        let sys = Proxy {
            system_proxy: Some("proxy.corp:8080".into()),
            ..Proxy::default()
        };
        let (v, jvm) = super::proxy_env(&sys, "-Dx=1");
        let get = |k: &str| v.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str());
        assert_eq!(get("HTTPS_PROXY"), Some("http://proxy.corp:8080"));
        assert_eq!(get("HTTP_PROXY"), Some("http://proxy.corp:8080"));
        assert_eq!(get("NO_PROXY"), Some("localhost,127.0.0.1,::1"));
        assert!(
            jvm.contains("-Dhttps.proxyHost=proxy.corp -Dhttps.proxyPort=8080"),
            "{jvm}"
        );
        assert!(jvm.contains("-Dhttp.nonProxyHosts=localhost|127.0.0.1|[::1]"));
        // the user's own variables are kept (inherited), their NO_PROXY extended
        let own = Proxy {
            https_proxy: Some("http://user:pw@p:3128".into()),
            no_proxy: Some("intra.corp, localhost".into()),
            ..Proxy::default()
        };
        let (v, jvm) = super::proxy_env(&own, "");
        assert!(v.iter().all(|(k, _)| k != "HTTPS_PROXY"));
        assert_eq!(
            v,
            vec![(
                "NO_PROXY".to_string(),
                "intra.corp,localhost,127.0.0.1,::1".to_string()
            )]
        );
        assert!(
            jvm.contains("-Dhttps.proxyHost=p -Dhttps.proxyPort=3128"),
            "{jvm}"
        );
        // the user's JVM proxy options win; no proxy: nothing
        assert_eq!(super::proxy_env(&own, "-Dhttps.proxyHost=x").1, "");
        assert_eq!(
            super::proxy_env(&Proxy::default(), ""),
            (vec![], String::new())
        );
    }

    use super::*;

    #[test]
    fn isolation_and_telemetry_variables_are_set() {
        let ctx = ScanContext::for_test(r"D:\TUMR".into(), &[("PATH", r"C:\Windows")]);
        let env = child_env(&ctx, &Selection::default());
        assert_eq!(env["ANDROID_USER_HOME"], r"D:\TUMR\android-user-home");
        assert_eq!(env["ANDROID_EMULATOR_HOME"], r"D:\TUMR\android-user-home");
        assert_eq!(env["ANDROID_AVD_HOME"], r"D:\TUMR\android-user-home\avd");
        assert_eq!(env["TEMP"], r"D:\TUMR\tmp");
        assert_eq!(
            env["JAVA_TOOL_OPTIONS"],
            r"-Djdk.net.unixdomain.tmpdir=D:\TUMR\tmp\jvm"
        );
        assert_eq!(env["FLUTTER_SUPPRESS_ANALYTICS"], "true");
        assert_eq!(
            env["GRADLE_OPTS"],
            "\"-Dorg.gradle.daemon.registry.base=D:\\TUMR\\gradle-daemons\" -Dorg.gradle.daemon.idletimeout=600000",
            "OPT-137, 138"
        );
        let own = ScanContext::for_test(r"D:\TUMR".into(), &[("GRADLE_OPTS", "-Xmx64m")]);
        assert!(child_env(&own, &Selection::default())["GRADLE_OPTS"].ends_with("600000 -Xmx64m"));
        assert_eq!(
            env["ORG_GRADLE_PROJECT_android.builder.sdkDownload"], "false",
            "TB-34: no SDK downloads by Gradle itself"
        );
        assert_eq!(env["EXPO_NO_TELEMETRY"], "1");
        assert!(
            !env.contains_key("GRADLE_USER_HOME"),
            "Gradle cache stays shared"
        );
        // step 1.11: nothing that defaults to AppData or ~/.expo
        assert_eq!(env["PUB_CACHE"], r"D:\TUMR\cache\pub");
        assert_eq!(env["npm_config_cache"], r"D:\TUMR\cache\npm");
        assert_eq!(env["__UNSAFE_EXPO_HOME_DIRECTORY"], r"D:\TUMR\expo-home");
        assert!(!env.contains_key("APPDATA"), "only with isolate_appdata");
        let flutter = child_env(
            &ctx,
            &Selection {
                isolate_appdata: true,
                ..Selection::default()
            },
        );
        assert_eq!(flutter["APPDATA"], r"D:\TUMR\appdata");
        assert_eq!(flutter["LOCALAPPDATA"], r"D:\TUMR\localappdata");
        assert!(!env.contains_key("LOCALAPPDATA"));
        assert!(
            !env.contains_key("ANDROID_ADB_SERVER_PORT"),
            "only when a port is chosen"
        );
        let with_adb = child_env(
            &ctx,
            &Selection {
                adb_port: Some(5137),
                ..Selection::default()
            },
        );
        assert_eq!(
            with_adb["ANDROID_ADB_SERVER_PORT"], "5137",
            "tools use our private adb server"
        );
        assert!(
            !with_adb.contains_key("ADB_LIBUSB"),
            "USB-D12a dropped: default adb backend"
        );
    }

    #[test]
    fn emulator_discovery_looks_in_managed_tmp_first() {
        let mut ctx = ScanContext::for_test(r"D:\TUMR".into(), &[]);
        ctx.local_app_data = Some(r"C:\Users\u\AppData\Local".into());
        let d = emulator_discovery_dirs(&ctx);
        assert_eq!(d[0], PathBuf::from(r"D:\TUMR\tmp\avd\running"));
        assert_eq!(
            d[1],
            PathBuf::from(r"C:\Users\u\AppData\Local\Temp\avd\running")
        );
    }

    #[test]
    fn user_jvm_options_are_kept_and_fix_not_duplicated() {
        let ctx = ScanContext::for_test(r"D:\TUMR".into(), &[("JAVA_TOOL_OPTIONS", "-Xmx2g")]);
        assert_eq!(
            child_env(&ctx, &Selection::default())["JAVA_TOOL_OPTIONS"],
            r"-Xmx2g -Djdk.net.unixdomain.tmpdir=D:\TUMR\tmp\jvm"
        );
        let ctx = ScanContext::for_test(
            r"D:\TUMR".into(),
            &[("JAVA_TOOL_OPTIONS", r"-Djdk.net.unixdomain.tmpdir=E:\t")],
        );
        assert_eq!(
            child_env(&ctx, &Selection::default())["JAVA_TOOL_OPTIONS"],
            r"-Djdk.net.unixdomain.tmpdir=E:\t"
        );
    }

    #[test]
    fn chosen_tools_lead_path_and_other_java_is_removed() {
        let base = std::env::temp_dir().join(format!("tumr-recipe-{}", std::process::id()));
        let (old_jre, jdk) = (base.join("oldjre").join("bin"), base.join("jdk"));
        std::fs::create_dir_all(&old_jre).unwrap();
        std::fs::write(old_jre.join("java.exe"), "").unwrap();
        std::fs::create_dir_all(jdk.join("bin")).unwrap();
        std::fs::write(jdk.join("bin").join("java.exe"), "").unwrap();
        let user_path = format!(r"{};C:\Windows;C:\Windows", old_jre.display());
        let ctx = ScanContext::for_test(base.join("root"), &[("PATH", &user_path)]);
        let sel = Selection {
            jdk_home: Some(jdk.clone()),
            android_sdk: Some(PathBuf::from(r"D:\sdk")),
            ..Selection::default()
        };
        let path = child_path(&ctx, &sel);
        let parts: Vec<&str> = path.split(';').collect();
        assert_eq!(parts[0], jdk.join("bin").display().to_string());
        assert_eq!(parts[1], r"D:\sdk\platform-tools");
        assert!(
            !path.contains("oldjre"),
            "other Java folder must be removed: {path}"
        );
        assert_eq!(
            parts.iter().filter(|p| **p == r"C:\Windows").count(),
            1,
            "duplicates removed"
        );
        let env = child_env(&ctx, &sel);
        assert_eq!(env["ANDROID_HOME"], r"D:\sdk");
        assert_eq!(env["ANDROID_SDK_ROOT"], r"D:\sdk");
        let _ = std::fs::remove_dir_all(&base);
    }
}
