//! The web app's server on the PC: the project's own dev server (`npm run dev`, ...) or, for a
//! plain HTML folder, a small static file server. Both listen on 127.0.0.1 only; the device
//! reaches them through `adb reverse`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::Value;

/// How the project is served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A folder with `index.html` and no `package.json`: the built-in static server; the page
    /// is reloaded after each saved file.
    Static,
    /// A `package.json` script (`dev`, else `start`).
    Script {
        script: String,
        /// The framework applies saved files itself (Vite, Next.js, ...). Otherwise the page is
        /// reloaded after each saved file.
        hmr: bool,
        /// Port and host arguments the tool understands (after `--`).
        args: Vec<String>,
        /// The tool reads `PORT` (Create React App and most others).
        port_env: bool,
    },
}

fn package_json(root: &Path) -> Option<Value> {
    std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

/// Whether the project lists any dependency (an install is needed before the first run).
#[must_use]
pub fn has_dependencies(root: &Path) -> bool {
    package_json(root).is_some_and(|p| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|k| p[*k].as_object().is_some_and(|o| !o.is_empty()))
    })
}

/// Reads how the project runs; `port` is the port it should listen on.
#[must_use]
pub fn kind(root: &Path, port: u16) -> Kind {
    let Some(pj) = package_json(root) else {
        return Kind::Static;
    };
    let (script, cmd) = ["dev", "start"]
        .iter()
        .find_map(|k| {
            pj["scripts"][*k]
                .as_str()
                .map(|c| ((*k).to_string(), c.trim().to_string()))
        })
        .unwrap_or_else(|| ("dev".into(), String::new()));
    let dep = |n: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|k| pj[*k].get(n).is_some())
    };
    let hmr = tumr_resolver::project::WEB_DEPS.iter().any(|d| dep(d));
    let p = port.to_string();
    let first = cmd.split_whitespace().next().unwrap_or("");
    let args: Vec<String> = match first {
        "vite" => vec!["--port", &p, "--strictPort", "--host", "127.0.0.1"],
        "next" if cmd.starts_with("next dev") => vec!["-p", &p, "-H", "127.0.0.1"],
        "astro" | "nuxt" | "nuxi" | "ng" => vec!["--port", &p, "--host", "127.0.0.1"],
        _ => vec![],
    }
    .into_iter()
    .map(String::from)
    .collect();
    Kind::Script {
        script,
        hmr,
        port_env: args.is_empty(),
        args,
    }
}

/// `cmd.exe` arguments that run the script with the package manager.
#[must_use]
pub fn script_args(pm: &str, script: &str, args: &[String]) -> Vec<String> {
    let mut a: Vec<String> = ["/d", "/c", pm, "run", script]
        .into_iter()
        .map(String::from)
        .collect();
    if !args.is_empty() {
        // npm and bun need `--` before the script's own arguments; pnpm and yarn pass them on
        if matches!(pm, "npm" | "bun") {
            a.push("--".into());
        }
        a.extend(args.iter().cloned());
    }
    a
}

