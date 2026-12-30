//! A web project inside TUMR Mate: the project's own server as in a run, the page in Mate's web
//! view. Errors of the page come from the device's log, where the web view writes its console.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tumr_adapter::{
    Adapter as _, AdapterContext, AdapterError, Event, Phase, PreviewHost, PreviewProject,
    ReloadKind, RunningApp, Shared, Sink,
};

use crate::{adb, server, start_dev_server, start_serving, AdbTarget, Serving, Web};

/// The first page of a dev server is made while the browser waits: Next.js took 20 s and more.
const SHOWN: Duration = Duration::from_secs(90);

pub(crate) fn start(
    adapter: Web,
    ctx: &AdapterContext,
    host: Arc<dyn PreviewHost>,
    sink: &Sink,
) -> Result<Box<dyn RunningApp>, AdapterError> {
    if let Some(i) = adapter.validate_preview(ctx).into_iter().next() {
        return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
    }
    let (serving, port, hmr) = start_serving(ctx, sink)?;
    let app = WebPreview {
        dev: AdbTarget {
            exe: ctx.device.adb.adb_exe.clone(),
            port: ctx.device.adb.port,
            serial: ctx.device.serial.clone(),
            env: ctx.device.adb.env.clone(),
        },
        ctx: ctx.clone(),
        host,
        serving: Some(serving),
        port,
        hmr,
        sink: sink.clone(),
    };
    match app.open(sink) {
        Ok(()) => Ok(Box::new(app)),
        Err(e) => {
            Box::new(app).stop();
            Err(e)
        }
    }
}

struct WebPreview {
    dev: AdbTarget,
    ctx: AdapterContext,
    host: Arc<dyn PreviewHost>,
    serving: Option<Serving>,
    port: u16,
    /// The project's server brings saved files into the page by itself.
    hmr: bool,
    sink: Sink,
}

impl std::fmt::Debug for WebPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebPreview")
            .field("port", &self.port)
            .field("hmr", &self.hmr)
            .finish_non_exhaustive()
    }
}

/// MATE-050: the finished pages of the project, made by its own `build` script; the folder they are in.
///
/// # Errors
/// There is no such script, it failed, or it makes something only a server can run.
pub fn demo(ctx: &AdapterContext, sink: &Sink) -> Result<std::path::PathBuf, AdapterError> {
    let root = &ctx.project;
    let package: serde_json::Value = std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if package["scripts"]["build"].is_null() {
        // plain pages need none
        return if root.join("index.html").is_file() && package.is_null() {
            Ok(root.clone())
        } else {
            Err(AdapterError::Failed(
                "its package.json has no `build` script".into(),
            ))
        };
    }
    let pm = crate::package_manager(root);
    if !crate::dependencies_installed(root) {
        crate::run_tool(ctx, pm, &["install"], sink)?;
    }
    let begun = std::time::SystemTime::now();
    crate::run_tool(ctx, pm, &["run", "build"], sink)?;
    ["dist", "build", "out", "www", "public"]
        .iter()
        .map(|d| root.join(d))
        .find(|d| {
            std::fs::metadata(d.join("index.html"))
                .and_then(|m| m.modified())
                .is_ok_and(|m| m + Duration::from_secs(2) > begun)
        })
        .ok_or_else(|| {
            AdapterError::Failed(
                "its build made no folder with an index.html (dist, build or out). A demo is made of finished pages; Next.js makes them with `output: \"export\"`".into(),
            )
        })
}

impl WebPreview {
    fn link(&self) -> Result<(), AdapterError> {
        let p = format!("tcp:{}", self.port);
        adb(&self.dev, &["reverse", &p, &p]).map(|_| ())
    }

    fn open(&self, sink: &Sink) -> Result<(), AdapterError> {
        self.link()?;
        let begun = Instant::now();
        self.host.open(&self.project(), sink)?;
        // MATE-072
        let line = if self.host.wait_shown(SHOWN) {
            let s = begun.elapsed().as_secs_f64();
            format!("the page showed {s:.1} s after it was asked for")
        } else {
            "the page shows nothing yet".into()
        };
        sink(Event::Log { line });
        Ok(())
    }

    fn project(&self) -> PreviewProject {
        PreviewProject {
            url: Some(format!("http://localhost:{}/", self.port)),
            ..PreviewProject::default()
        }
    }

    fn serving(&self) -> bool {
        match &self.serving {
            Some(Serving::Static(_)) => true,
            Some(Serving::Script(d)) => self.ctx.supervisor.is_running(&d.name),
            None => false,
        }
    }
}

impl RunningApp for WebPreview {
    fn package(&self) -> &str {
        self.host.package()
    }

    fn shared(&self) -> Option<Shared> {
        Some(Shared {
            port: self.port,
            project: self.project(),
            refreshes: self.hmr,
            returns: false,
        })
    }

    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.link()?;
        if self.host.still_open() {
            // a page without its server does not try again by itself
            return self.host.reload();
        }
        self.open(sink)
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        if kind == ReloadKind::Full {
            sink(Event::Phase {
                phase: Phase::Reloading,
                message: "restarting the dev server".into(),
            });
            if let Some(Serving::Script(d)) = self.serving.take() {
                d.stop(&self.ctx.supervisor);
                let how = server::kind(&self.ctx.project, self.port);
                let (d, p) = start_dev_server(&self.ctx, &how, self.port, &self.sink)?;
                self.serving = Some(Serving::Script(d));
                self.port = p;
            }
            self.open(sink)?;
        } else if !self.host.is_open() {
            // the page's process ended: the repaired page needs a new start
            self.open(sink)?;
        } else if kind == ReloadKind::Restart || !self.hmr {
            self.host.reload()?;
        }
        let took = start.elapsed();
        sink(Event::Reloaded {
            kind,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn is_alive(&mut self) -> bool {
        self.serving() && self.host.is_open()
    }

    fn stop(mut self: Box<Self>) {
        self.host.close();
        if let Some(Serving::Script(d)) = self.serving.take() {
            d.stop(&self.ctx.supervisor);
        }
        let p = format!("tcp:{}", self.port);
        let _ = adb(&self.dev, &["reverse", "--remove", &p]);
    }
}
