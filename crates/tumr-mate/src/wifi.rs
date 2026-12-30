//! TMW-10, MATE-101: TUMR Mate without a cable. The other side: `link/Wifi.kt` in `apps/tumr-mate`.
//!
//! The phone calls this PC, never the other way round. A QR code tells it where the PC is, which
//! certificate the PC has, and a key that works once; from then on the phone has a secret of its
//! own, of which this PC keeps only the hash. One connection of the phone stays open; for each task
//! TUMR asks there for one more (a tunnel). [`adbd`] makes a device of adb out of that, so
//! everything TUMR does with a phone on a cable works the same way, within Mate's own rights.

mod adbd;
pub mod call;
mod tls;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Read};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use tls::Stream;

/// How long a code can be scanned.
pub const VALID: Duration = Duration::from_secs(300);
/// How long after that a phone still hears that the code has expired, instead of nothing at all.
const LATE: Duration = Duration::from_secs(600);
/// The page behind the code: it hands its own address on to Mate. What stands after `#` stays on
/// the phone.
pub const PAGE: &str = "https://www.tumr.workers.dev/pair/";
/// A code is dead after this many wrong keys.
const WRONG: u32 = 5;
const PING: Duration = Duration::from_secs(10);
const SILENT: Duration = Duration::from_secs(25);
/// The phone needs a new connection for a tunnel.
const TUNNEL: Duration = Duration::from_secs(10);
/// Connections that have not said yet who they are.
const STRANGERS: u64 = 40;
const LONGEST_LINE: u64 = 20_000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn random(n: usize) -> io::Result<String> {
    let mut b = vec![0; n];
    getrandom::fill(&mut b).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex(&b))
}

fn random_port() -> io::Result<u16> {
    let mut b = [0; 2];
    getrandom::fill(&mut b).map_err(|e| io::Error::other(e.to_string()))?;
    // below the ports Windows gives to programs that do not care which
    Ok(20_000 + u16::from_be_bytes(b) % 20_000)
}

fn hash(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// Takes the same time wherever the difference is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

/// The four digits that stand on the PC and on the phone (`Offer.digits` in Mate).
#[must_use]
pub fn digits(key: &str, pin: &str) -> String {
    let h = Sha256::digest(format!("{key} {pin}").as_bytes());
    let n = (u32::from(h[0]) << 16) | (u32::from(h[1]) << 8) | u32::from(h[2]);
    format!("{:04}", n % 10_000)
}

/// What is kept between starts of TUMR.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Saved {
    port: u16,
    certificate: String,
    key: String,
    /// The person can switch the Wi-Fi off and keep the phones.
    on: bool,
    #[serde(default)]
    phones: Vec<Phone>,
    /// MATE-167: a project opens on all of them that are here.
    #[serde(default)]
    together: bool,
}

/// A phone that was paired.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Phone {
    id: String,
    name: String,
    package: String,
    secret_sha256: String,
    /// Where adb finds it on this PC; always the same, as the device's name comes from it.
    adb_port: u16,
    /// MATE-166: what it said about itself, for the time when it is not here.
    #[serde(default)]
    model: String,
    /// The same for one device as long as it has this Mate, also after Mate was installed again;
    /// empty from a Mate before 0.1.0.
    #[serde(default)]
    device: String,
    #[serde(default)]
    form: Form,
    /// The version of its Mate; empty: not said yet.
    #[serde(default)]
    mate: String,
    /// When it was here last (Unix time); 0: not since this is noted.
    #[serde(default)]
    seen_unix: u64,
}

/// MATE-166: the shape of a device, so that its owner tells it from the others at a glance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Phone,
    Foldable,
    Tablet,
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A name as people give it: one line, at most 40 characters.
fn plain(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    name.trim().to_string()
}

/// MATE-168: what `am start` answers while Mate is behind another app: it is a person's turn.
pub const BEHIND: &str = "only while it is open";