/// Removes ANSI colour sequences (Vite prints the port in bold).
#[must_use]
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The local port a dev server's output line announces (`http://localhost:5173/`).
#[must_use]
pub fn announced_port(line: &str) -> Option<u16> {
    let l = strip_ansi(line);
    for host in ["http://localhost:", "http://127.0.0.1:", "http://[::1]:"] {
        if let Some(i) = l.find(host) {
            let digits: String = l[i + host.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(p) = digits.parse() {
                return Some(p);
            }
        }
    }
    None
}

/// The built-in static file server for a plain HTML folder.
#[derive(Debug)]
pub struct StaticServer {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The file a request path names inside `root`; `None` outside it or when missing.
#[must_use]
pub fn resolve(root: &Path, request_path: &str) -> Option<PathBuf> {
    let path = request_path.split(['?', '#']).next().unwrap_or("/");
    let rel = percent_decode(path);
    if rel.split(['/', '\\']).any(|seg| seg == "..") {
        return None;
    }
    let mut p = root.join(rel.trim_start_matches('/'));
    if p.is_dir() {
        p = p.join("index.html");
    }
    let canon = p.canonicalize().ok()?;
    let root = root.canonicalize().ok()?;
    (canon.starts_with(&root) && canon.is_file()).then_some(canon)
}

fn serve(root: &Path, mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = s.read(&mut buf).unwrap_or(0);
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut parts = req.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let (status, ctype, body) = match (method, resolve(root, path)) {
        ("GET" | "HEAD", Some(f)) => (
            "200 OK",
            content_type(&f),
            std::fs::read(&f).unwrap_or_default(),
        ),
        ("GET" | "HEAD", None) => ("404 Not Found", "text/plain", b"not found".to_vec()),
        _ => ("405 Method Not Allowed", "text/plain", Vec::new()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    if method != "HEAD" {
        let _ = s.write_all(&body);
    }
}

impl StaticServer {
    /// Serves `root` on 127.0.0.1:`port`.
    ///
    /// # Errors
    /// The port cannot be bound.
    pub fn start(root: &Path, port: u16) -> std::io::Result<Self> {
        let l = TcpListener::bind(("127.0.0.1", port))?;
        l.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (st, root) = (stop.clone(), root.to_path_buf());
        let handle = std::thread::spawn(move || {
            while !st.load(Ordering::Relaxed) {
                match l.accept() {
                    Ok((s, _)) => {
                        let _ = s.set_nonblocking(false);
                        serve(&root, s);
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for StaticServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-web-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (f, t) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }

    #[test]
    fn kinds_and_arguments() {
        let d = dir(
            "vite",
            &[(
                "package.json",
                r#"{"scripts":{"dev":"vite"},"devDependencies":{"vite":"^6"}}"#,
            )],
        );
        assert_eq!(
            kind(&d, 8200),
            Kind::Script {
                script: "dev".into(),
                hmr: true,
                args: ["--port", "8200", "--strictPort", "--host", "127.0.0.1"]
                    .map(String::from)
                    .to_vec(),
                port_env: false
            }
        );
        let d = dir(
            "next",
            &[(
                "package.json",
                r#"{"scripts":{"dev":"next dev --turbopack"},"dependencies":{"next":"15"}}"#,
            )],
        );
        assert!(
            matches!(kind(&d, 8201), Kind::Script { args, .. } if args == ["-p", "8201", "-H", "127.0.0.1"])
        );
        let d = dir(
            "plain",
            &[("package.json", r#"{"scripts":{"start":"node server.js"}}"#)],
        );
        assert!(
            matches!(kind(&d, 8202), Kind::Script { hmr: false, port_env: true, ref script, .. } if script == "start")
        );
        assert!(!has_dependencies(&d));
        let d = dir("static", &[("index.html", "<p>hi</p>")]);
        assert_eq!(kind(&d, 8203), Kind::Static);
        assert_eq!(
            script_args("npm", "dev", &["-p".into(), "1".into()]),
            ["/d", "/c", "npm", "run", "dev", "--", "-p", "1"]
        );
        assert_eq!(
            script_args("pnpm", "dev", &["-p".into()]),
            ["/d", "/c", "pnpm", "run", "dev", "-p"]
        );
    }

    #[test]
    fn ports_from_output() {
        assert_eq!(
            announced_port("  \u{1b}[32m➜\u{1b}[39m  Local:   \u{1b}[36mhttp://localhost:\u{1b}[1m5173\u{1b}[22m/\u{1b}[39m"),
            Some(5173)
        );
        assert_eq!(
            announced_port("   - Local:        http://127.0.0.1:8201"),
            Some(8201)
        );
        assert_eq!(announced_port("compiled successfully"), None);
    }

    #[test]
    fn static_paths_stay_inside_the_folder() {
        let d = dir("paths", &[("index.html", "x"), ("js/app.js", "y")]);
        assert!(resolve(&d, "/").is_some());
        assert!(resolve(&d, "/js/app.js?v=2").is_some());
        assert!(resolve(&d, "/js%2Fapp.js").is_some());
        assert!(resolve(&d, "/../secret.txt").is_none());
        assert!(resolve(&d, "/%2e%2e/x").is_none());
        assert!(resolve(&d, "/missing.js").is_none());
    }

    #[test]
    fn static_server_serves_files() {
        let d = dir("serve", &[("index.html", "<h1>ok</h1>")]);
        let port = (8290..8299)
            .find(|p| tumr_supervisor::ports::bindable(*p))
            .unwrap();
        let _s = StaticServer::start(&d, port).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        assert!(
            out.starts_with("HTTP/1.1 200") && out.ends_with("<h1>ok</h1>"),
            "{out}"
        );
    }
}
