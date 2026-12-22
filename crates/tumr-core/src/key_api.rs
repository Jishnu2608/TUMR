//! TB-25: `project.debug_key`: the debug keys on this PC with their fingerprints (Google sign-in
//! and Maps ask for them), and the one a project's builds are signed with. A key is only ever
//! read where it is, never copied; the choice is a line in `debug-keys.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tumr_api::methods::DebugKeyParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_device::signing::{apk_cert, keystore_cert, Cert};

use crate::api_server::{ok, ApiState};

const FILE: &str = "debug-keys.json";

/// Project folder (lower case) → keystore.
type Choices = BTreeMap<String, String>;

fn choices(data_root: &Path) -> Choices {
    std::fs::read_to_string(data_root.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// The keystore chosen for a project; `None`: the project's own key, else TUMR's.
pub(crate) fn chosen(data_root: &Path, project: &str) -> Option<PathBuf> {
    choices(data_root)
        .remove(&project.to_lowercase())
        .map(PathBuf::from)
}

fn choose(data_root: &Path, project: &str, store: Option<&Path>) -> std::io::Result<()> {
    let mut all = choices(data_root);
    let key = project.to_lowercase();
    match store {
        Some(s) => all.insert(key, s.display().to_string()),
        None => all.remove(&key),
    };
    let text = serde_json::to_string_pretty(&all).unwrap_or_default();
    // whole or not at all: another project's choice must survive a crash here
    let tmp = data_root.join(format!("{FILE}.new"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, data_root.join(FILE))
}

/// TUMR's own debug key; it exists after the first build.
pub(crate) fn own_store(toolchains: &Path) -> PathBuf {
    tumr_env::recipe::IsolationDirs::under(toolchains)
        .android_user_home
        .join("debug.keystore")
}

/// `keytool` of a managed JDK, else of `JAVA_HOME`.
pub(crate) fn keytool(toolchains: &Path) -> Option<PathBuf> {
    std::fs::read_dir(toolchains.join("jdks"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .chain(std::env::var_os("JAVA_HOME").map(Into::into))
        .map(|home| home.join("bin").join("keytool.exe"))
        .find(|k| k.is_file())
}

fn view(id: &str, store: Option<&Path>, cert: Option<&Cert>) -> Value {
    json!({
        "id": id, "file": store.map(|s| s.display().to_string()),
        "sha1": cert.map(Cert::sha1), "sha256": cert.map(Cert::sha256),
    })
}

/// The newest debug APK of the project, whichever framework made it: its key is the one that
/// counts, also when the project brings its own.
fn last_build(project: &Path) -> Option<PathBuf> {
    let gradle = |root: PathBuf| {
        tumr_adapter_gradle::app_modules(&root)
            .iter()
            .filter_map(|m| tumr_adapter_gradle::debug_apk(&root, m))
            .collect::<Vec<_>>()
    };
    let mut all = gradle(project.to_path_buf());
    all.extend(gradle(project.join("android")));
    all.push(project.join("build/app/outputs/flutter-apk/app-debug.apk"));
    all.into_iter()
        .filter_map(|p| Some((std::fs::metadata(&p).and_then(|m| m.modified()).ok()?, p)))
        .max()
        .map(|(_, p)| p)
}

pub fn debug_key(state: &ApiState, id: Id, p: &DebugKeyParams) -> Response {
    match inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn inner(state: &ApiState, p: &DebugKeyParams) -> Result<Value, RpcError> {
    let invalid = |e: String| RpcError::new(codes::INVALID_PARAMS, e);
    let project = crate::run_api::normalise(&p.path);
    if !Path::new(&project).is_dir() {
        return Err(invalid(format!("{project} is not a folder")));
    }
    let tool = keytool(&state.toolchains).ok_or_else(|| {
        RpcError::new(
            codes::UNAVAILABLE,
            "reading a key needs a JDK; run `tumr install <folder>` once",
        )
    })?;
    let own = own_store(&state.toolchains);
    let studio = tumr_adapter::signing::studio_key();
    if let Some(want) = p.use_key.as_deref() {
        let store = match want {
            "tumr" => None,
            "studio" => Some(studio.clone().filter(|s| s.is_file()).ok_or_else(|| {
                invalid("Android Studio has made no debug key on this PC yet; it does at its first build".into())
            })?),
            file => Some(PathBuf::from(file)),
        };
        if let Some(s) = &store {
            if keystore_cert(&tool, s).is_none() {
                return Err(invalid(format!(
                    "{} is no Android debug key (alias `androiddebugkey`, password `android`)",
                    s.display()
                )));
            }
        }
        choose(&state.data_root, &project, store.as_deref())
            .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, format!("{FILE}: {e}")))?;
        tracing::info!(project = %project, key = want, "debug key chosen");
    }
    let chosen = chosen(&state.data_root, &project);
    let cert = |s: &Path| keystore_cert(&tool, s);
    let mut keys = vec![view("tumr", Some(&own), cert(&own).as_ref())];
    if let Some(s) = &studio {
        keys.push(view("studio", Some(s), cert(s).as_ref()));
    }
    let uses = match &chosen {
        None => "default",
        Some(c) if Some(c) == studio.as_ref() => "studio",
        Some(c) => {
            keys.push(view("chosen", Some(c), cert(c).as_ref()));
            "chosen"
        }
    };
    let apk = last_build(Path::new(&project));
    let signed = apk.as_deref().and_then(apk_cert);
    Ok(json!({
        "project": project, "uses": uses, "keys": keys,
        "last_build": signed.is_some().then(|| view("last_build", apk.as_deref(), signed.as_ref())),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_project_keeps_its_own_choice() {
        let d = std::env::temp_dir().join(format!("tumr-keys-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(chosen(&d, r"C:\a"), None);
        choose(&d, r"C:\A", Some(Path::new(r"C:\k1"))).unwrap();
        choose(&d, r"C:\b", Some(Path::new(r"C:\k2"))).unwrap();
        assert_eq!(chosen(&d, r"c:\a"), Some(PathBuf::from(r"C:\k1")));
        choose(&d, r"C:\a", None).unwrap();
        assert_eq!(chosen(&d, r"C:\a"), None);
        assert_eq!(chosen(&d, r"C:\b"), Some(PathBuf::from(r"C:\k2")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
