//! MATE-050: `mate.demo`, a finished copy of a project in TUMR Mate that runs without this PC, to
//! show it to somebody. It is an entry of its own, so the project that is being worked on stays
//! as it is. Kotlin, Java and Flutter projects are files in Mate already and need no copy.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tumr_api::methods::{MateCheckParams, MateDemoParams, MateSendParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::link::{project_id, Engine, Project};

use crate::api_server::{ok, ApiState};

/// A person has to wait for it to arrive over a cable or Wi-Fi.
const LARGEST: u64 = 300_000_000;

pub fn demo(state: &ApiState, id: Id, p: &MateDemoParams) -> Response {
    match inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn failed(e: impl std::fmt::Display) -> RpcError {
    RpcError::new(codes::UNAVAILABLE, e.to_string())
}

fn inner(state: &ApiState, p: &MateDemoParams) -> Result<Value, RpcError> {
    let path = crate::run_api::normalise(&p.path);
    crate::project_api::require_trusted(state, &path)?;
    let folder = Path::new(&path);
    let check = crate::mate_api::check_inner(
        state,
        &MateCheckParams {
            path: path.clone(),
            target: p.target.clone(),
            ..Default::default()
        },
    )?;
    let engine = crate::mate_host::engine_of(check["kind"].as_str().unwrap_or_default());
    if !matches!(engine, Engine::Web | Engine::ReactNative) {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            "a Kotlin, Java or Flutter project already runs without the PC: open it once with `tumr mate start`, then from TUMR Mate's list",
        ));
    }
    if check["opens"] != true {
        return Err(failed(
            "this project does not open in TUMR Mate; `tumr mate check` says why",
        ));
    }
    let t = crate::app_api::target(state, p.target.as_deref())?;
    let (group, _, _) = crate::build_api::turn(state, &path, "make the demo when it runs")?;
    let sink = crate::run_api::events_sink(state);
    let (_, ctx) = crate::run_api::context_for(state, &path, &t.serial, &group)?;
    let mut id = project_id(folder);
    id.truncate(55);
    let id = format!("{id}-demo");
    let work = state.data_root.join("cache").join("demo").join(&id);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(failed)?;
    let done = (|| {
        let (files, made) = if engine == Engine::Web {
            let made = tumr_adapter::PreviewProject {
                url: None,
                component: None,
                entry: Some("index.html".into()),
                config: None,
                file: None,
            };
            (tumr_adapter_web::demo(&ctx, &sink).map_err(failed)?, made)
        } else {
            let out = work.join("files");
            std::fs::create_dir_all(&out).map_err(failed)?;
            let made = tumr_adapter_react_native::demo(&ctx, &out, &sink).map_err(failed)?;
            (out, made)
        };
        let zip = work.join("demo.zip");
        pack(&files, &zip).map_err(failed)?;
        let name = crate::home_api::name_of(&state.data_root, &path).unwrap_or_else(|| {
            folder
                .file_name()
                .map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned())
        });
        let project = Project {
            id: id.clone(),
            name: format!("{name} (demo)"),
            engine,
            url: None,
            component: made.component,
            entry: made.entry,
            config: made.config,
            activity: None,
            demo: true,
            sdk: String::new(), // `send_inner` chooses it
            icon: crate::icon::of(folder).map(|i| crate::icon::text(&i)),
        };
        crate::mate_api::send_inner(
            state,
            &MateSendParams {
                target: p.target.clone(),
                package: None,
                path: Some(path.clone()),
                project: json!(project),
                file: Some(zip.display().to_string()),
            },
        )
    })();
    let _ = std::fs::remove_dir_all(&work);
    done
}

fn pack(folder: &Path, to: &Path) -> Result<(), String> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut look = vec![folder.to_path_buf()];
    while let Some(d) = look.pop() {
        for e in std::fs::read_dir(d).map_err(|e| e.to_string())?.flatten() {
            let kind = e.file_type().map_err(|e| e.to_string())?;
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            if kind.is_dir() && !hidden && e.file_name() != "node_modules" {
                look.push(e.path());
            } else if kind.is_file() && !hidden {
                files.push(e.path());
            }
        }
    }
    files.sort();
    let bytes: u64 = files
        .iter()
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| m.len())
        .sum();
    if bytes > LARGEST {
        return Err(format!(
            "the demo is {} MB; the most is {} MB",
            bytes / 1_000_000,
            LARGEST / 1_000_000
        ));
    }
    let out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let how = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default());
    for f in files {
        let name = f
            .strip_prefix(folder)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        z.start_file(name, how).map_err(|e| e.to_string())?;
        let mut from = std::fs::File::open(&f).map_err(|e| e.to_string())?;
        std::io::copy(&mut from, &mut z).map_err(|e| e.to_string())?;
    }
    z.finish()
        .map_err(|e| e.to_string())?
        .flush()
        .map_err(|e| e.to_string())
}
