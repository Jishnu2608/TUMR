//! What TUMR knows about a project's JavaScript bundler setup: Fast Refresh that cannot keep the
//! app's state (TB-44), and Metro's cache after a changed configuration (TB-45).

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use tumr_adapter::{Problem, Severity};

/// Files that decide how Babel and Metro translate the project.
pub const CONFIG: &[&str] = &[
    "babel.config.js",
    "babel.config.cjs",
    "babel.config.mjs",
    "babel.config.json",
    "babel.config.ts",
    ".babelrc",
    ".babelrc.js",
    ".babelrc.json",
    "metro.config.js",
    "metro.config.cjs",
    "metro.config.mjs",
    "metro.config.ts",
];

/// A file of an npm package, looked up as Node does: here, then in the folders above.
fn package_file(root: &Path, rel: &str) -> Option<String> {
    root.ancestors()
        .map(|d| d.join("node_modules").join(rel))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(p).ok())
}

fn package_version(root: &Path, package: &str) -> Option<String> {
    let text = package_file(root, &format!("{package}/package.json"))?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v["version"].as_str().map(str::to_string)
}

fn config_texts(root: &Path) -> Vec<(&'static str, String)> {
    CONFIG
        .iter()
        .filter_map(|f| Some((*f, std::fs::read_to_string(root.join(f)).ok()?)))
        .collect()
}

/// TB-44: a warning when a saved change resets the app's screen. Metro 0.83 and newer no longer
/// tell the Babel transformer that Fast Refresh is on (`hot`), and React Native's transformer
/// leaves the Fast Refresh plugin out without it (React Native 0.81 to 0.89.0, fixed in 0.89.1).
/// Read from the installed packages, not from version numbers; a package that is not found (or a
/// project that adds the plugin itself) gives no warning. Expo has its own transformer.
#[must_use]
pub fn state_lost_at_save(root: &Path) -> Option<Problem> {
    let transformer = package_file(root, "@react-native/metro-babel-transformer/src/index.js")?;
    let asks_for_hot = transformer.contains("options.dev && options.hot)");
    let options = package_file(root, "metro/src/lib/splitBundleOptions.js")?;
    let gets_hot = options.contains("hot:");
    let configs = config_texts(root);
    if !asks_for_hot || gets_hot || configs.iter().any(|(_, t)| t.contains("react-refresh")) {
        return None;
    }
    let version = package_version(root, "react-native")?;
    let file = configs
        .iter()
        .map(|(f, _)| *f)
        .find(|f| f.contains("babel"));
    Some(Problem {
        severity: Severity::Warning,
        message: format!(
            "Fast Refresh resets the app's screen at every saved change: React Native {version} leaves out its plugin with this Metro version. Update React Native to 0.89.1 or newer, or add this to babel.config.js: overrides: [{{ exclude: /node_modules/, env: {{ development: {{ plugins: ['react-refresh/babel'] }} }} }}]"
        ),
        file: file.map(str::to_string),
        line: None,
        column: None,
        source: "react-native".into(),
    })
}

/// TB-45: Metro's cache does not notice a changed Babel or Metro configuration; files that did not
/// change keep their old translation.
#[derive(Debug)]
pub struct CacheCheck {
    record: PathBuf,
    now: String,
    /// The configuration is another one than at the last start: Metro's cache must go.
    pub reset: bool,
}

impl CacheCheck {
    /// Compares the configuration with the one of the last start, noted next to Metro's cache in
    /// `temp`. Without a note (first start) the cache stays.
    #[must_use]
    pub fn new(root: &Path, temp: &Path) -> Self {
        let mut h = std::hash::DefaultHasher::new();
        root.display().to_string().to_lowercase().hash(&mut h);
        let record = temp.join(format!("tumr-metro-config-{:016x}.txt", h.finish()));
        let now: String = config_texts(root)
            .into_iter()
            .flat_map(|(f, t)| [format!("\n== {f}\n"), t])
            .collect();
        let reset = std::fs::read_to_string(&record).is_ok_and(|then| then != now);
        Self { record, now, reset }
    }

    /// Notes the configuration Metro was started with.
    pub fn started(&self) {
        let _ = std::fs::write(&self.record, &self.now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-bundler-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn a_project_whose_fast_refresh_loses_the_state_is_named() {
        let d = temp("refresh");
        let app = d.join("apps").join("mobile");
        write(&app, "babel.config.js", "module.exports = {};");
        assert!(state_lost_at_save(&app).is_none(), "packages not there");
        // as installed with React Native 0.81.6 and Metro 0.83.8, in the folder above (workspace)
        let strict = "if (options.dev && options.hot) {";
        let nm = |rel: &str, text: &str| write(&d.join("node_modules"), rel, text);
        nm("@react-native/metro-babel-transformer/src/index.js", strict);
        nm(
            "metro/src/lib/splitBundleOptions.js",
            "transformOptions: { dev: options.dev }",
        );
        nm("react-native/package.json", r#"{"version":"0.81.6"}"#);
        let p = state_lost_at_save(&app).unwrap();
        assert!(p.message.contains("React Native 0.81.6") && p.message.contains("0.89.1"));
        assert_eq!(p.file.as_deref(), Some("babel.config.js"));
        assert_eq!(p.severity, Severity::Warning);
        // the project adds the plugin itself
        write(&app, "babel.config.js", "plugins: ['react-refresh/babel']");
        assert!(state_lost_at_save(&app).is_none());
        write(&app, "babel.config.js", "module.exports = {};");
        // older Metro (0.82) passes it on
        nm(
            "metro/src/lib/splitBundleOptions.js",
            "transformOptions: { hot: options.hot }",
        );
        assert!(state_lost_at_save(&app).is_none());
        // React Native 0.89.1 no longer needs it
        nm(
            "metro/src/lib/splitBundleOptions.js",
            "transformOptions: {}",
        );
        nm(
            "@react-native/metro-babel-transformer/src/index.js",
            "if (options.dev && options.hot !== false) {",
        );
        assert!(state_lost_at_save(&app).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_changed_configuration_empties_metros_cache_once() {
        let (root, tmp) = (temp("cache"), temp("cache-tmp"));
        write(&root, "babel.config.js", "a");
        let first = CacheCheck::new(&root, &tmp);
        assert!(!first.reset, "first start");
        first.started();
        assert!(!CacheCheck::new(&root, &tmp).reset, "nothing changed");
        write(&root, "App.tsx", "x");
        assert!(!CacheCheck::new(&root, &tmp).reset, "app code is no config");
        write(&root, "babel.config.js", "b");
        let changed = CacheCheck::new(&root, &tmp);
        assert!(changed.reset);
        assert!(
            CacheCheck::new(&root, &tmp).reset,
            "still, until Metro started"
        );
        changed.started();
        assert!(!CacheCheck::new(&root, &tmp).reset);
        write(&root, "metro.config.js", "c");
        assert!(CacheCheck::new(&root, &tmp).reset, "a new file counts");
        for d in [root, tmp] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
