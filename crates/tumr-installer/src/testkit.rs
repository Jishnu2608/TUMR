//! Test helpers: temp folders, zip builder and a tiny local HTTP server with Range support.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A fresh test folder under `%TEMP%\tumr-tests` (TEST-004: leftovers are swept by the next run).
pub fn tmp_dir(tag: &str) -> PathBuf {
    tumr_platform::test_dirs::fresh(&format!("inst-{tag}"))
}

pub fn make_zip(path: &Path, files: &[(&str, &[u8])]) -> PathBuf {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
    path.to_path_buf()
}

/// How the server answers one path.
#[derive(Clone)]
pub struct Route {
    pub body: Vec<u8>,
    /// Close the connection after this many body bytes, for the first N requests.
    pub cut_after: Option<(usize, usize)>,
    /// Answer with this status (and `Retry-After: 0`) for the first N requests.
    pub refuse: Option<(u16, usize)>,
    /// Answer 200 with the full body even when a Range is asked for.
    pub ignore_range: bool,
    /// Respond with a redirect to this location instead.
    pub redirect: Option<String>,
    /// Send the body in chunks of this size with a pause after each (slow server).
    pub throttle: Option<(usize, std::time::Duration)>,
}

impl Route {
    pub fn body(b: &[u8]) -> Self {
        Self {
            body: b.to_vec(),
            cut_after: None,
            refuse: None,
            ignore_range: false,
            redirect: None,
            throttle: None,
        }
    }
}

pub struct TestServer {
    pub base: String,
    pub requests: Arc<AtomicUsize>,
    pub ranges: Arc<Mutex<Vec<Option<String>>>>,
}

impl TestServer {
    pub fn start(routes: HashMap<String, Route>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let requests = Arc::new(AtomicUsize::new(0));
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let routes = Arc::new(Mutex::new(routes));
        let (rq, rg) = (requests.clone(), ranges.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (routes, rq, rg) = (routes.clone(), rq.clone(), rg.clone());
                std::thread::spawn(move || {
                    let _ = handle(stream, &routes, &rq, &rg);
                });
            }
        });
        Self {
            base,
            requests,
            ranges,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

fn handle(
    mut s: TcpStream,
    routes: &Mutex<HashMap<String, Route>>,
    requests: &AtomicUsize,
    ranges: &Mutex<Vec<Option<String>>>,
) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let path = line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_string();
    let mut range: Option<String> = None;
    loop {
        let mut h = String::new();
        r.read_line(&mut h)?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }
    let n = requests.fetch_add(1, Ordering::SeqCst);
    ranges.lock().unwrap().push(range.clone());
    let route = {
        let mut map = routes.lock().unwrap();
        let Some(route) = map.get_mut(&path) else {
            s.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )?;
            return Ok(());
        };
        let snapshot = route.clone();
        if let Some((bytes, times)) = route.cut_after {
            route.cut_after = (times > 1).then_some((bytes, times - 1));
        }
        if let Some((status, times)) = route.refuse {
            route.refuse = (times > 1).then_some((status, times - 1));
        }
        snapshot
    };
    let _ = n;
    if let Some((status, _)) = route.refuse {
        write!(s, "HTTP/1.1 {status} Busy\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    if let Some(loc) = &route.redirect {
        write!(s, "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    let total = route.body.len();
    let start = match (&range, route.ignore_range) {
        (Some(r), false) => r
            .trim_start_matches("bytes=")
            .trim_end_matches('-')
            .parse::<usize>()
            .unwrap_or(0),
        _ => 0,
    };
    if start >= total && total > 0 && range.is_some() && !route.ignore_range {
        write!(s, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    let body = &route.body[start..];
    if start > 0 {
        write!(
            s,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            total - 1,
            body.len()
        )?;
    } else {
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
    }
    match route.cut_after {
        Some((bytes, _)) if bytes < body.len() => {
            s.write_all(&body[..bytes])?;
            s.flush()?;
            // drop the connection mid-body
        }
        _ => match route.throttle {
            Some((chunk, pause)) => {
                for part in body.chunks(chunk.max(1)) {
                    s.write_all(part)?;
                    s.flush()?;
                    std::thread::sleep(pause);
                }
            }
            None => s.write_all(body)?,
        },
    }
    Ok(())
}
