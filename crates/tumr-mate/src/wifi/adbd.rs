//! A device of adb, on this PC, that is really a phone in the Wi-Fi: adb's own protocol towards
//! TUMR's adb server, and tunnels to Mate behind it.
//!
//! Mate is an app and not the phone's shell. What it cannot know or do is answered here from what
//! Mate said about itself, or goes to Mate as a request of its own kind.

// short answers, a few lines each
#![allow(
    clippy::format_collect,
    clippy::format_push_string,
    clippy::many_single_char_names,
    clippy::single_match_else
)]

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{lock, Here};

const CNXN: u32 = 0x4e58_4e43;
const OPEN: u32 = 0x4e45_504f;
const OKAY: u32 = 0x5941_4b4f;
const CLSE: u32 = 0x4553_4c43;
const WRTE: u32 = 0x4554_5257;
/// With this version nobody computes checksums.
const VERSION: u32 = 0x0100_0001;
const LONGEST: u32 = 256 * 1024;
/// Android asks the person before it installs an app.
const INSTALL: Duration = Duration::from_secs(310);

/// Waits for TUMR's adb server at this port of this PC as long as the phone is there. `adb(true)`:
/// it should connect now.
pub fn serve(port: u16, here: &Arc<Here>, adb: &dyn Fn(bool)) -> io::Result<()> {
    let until = Instant::now() + Duration::from_secs(10);
    let listener = loop {
        // the same phone's last connection may still be ending
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(l) => break l,
            Err(e) if Instant::now() > until => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    listener.set_nonblocking(true)?;
    let mut asked: Option<Instant> = None;
    while !here.gone.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                let gone = here.clone();
                let end = s.try_clone()?;
                std::thread::spawn(move || {
                    while !gone.gone.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    let _ = end.shutdown(std::net::Shutdown::Both);
                });
                let _ = talk(s, here);
                asked = None;
            }
            Err(_) => {
                // also when TUMR has started its adb server anew
                if asked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    asked = Some(Instant::now());
                    adb(true);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    adb(false);
    Ok(())
}

struct Socket {
    ready: Sender<()>,
    data: Sender<Vec<u8>>,
}

type Out = Arc<Mutex<TcpStream>>;

fn send(out: &Out, what: u32, a: u32, b: u32, data: &[u8]) -> io::Result<()> {
    let mut m = Vec::with_capacity(24 + data.len());
    let n = u32::try_from(data.len()).map_err(io::Error::other)?;
    for v in [what, a, b, n, 0, what ^ u32::MAX] {
        m.extend_from_slice(&v.to_le_bytes());
    }
    m.extend_from_slice(data);
    lock(out).write_all(&m)
}

fn talk(mut s: TcpStream, here: &Arc<Here>) -> io::Result<()> {
    s.set_nodelay(true)?;
    let out: Out = Arc::new(Mutex::new(s.try_clone()?));
    let sockets: Arc<Mutex<HashMap<u32, Socket>>> = Arc::default();
    let mut next = 1;
    loop {
        let mut head = [0; 24];
        s.read_exact(&mut head)?;
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let (what, theirs, ours, length) = (word(0), word(4), word(8), word(12));
        if word(20) != what ^ u32::MAX || length > 1024 * 1024 {
            return Err(io::Error::other("not adb"));
        }
        let mut data = vec![0; length as usize];
        s.read_exact(&mut data)?;
        match what {
            CNXN => {
                let model: String = here
                    .facts
                    .model
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || " -_".contains(*c))
                    .collect();
                let banner = format!("device::ro.product.model={model};features=cmd");
                send(&out, CNXN, VERSION, LONGEST, banner.as_bytes())?;
            }
            OPEN => {
                let service = String::from_utf8_lossy(&data);
                let service = service.trim_end_matches('\0').to_string();
                let id = next;
                next += 1;
                let (ready, waits) = channel();
                let (tx, rx) = channel();
                lock(&sockets).insert(id, Socket { ready, data: tx });
                let (out, here, all) = (out.clone(), here.clone(), sockets.clone());
                let peer = Peer { out, id, theirs };
                std::thread::spawn(move || {
                    let done = run(&here, &service, &peer, &waits, rx);
                    lock(&all).remove(&id);
                    // 0: refused, as adb itself says it; else who asked waits for ever (MATE-153)
                    let refused = done.is_err_and(|e| e.kind() == io::ErrorKind::Unsupported);
                    let _ = send(&peer.out, CLSE, if refused { 0 } else { id }, theirs, b"");
                });
            }
            OKAY => {
                if let Some(k) = lock(&sockets).get(&ours) {
                    let _ = k.ready.send(());
                }
            }
            WRTE => {
                if let Some(k) = lock(&sockets).get(&ours) {
                    let _ = k.data.send(data);
                }
            }
            // both of its channels end, and with them its thread
            CLSE => drop(lock(&sockets).remove(&ours)),
            _ => {}
        }
    }
}