/// A paired phone, as TUMR shows it.
#[derive(Debug, Clone, Serialize)]
pub struct PhoneView {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub model: String,
    pub form: Form,
    pub seen_unix: u64,
    /// Its name in adb. Never shown (USB-D10).
    #[serde(skip)]
    pub serial: String,
    /// The version of its Mate, as it said it last.
    pub mate: String,
    /// The device's lasting mark; empty from an older Mate.
    #[serde(skip)]
    pub device: String,
}

/// A code that can be scanned now.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub url: String,
    /// The same, for Mate itself: the button on the page opens it.
    pub link: String,
    pub digits: String,
    pub seconds: u64,
}

#[derive(Debug)]
struct Open {
    key: String,
    until: Instant,
    wrong: u32,
}

/// What this needs from TUMR.
pub trait Home: Send + Sync {
    /// Keeps `text`, readable by this user only.
    fn save(&self, text: &str) -> io::Result<()>;
    /// adb should connect to this port of this PC, if it runs.
    fn attach(&self, port: u16);
    fn detach(&self, port: u16);
    /// The networks of this PC, to say where it is ([`call`]).
    fn ways(&self) -> Vec<call::Way> {
        Vec::new()
    }
}

pub struct Wifi {
    me: Weak<Wifi>,
    home: Box<dyn Home>,
    name: String,
    saved: Mutex<Saved>,
    open: Mutex<Option<Open>>,
    /// The phone that was paired last, and how often one was: a page that shows a code waits for it.
    paired: Mutex<(u64, String)>,
    server: Mutex<Option<Arc<AtomicBool>>>,
    here: Mutex<HashMap<String, Arc<Here>>>,
    /// Per phone, and longer than its connection: after a moment without Wi-Fi the project's
    /// address works again.
    reversed: Mutex<HashMap<String, Ports>>,
    strangers: AtomicU64,
}

impl std::fmt::Debug for Wifi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wifi").finish_non_exhaustive() // it holds keys
    }
}

/// Port on the phone → port on this PC.
type Ports = Arc<Mutex<BTreeMap<u16, u16>>>;

/// A phone that is connected now.
struct Here {
    control: tls::Writer,
    facts: Facts,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, Sender<Stream>>>,
    reversed: Ports,
    gone: AtomicBool,
}

/// What Mate says about itself and the phone.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Facts {
    package: String,
    activity: String,
    apk: String,
    version: String,
    version_code: u64,
    model: String,
    device: String,
    form: Form,
    permissions: Vec<String>,
}

impl Here {
    /// Has the phone do `service`, and returns the connection for it.
    fn tunnel(&self, service: &str) -> io::Result<Stream> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        lock(&self.waiting).insert(id, tx);
        let line = format!("{}\n", json!({ "tunnel": id, "service": service }));
        let got = self
            .control
            .send(line.as_bytes())
            .and_then(|()| rx.recv_timeout(TUNNEL).map_err(io::Error::other));
        lock(&self.waiting).remove(&id);
        got
    }

    /// A service with a short answer.
    fn ask(&self, service: &str, wait: Duration) -> io::Result<String> {
        let s = self.tunnel(service)?;
        s.set_read_timeout(Some(wait))?;
        let (mut r, _w) = s.split();
        let mut out = String::new();
        r.read_to_string(&mut out)?;
        Ok(out)
    }

    fn end(&self) {
        self.gone.store(true, Ordering::SeqCst);
        self.control.close();
        lock(&self.waiting).clear();
    }
}