/// TUMR's end of one stream.
#[derive(Clone)]
struct Peer {
    out: Out,
    id: u32,
    theirs: u32,
}

impl Peer {
    fn okay(&self) -> io::Result<()> {
        send(&self.out, OKAY, self.id, self.theirs, b"")
    }

    /// adb takes the next part only when it says so.
    fn write(&self, data: &[u8], taken: &Receiver<()>) -> io::Result<()> {
        for part in data.chunks(LONGEST as usize) {
            send(&self.out, WRTE, self.id, self.theirs, part)?;
            taken.recv().map_err(io::Error::other)?;
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
enum Answer {
    /// This PC knows it.
    Text(String),
    /// The phone does it.
    Tunnel(String),
    Install(u64),
    No,
}

fn run(
    here: &Arc<Here>,
    service: &str,
    peer: &Peer,
    taken: &Receiver<()>,
    data: Receiver<Vec<u8>>,
) -> io::Result<()> {
    match answer(here, service) {
        Answer::No => Err(io::ErrorKind::Unsupported.into()),
        Answer::Text(t) => {
            peer.okay()?;
            peer.write(t.as_bytes(), taken)
        }
        Answer::Install(size) => {
            let t = here.tunnel(&format!("install:{size}"))?;
            t.set_read_timeout(Some(INSTALL))?;
            let (mut r, w) = t.split();
            peer.okay()?;
            let mut left = size;
            while left > 0 {
                let Ok(d) = data.recv() else {
                    w.close();
                    return Ok(());
                };
                left = left.saturating_sub(d.len() as u64);
                w.send(&d)?;
                peer.okay()?;
            }
            let mut said = String::new();
            r.read_to_string(&mut said)?;
            peer.write(said.as_bytes(), taken)
        }
        Answer::Tunnel(name) => {
            let (mut r, w) = here.tunnel(&name)?.split();
            peer.okay()?;
            let p = peer.clone();
            std::thread::spawn(move || {
                for d in data {
                    if w.send(&d).is_err() || p.okay().is_err() {
                        break;
                    }
                }
                w.close();
            });
            let mut b = vec![0; 32 * 1024];
            loop {
                match r.read(&mut b)? {
                    0 => return Ok(()),
                    n => peer.write(&b[..n], taken)?,
                }
            }
        }
    }
}

fn answer(here: &Arc<Here>, service: &str) -> Answer {
    let me = &here.facts.package;
    let (kind, rest) = service.split_once(':').unwrap_or((service, ""));
    match kind {
        "localabstract" if rest == format!("{me}.link") => Answer::Tunnel("link".into()),
        "reverse" => reverse(here, rest),
        // MATE-153: `adb forward`: Flutter's hot reload reaches the project's Dart service so
        "tcp" => port(service).map_or(Answer::No, |p| Answer::Tunnel(format!("connect:{p}"))),
        "exec" if rest.starts_with("cmd package") && rest.contains("install") => {
            let mut words = rest.split_whitespace().map(|w| w.trim_matches('\''));
            let size = words
                .find(|w| *w == "-S")
                .and_then(|_| words.next())
                .and_then(|n| n.parse().ok());
            size.map_or(Answer::No, Answer::Install)
        }
        "shell" | "exec" => shell(here, rest),
        _ => Answer::No,
    }
}

fn port(text: &str) -> Option<u16> {
    text.strip_prefix("tcp:")?.parse().ok().filter(|p| *p > 0)
}

fn reverse(here: &Arc<Here>, what: &str) -> Answer {
    let fail = |why: &str| Answer::Text(format!("FAIL{:04x}{why}", why.len()));
    let ask = |service: String| match here.ask(&service, Duration::from_secs(10)) {
        Ok(a) if a.starts_with("OKAY") => Answer::Text("OKAY".into()),
        Ok(a) => fail(a.trim_start_matches("FAIL")),
        Err(e) => fail(&e.to_string()),
    };
    if let Some(pair) = what.strip_prefix("forward:") {
        let pair = pair.trim_start_matches("norebind:");
        let ports = pair
            .split_once(';')
            .and_then(|(a, b)| Some((port(a)?, port(b)?)));
        let Some((phone, pc)) = ports else {
            return fail("only tcp ports");
        };
        lock(&here.reversed).insert(phone, pc);
        ask(format!("reverse:{phone}"))
    } else if let Some(p) = what.strip_prefix("killforward:") {
        match port(p).filter(|p| lock(&here.reversed).remove(p).is_some()) {
            Some(p) => ask(format!("unreverse:{p}")),
            None => fail("listener not found"),
        }
    } else if what == "killforward-all" {
        let all = std::mem::take(&mut *lock(&here.reversed));
        for p in all.into_keys() {
            let _ = here.ask(&format!("unreverse:{p}"), Duration::from_secs(10));
        }
        Answer::Text("OKAY".into())
    } else if what == "list-forward" {
        let list: String = lock(&here.reversed)
            .iter()
            .map(|(a, b)| format!("wifi tcp:{a} tcp:{b}\n"))
            .collect();
        Answer::Text(format!("{:04x}{list}", list.len()))
    } else {
        Answer::No
    }
}

fn shell(here: &Arc<Here>, cmd: &str) -> Answer {
    let f = &here.facts;
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let quick = |service: String| {
        here.ask(&service, Duration::from_secs(10))
            .unwrap_or_default()
    };
    match words.as_slice() {
        ["pm", "list", "packages", rest @ ..] if !cmd.contains([';', '|', '&']) => {
            let part = rest.iter().find(|w| !w.starts_with('-')).copied();
            let uid = rest.contains(&"-U");
            let mut out = String::new();
            for line in quick("packages".into()).lines() {
                let Some((name, id)) = line.split_once(' ') else {
                    continue;
                };
                if part.is_none_or(|p| name.contains(p)) {
                    out += &if uid {
                        format!("package:{name} uid:{id}\n")
                    } else {
                        format!("package:{name}\n")
                    };
                }
            }
            Answer::Text(out)
        }
        ["pm", "path", p] => {
            let there = quick("packages".into())
                .lines()
                .any(|l| l.split_once(' ').is_some_and(|(n, _)| n == *p));
            Answer::Text(if there {
                format!("package:/data/app/{p}/base.apk\n")
            } else {
                String::new()
            })
        }
        ["dumpsys", "package", p] if p == &f.package => Answer::Text(format!(
            "Packages:\n  Package [{p}]:\n    versionCode={} minSdk=30 targetSdk=37\n    versionName={}\n    requested permissions:\n{}",
            f.version_code,
            f.version,
            f.permissions.iter().map(|p| format!("      {p}\n")).collect::<String>()
        )),
        ["cmd", "package", "resolve-activity", ..] => {
            let last = words[words.len() - 1];
            Answer::Text(if last == f.package {
                format!("{}/{}\n", f.package, f.activity)
            } else if cmd.contains("category.HOME") || !tumr_device::app::valid_package(last) {
                String::new() // which home screen a phone has is nothing Mate can use
            } else {
                quick(format!("resolve:{last}"))
            })
        }
        ["am", "start", ..] => {
            let component = words
                .iter()
                .position(|w| *w == "-n")
                .and_then(|i| words.get(i + 1))
                .map(|c| c.trim_matches('\'').to_string())
                .unwrap_or_default();
            let mine = component.starts_with(&format!("{}/", f.package));
            let said = if mine {
                quick("front".into())
            } else {
                quick(format!("start:{component}"))
            };
            Answer::Text(if said.starts_with("OKAY") {
                format!("Starting: Intent {{ cmp={component} }}\nStatus: ok\nComplete\n")
            } else {
                "Error: Android lets an app come to the front only while it is open. Open TUMR Mate on the phone, then try again\n".into()
            })
        }
        // with its own rights Mate finds its own file, and `pm` answers an app nothing
        _ => Answer::Tunnel(format!(
            "shell:{}",
            cmd.replace(&format!("pm path {}", f.package), &format!("echo package:{}", f.apk))
        )),
    }
}