impl Wifi {
    /// `saved`: what [`Home::save`] got the last time. Nothing listens until a phone is paired.
    #[must_use]
    pub fn new(home: Box<dyn Home>, name: &str, saved: Option<&str>) -> Arc<Self> {
        let saved: Saved = saved
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        let listens = saved.on && !saved.phones.is_empty();
        let w = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            home,
            name: name.to_string(),
            saved: Mutex::new(saved),
            open: Mutex::default(),
            paired: Mutex::default(),
            server: Mutex::default(),
            here: Mutex::default(),
            reversed: Mutex::default(),
            strangers: AtomicU64::new(0),
        });
        if listens {
            let _ = w.listen();
        }
        w
    }

    fn save(&self) -> io::Result<()> {
        let text = serde_json::to_string_pretty(&*lock(&self.saved)).map_err(io::Error::other)?;
        self.home.save(&text)
    }

    /// Starts to listen in the local network, if it does not yet. Returns the certificate's hash.
    fn listen(&self) -> io::Result<String> {
        let mut server = lock(&self.server);
        let mut saved = lock(&self.saved).clone();
        if saved.certificate.is_empty() {
            (saved.certificate, saved.key) = tls::certificate()?;
        }
        let (config, pin) = tls::config(&saved.certificate, &saved.key)?;
        if server.is_some() {
            return Ok(pin);
        }
        let listener = match saved.port {
            0 => (0..20)
                .find_map(|_| {
                    saved.port = random_port().ok()?;
                    TcpListener::bind((Ipv4Addr::UNSPECIFIED, saved.port)).ok()
                })
                .ok_or_else(|| io::Error::other("no port is free"))?,
            p => {
                // off and on again at once: the one before may need a moment to let go of the port
                let mut tries = 0;
                loop {
                    match TcpListener::bind((Ipv4Addr::UNSPECIFIED, p)) {
                        Err(e) if e.kind() == io::ErrorKind::AddrInUse && tries < 20 => {
                            tries += 1;
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        r => break r?,
                    }
                }
            }
        };
        {
            let mut s = lock(&self.saved);
            (s.port, s.certificate, s.key) = (saved.port, saved.certificate, saved.key);
        }
        self.save()?;
        let stop = Arc::new(AtomicBool::new(false));
        *server = Some(stop.clone());
        call::keep(self.me.clone(), pin.clone(), stop.clone());
        let me = self.me.clone();
        std::thread::Builder::new()
            .name("mate-wifi".into())
            .spawn(move || {
                for s in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let (Ok(s), Some(w)) = (s, me.upgrade()) else {
                        continue;
                    };
                    if w.strangers.fetch_add(1, Ordering::SeqCst) >= STRANGERS {
                        w.strangers.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    let config = config.clone();
                    std::thread::spawn(move || w.arrived(s, config));
                }
            })?;
        Ok(pin)
    }

    /// A paired phone is not here, and may come.
    fn misses_a_phone(&self) -> bool {
        let here = lock(&self.here);
        let s = lock(&self.saved);
        s.on && s.phones.iter().any(|p| !here.contains_key(&p.id))
    }

    /// Nobody can reach this PC any more, unless a paired phone may.
    fn quiet(&self) {
        let wanted = {
            let s = lock(&self.saved);
            s.on && !s.phones.is_empty()
        } || lock(&self.open)
            .as_ref()
            .is_some_and(|o| o.until + LATE > Instant::now());
        if wanted {
            return;
        }
        if let Some(stop) = lock(&self.server).take() {
            stop.store(true, Ordering::SeqCst);
            // it waits for a connection
            let port = lock(&self.saved).port;
            let _ = TcpStream::connect_timeout(
                &(Ipv4Addr::LOCALHOST, port).into(),
                Duration::from_secs(1),
            );
        }
    }

    /// A new code; the one before it is dead. `page`: where the code leads, [`PAGE`] by itself.
    pub fn offer(&self, hosts: &[String], page: Option<&str>) -> io::Result<Offer> {
        if hosts.is_empty() {
            return Err(io::Error::other(
                "this PC is in no network a phone can reach",
            ));
        }
        let key = random(16)?;
        // first, so that a server that is about to end sees it
        *lock(&self.open) = Some(Open {
            key: key.clone(),
            until: Instant::now() + VALID,
            wrong: 0,
        });
        let pin = self.listen()?;
        let me = self.me.clone();
        std::thread::spawn(move || {
            std::thread::sleep(VALID + LATE + Duration::from_secs(1));
            if let Some(w) = me.upgrade() {
                w.quiet();
            }
        });
        let port = lock(&self.saved).port;
        let name: String = self
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let parts = format!("h={}&p={port}&k={key}&f={pin}&n={name}", hosts.join(","));
        Ok(Offer {
            url: format!("{}#{parts}", page.unwrap_or(PAGE)),
            link: format!("tumrmate://pair?{parts}"),
            digits: digits(&key, &pin),
            seconds: VALID.as_secs(),
        })
    }

    /// The code is not on the screen any more.
    pub fn withdraw(&self) {
        *lock(&self.open) = None;
        self.quiet();
    }

    #[must_use]
    pub fn phones(&self) -> Vec<PhoneView> {
        let here = lock(&self.here);
        lock(&self.saved)
            .phones
            .iter()
            .map(|p| PhoneView {
                id: p.id.clone(),
                name: p.name.clone(),
                connected: here.contains_key(&p.id),
                model: p.model.clone(),
                form: p.form,
                seen_unix: p.seen_unix,
                serial: serial(p.adb_port),
                mate: p.mate.clone(),
                device: p.device.clone(),
            })
            .collect()
    }

    /// MATE-166: the owner's order; the first one that is here gets a project. Phones that `ids`
    /// leaves out keep their order behind the others.
    pub fn arrange(&self, ids: &[String]) -> io::Result<()> {
        let place = |p: &Phone| ids.iter().position(|i| *i == p.id).unwrap_or(ids.len());
        lock(&self.saved).phones.sort_by_key(place);
        self.save()
    }

    /// Another name, for somebody with two of the same. False: there is no such phone, or no name.
    pub fn rename(&self, id: &str, name: &str) -> io::Result<bool> {
        let name = plain(name);
        {
            let mut s = lock(&self.saved);
            let Some(p) = s.phones.iter_mut().find(|p| p.id == id) else {
                return Ok(false);
            };
            if name.is_empty() {
                return Ok(false);
            }
            p.name = name;
        }
        self.save()?;
        Ok(true)
    }

    /// Notes what the phone says about itself, and that it is (or was) here.
    fn note(&self, id: &str, facts: Option<&Facts>) {
        {
            let mut s = lock(&self.saved);
            let Some(p) = s.phones.iter_mut().find(|p| p.id == id) else {
                return;
            };
            p.seen_unix = now_unix();
            if let Some(f) = facts {
                p.model = plain(&f.model);
                p.device = plain(&f.device);
                p.form = f.form;
                p.mate = plain(&f.version);
            }
        }
        let _ = self.save();
    }

    /// `on`, the seconds the code still works, and how many phones were paired since the start.
    #[must_use]
    pub fn state(&self) -> Value {
        let left = lock(&self.open)
            .as_ref()
            .map(|o| o.until.saturating_duration_since(Instant::now()).as_secs())
            .filter(|s| *s > 0);
        let (count, last) = lock(&self.paired).clone();
        json!({ "on": lock(&self.saved).on, "together": self.together(), "phones": self.phones(), "code_seconds": left,
            "paired": count, "last": last })
    }

    /// MATE-167: whether a project opens on all devices that are here, or on the first one only.
    pub fn together(&self) -> bool {
        lock(&self.saved).together
    }

    pub fn set_together(&self, together: bool) -> io::Result<()> {
        lock(&self.saved).together = together;
        self.save()
    }

    pub fn set_on(&self, on: bool) -> io::Result<()> {
        lock(&self.saved).on = on;
        self.save()?;
        if on && !lock(&self.saved).phones.is_empty() {
            self.listen()?;
        } else if !on {
            let all: Vec<_> = lock(&self.here).values().cloned().collect();
            for h in all {
                h.end();
            }
            self.quiet();
        }
        Ok(())
    }

    /// Its secret works no more. False: there is no such phone.
    pub fn forget(&self, id: &str) -> io::Result<bool> {
        let was = {
            let mut s = lock(&self.saved);
            let n = s.phones.len();
            s.phones.retain(|p| p.id != id);
            s.phones.len() != n
        };
        if was {
            self.save()?;
            if let Some(h) = lock(&self.here).remove(id) {
                // said now: without another phone nothing listens afterwards that could say it
                let _ = h.control.send(b"{\"forgotten\":true}\n");
                h.end();
            }
            self.quiet();
        }
        Ok(was)
    }

    fn arrived(self: &Arc<Self>, s: TcpStream, config: Arc<rustls::ServerConfig>) {
        let known = (|| {
            let s = Stream::accept(s, config, Duration::from_secs(15))?;
            let (r, w) = s.split();
            let mut r = BufReader::with_capacity(1, r); // what follows the line is the tunnel's
            let mut line = String::new();
            (&mut r).take(LONGEST_LINE).read_line(&mut line)?;
            let hello: Value = serde_json::from_str(&line).map_err(io::Error::other)?;
            Ok::<_, io::Error>((r.into_inner().join(w), hello))
        })();
        self.strangers.fetch_sub(1, Ordering::SeqCst);
        if let Ok((stream, hello)) = known {
            let _ = self.greet(stream, &hello);
        }
    }

    fn greet(self: &Arc<Self>, stream: Stream, hello: &Value) -> io::Result<()> {
        let text = |k: &str| hello[k].as_str().unwrap_or_default().to_string();
        if let Some(key) = hello["pair"].as_str() {
            let answer = self.pair(key, &text("name"), &text("package"), &text("device"))?;
            return stream.send_line(&answer);
        }
        let id = text("phone");
        let secret = hash(&text("secret"));
        let phone = lock(&self.saved)
            .phones
            .iter()
            .find(|p| p.id == id && same(&p.secret_sha256, &secret))
            .cloned();
        let Some(phone) = phone else {
            return stream.send_line(&json!({ "error": "unknown" }));
        };
        if hello["forget"] == true {
            self.forget(&id)?;
            return stream.send_line(&json!({ "ok": true }));
        }
        if hello["control"] == true {
            let facts = serde_json::from_value(hello["facts"].clone()).unwrap_or_default();
            self.note(&id, Some(&facts));
            self.stay(stream, &phone, facts);
            return Ok(());
        }
        let Some(here) = lock(&self.here).get(&id).cloned() else {
            return Ok(());
        };
        if let Some(t) = hello["tunnel"].as_u64() {
            if let Some(tx) = lock(&here.waiting).remove(&t) {
                stream.set_read_timeout(None)?;
                let _ = tx.send(stream);
            }
        } else if let Some(port) = hello["reverse"].as_u64() {
            // only what TUMR has opened itself, never another program of this PC
            let to = u16::try_from(port)
                .ok()
                .and_then(|p| lock(&here.reversed).get(&p).copied());
            if let Some(to) = to {
                stream.set_read_timeout(None)?;
                let near = TcpStream::connect_timeout(
                    &(Ipv4Addr::LOCALHOST, to).into(),
                    Duration::from_secs(5),
                )
                .or_else(|_| TcpStream::connect(("localhost", to)))?; // Vite listens on ::1 only
                near.set_nodelay(true)?;
                tls::join(stream, near);
            }
        }
        Ok(())
    }

    fn pair(&self, key: &str, name: &str, package: &str, device: &str) -> io::Result<Value> {
        {
            let mut open = lock(&self.open);
            let Some(o) = open.as_mut().filter(|o| o.until > Instant::now()) else {
                return Ok(json!({ "error": "expired" }));
            };
            if !same(&o.key, key) {
                o.wrong += 1;
                if o.wrong >= WRONG {
                    *open = None;
                }
                return Ok(json!({ "error": "wrong" }));
            }
            if !tumr_device::app::valid_package(package) {
                return Ok(json!({ "error": "wrong" }));
            }
            *open = None; // it works once
        }
        let secret = random(32)?;
        let name = plain(name);
        let mut phone = Phone {
            id: random(8)?,
            name: if name.is_empty() {
                "phone".into()
            } else {
                name
            },
            package: package.into(),
            secret_sha256: hash(&secret),
            adb_port: random_port()?,
            model: String::new(),
            device: plain(device),
            form: Form::Phone,
            mate: String::new(),
            seen_unix: now_unix(),
        };
        let answer = json!({ "ok": true, "name": self.name, "phone": phone.id, "secret": secret });
        {
            let mut s = lock(&self.saved);
            // the same phone again: its old secret is of no use to anybody. It keeps its place and
            // the name its owner gave it
            let same = |p: &Phone| {
                p.package == phone.package
                    && if p.device.is_empty() || phone.device.is_empty() {
                        p.name == phone.name
                    } else {
                        p.device == phone.device
                    }
            };
            let at = s.phones.iter().position(same);
            if let Some(old) = at.map(|i| s.phones.remove(i)) {
                phone.name = old.name;
                phone.form = old.form;
                phone.model = old.model;
            }
            // two of the same model have the same name
            let first = phone.name.clone();
            let mut n = 2;
            while s.phones.iter().any(|p| p.name == phone.name) {
                phone.name = format!("{first} {n}");
                n += 1;
            }
            let at = at.unwrap_or(s.phones.len());
            s.phones.insert(at, phone.clone());
            s.on = true;
        }
        self.save()?;
        let mut p = lock(&self.paired);
        *p = (p.0 + 1, phone.name);
        Ok(answer)
    }

    /// The phone's lasting connection, until it ends.
    fn stay(self: &Arc<Self>, stream: Stream, phone: &Phone, facts: Facts) {
        let _ = stream.set_read_timeout(Some(SILENT));
        let (mut r, control) = stream.split();
        let here = Arc::new(Here {
            control,
            facts: Facts {
                package: phone.package.clone(),
                ..facts
            },
            next: AtomicU64::new(1),
            waiting: Mutex::default(),
            reversed: lock(&self.reversed)
                .entry(phone.id.clone())
                .or_default()
                .clone(),
            gone: AtomicBool::new(false),
        });
        let before = {
            // TB-108: known here first, then told: a phone that has its answer can be forgotten, and
            // its next connection comes after this one. `forget` and `set_on` change what is saved
            // before they look here, so one of the two sees the other
            let mut all = lock(&self.here);
            let still = {
                let s = lock(&self.saved);
                s.on && s.phones.iter().any(|p| p.id == phone.id)
            };
            let hello = format!("{}\n", json!({ "ok": true, "name": self.name }));
            if !still || here.control.send(hello.as_bytes()).is_err() {
                here.end();
                return;
            }
            all.insert(phone.id.clone(), here.clone())
        };
        if let Some(old) = before {
            old.end();
        }
        let ports = lock(&here.reversed).clone();
        if !ports.is_empty() {
            let here = here.clone();
            std::thread::spawn(move || {
                for port in ports.into_keys() {
                    let _ = here.ask(&format!("reverse:{port}"), TUNNEL);
                }
            });
        }
        let ping = here.clone();
        std::thread::spawn(move || {
            while !ping.gone.load(Ordering::SeqCst) {
                if ping.control.send(b"\n").is_err() {
                    ping.end();
                    return;
                }
                std::thread::sleep(PING);
            }
        });
        let device = here.clone();
        let port = phone.adb_port;
        let me = self.me.clone();
        std::thread::spawn(move || {
            let _ = adbd::serve(port, &device, &|on| {
                let Some(w) = me.upgrade() else { return };
                if on {
                    w.home.attach(port);
                } else {
                    w.home.detach(port);
                }
            });
        });
        let mut b = [0; 256];
        while matches!(r.read(&mut b), Ok(n) if n > 0) {}
        here.end();
        let mut all = lock(&self.here);
        if all.get(&phone.id).is_some_and(|h| Arc::ptr_eq(h, &here)) {
            all.remove(&phone.id);
            drop(all);
            self.note(&phone.id, None);
        }
    }
}

fn serial(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

#[cfg(test)]
mod tests;
