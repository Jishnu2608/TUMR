//! A phone made of a TLS client that knows the PC by its certificate's hash, as Mate does, and an
//! adb server made of a socket.

#![allow(clippy::many_single_char_names, clippy::too_many_lines)] // one phone from its code to a page
#![allow(deprecated)] // ring alone, as in `tls.rs`

use std::io::Write;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};

use super::*;

#[derive(Default, Clone)]
struct Kept(Arc<Mutex<(String, Vec<u16>)>>);

impl Home for Kept {
    fn save(&self, text: &str) -> io::Result<()> {
        lock(&self.0).0 = text.into();
        Ok(())
    }
    fn attach(&self, port: u16) {
        lock(&self.0).1.push(port);
    }
    fn detach(&self, _: u16) {}
}

#[derive(Debug)]
struct Pin(String);

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if hex(&Sha256::digest(cert)) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("another PC".into()))
        }
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        unreachable!("TLS 1.3 only")
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let all = rustls::crypto::ring::default_provider().signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(m, c, d, &all)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

type Tls = BufReader<StreamOwned<ClientConnection, TcpStream>>;

struct Code {
    port: u16,
    key: String,
    pin: String,
}

impl Code {
    fn of(o: &Offer) -> Self {
        let part = |k: &str| {
            let all = o.link.split_once('?').unwrap().1;
            let found = all.split('&').find_map(|p| p.strip_prefix(k));
            found.unwrap().to_string()
        };
        assert!(o.url.starts_with(&format!("{PAGE}#h=192.0.2.7&p=")));
        Self {
            port: part("p=").parse().unwrap(),
            key: part("k="),
            pin: part("f="),
        }
    }

    fn dial(&self, hello: &Value) -> io::Result<Tls> {
        let config =
            ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(Pin(self.pin.clone())))
                .with_no_client_auth();
        let c = ClientConnection::new(Arc::new(config), "tumr".try_into().unwrap()).unwrap();
        let s = TcpStream::connect(("127.0.0.1", self.port))?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut s = StreamOwned::new(c, s);
        s.write_all(format!("{hello}\n").as_bytes())?;
        Ok(BufReader::new(s))
    }

    fn ask(&self, hello: &Value) -> Value {
        serde_json::from_str(&line(&mut self.dial(hello).unwrap())).unwrap()
    }

    fn pair(&self, key: &str) -> Value {
        self.ask(&json!({ "pair": key, "name": "A phone", "package": "com.tumr.mate" }))
    }
}

fn line(s: &mut impl BufRead) -> String {
    let mut l = String::new();
    s.read_line(&mut l).unwrap();
    l
}

fn pc() -> (Arc<Wifi>, Kept) {
    let kept = Kept::default();
    (Wifi::new(Box::new(kept.clone()), "PC of A & B", None), kept)
}

const HOST: &str = "192.0.2.7";

#[test]
fn the_digits_are_those_of_the_phone() {
    // the same pair in `OfferTest.kt`
    assert_eq!(digits(&"0a".repeat(16), &"5f".repeat(32)), "9470");
}

#[test]
fn a_code_works_once_and_dies_after_wrong_keys() {
    let (w, kept) = pc();
    assert!(w.offer(&[], None).is_err());
    let o = w.offer(&[HOST.into()], None).unwrap();
    assert!(o.link.ends_with("&n=PC-of-A---B"), "{}", o.link);
    let c = Code::of(&o);
    assert_eq!(o.digits, digits(&c.key, &c.pin));
    assert_eq!(c.pair("00")["error"], "wrong");
    let ok = c.pair(&c.key);
    assert_eq!(ok["name"], "PC of A & B");
    assert_eq!(c.pair(&c.key)["error"], "expired");
    let secret = ok["secret"].as_str().unwrap();
    assert!(
        !lock(&kept.0).0.contains(secret),
        "the PC keeps only its hash"
    );
    assert_eq!(w.state()["paired"], 1);

    let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
    for _ in 0..WRONG {
        assert_eq!(c.pair("00")["error"], "wrong");
    }
    assert_eq!(c.pair(&c.key)["error"], "expired");
    // a phone that knows another certificate says nothing to this PC
    let other = Code {
        pin: "00".repeat(32),
        ..c
    };
    assert!(other.dial(&json!({})).is_err());
}

#[test]
fn nothing_listens_without_a_phone_or_a_code() {
    let (w, kept) = pc();
    let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
    w.withdraw();
    assert!(lock(&w.server).is_none());
    std::thread::sleep(Duration::from_millis(200));
    assert!(TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, c.port).into(),
        Duration::from_millis(300)
    )
    .is_err());
    // the next start of TUMR has the same certificate, so a phone finds its PC again
    let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
    let me = c.pair(&c.key);
    w.withdraw();
    assert!(lock(&w.server).is_some(), "a paired phone may call");
    w.set_on(false).unwrap();
    assert!(lock(&w.server).is_none());
    std::thread::sleep(Duration::from_millis(200));
    w.set_on(true).unwrap();
    let who = json!({ "phone": me["phone"], "secret": me["secret"], "control": true });
    assert_eq!(c.ask(&who)["ok"], true);
    let wrong = json!({ "phone": me["phone"], "secret": "no", "control": true });
    assert_eq!(c.ask(&wrong)["error"], "unknown");
    let mut stays = c.dial(&who).unwrap();
    assert!(line(&mut stays).contains("\"ok\""));
    assert!(w.forget(me["phone"].as_str().unwrap()).unwrap());
    let said = std::iter::repeat_with(|| line(&mut stays)).find(|l| l != "\n");
    assert_eq!(said.unwrap(), "{\"forgotten\":true}\n");
    assert!(lock(&w.server).is_none());
    assert!(!lock(&kept.0).0.contains("A phone"));
}

/// TB-108: a phone is known here before it has its answer.
#[test]
fn a_phone_forgotten_at_once_hears_it_and_a_quick_second_call_stays() {
    let (w, _kept) = pc();
    for _ in 0..15 {
        let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
        let me = c.pair(&c.key);
        let who = json!({ "phone": me["phone"], "secret": me["secret"], "control": true });
        assert_eq!(c.ask(&who)["ok"], true);
        let mut stays = c.dial(&who).unwrap();
        assert!(line(&mut stays).contains("\"ok\""));
        assert!(w.phones()[0].connected);
        assert!(w.forget(me["phone"].as_str().unwrap()).unwrap());
        let said = std::iter::repeat_with(|| line(&mut stays)).find(|l| l != "\n");
        assert_eq!(said.unwrap(), "{\"forgotten\":true}\n");
    }
}

#[test]
fn a_late_phone_hears_that_the_code_has_expired() {
    let (w, _kept) = pc();
    let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
    let late = |by| lock(&w.open).as_mut().unwrap().until = Instant::now().checked_sub(by).unwrap();
    late(Duration::from_secs(1));
    w.quiet();
    assert_eq!(c.pair(&c.key)["error"], "expired");
    late(LATE);
    w.quiet();
    assert!(lock(&w.server).is_none(), "then nothing listens");
}

fn packet(s: &mut TcpStream, what: u32, a: u32, b: u32, data: &[u8]) {
    for v in [
        what,
        a,
        b,
        u32::try_from(data.len()).unwrap(),
        0,
        what ^ u32::MAX,
    ] {
        s.write_all(&v.to_le_bytes()).unwrap();
    }
    s.write_all(data).unwrap();
}

fn next(s: &mut TcpStream) -> (u32, u32, String) {
    next_for(s, None)
}

/// The next packet for this stream; adb drops what still comes for one that is over.
fn next_for(s: &mut TcpStream, mine: Option<u32>) -> (u32, u32, String) {
    let mut h = [0; 24];
    s.read_exact(&mut h).unwrap();
    let word = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
    let mut data = vec![0; word(12) as usize];
    s.read_exact(&mut data).unwrap();
    if mine.is_some_and(|m| m != word(8)) {
        return next_for(s, mine);
    }
    (
        word(0),
        word(4),
        String::from_utf8_lossy(&data).into_owned(),
    )
}

const CNXN: u32 = 0x4e58_4e43;
const OPEN: u32 = 0x4e45_504f;
const OKAY: u32 = 0x5941_4b4f;
const WRTE: u32 = 0x4554_5257;

#[test]
fn adb_sees_a_device_and_the_phone_does_the_work() {
    let (w, kept) = pc();
    let c = Arc::new(Code::of(&w.offer(&[HOST.into()], None).unwrap()));
    let me = c.pair(&c.key);
    let hello = |k: &str, v: Value| {
        let mut o = json!({ "phone": me["phone"], "secret": me["secret"] });
        o[k] = v;
        o
    };
    let mut control = {
        let mut o = hello("control", true.into());
        o["facts"] = json!({ "apk": "/a/base.apk", "version": "0.1.0", "version_code": 7, "model": "Pixel;9" });
        c.dial(&o).unwrap()
    };
    assert_eq!(
        serde_json::from_str::<Value>(&line(&mut control)).unwrap()["ok"],
        true
    );
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (list, c2, tunnel) = (asked.clone(), c.clone(), hello("tunnel", 0.into()));
    std::thread::spawn(move || loop {
        let l = line(&mut control);
        if l.trim().is_empty() {
            continue;
        }
        let o: Value = serde_json::from_str(&l).unwrap();
        let service = o["service"].as_str().unwrap().to_string();
        lock(&list).push(service.clone());
        let mut t = tunnel.clone();
        t["tunnel"] = o["tunnel"].clone();
        let mut t = c2.dial(&t).unwrap();
        std::thread::spawn(move || {
            let answer = if service == "link" || service == "connect:42101" {
                line(&mut t).to_uppercase()
            } else if service == "packages" {
                "com.tumr.mate 10123\ncom.x 10124\n".into()
            } else {
                "OKAY".into()
            };
            t.get_mut().write_all(answer.as_bytes()).unwrap();
            t.get_mut().conn.send_close_notify();
            let _ = t.get_mut().flush();
        });
    });
    let until = Instant::now() + Duration::from_secs(5);
    let port = loop {
        if let Some(p) = lock(&kept.0).1.first() {
            break *p;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(w.phones()[0].serial, format!("127.0.0.1:{port}"));
    assert!(w.phones()[0].connected);
    let mut adb = TcpStream::connect(("127.0.0.1", port)).unwrap();
    adb.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    packet(
        &mut adb,
        CNXN,
        0x0100_0001,
        1 << 20,
        b"host::features=cmd\0",
    );
    let (what, _, banner) = next(&mut adb);
    assert_eq!(
        (what, banner.as_str()),
        (CNXN, "device::ro.product.model=Pixel9;features=cmd")
    );
    let mut mine = 8;
    let mut ask = |service: &str, send: &str| -> Option<String> {
        mine += 1;
        packet(&mut adb, OPEN, mine, 0, format!("{service}\0").as_bytes());
        let (what, id, _) = next_for(&mut adb, Some(mine));
        if what != OKAY {
            return None;
        }
        if !send.is_empty() {
            packet(&mut adb, WRTE, mine, id, send.as_bytes());
        }
        let mut out = String::new();
        loop {
            match next_for(&mut adb, Some(mine)) {
                (WRTE, _, d) => {
                    out += &d;
                    packet(&mut adb, OKAY, mine, id, b"");
                }
                (OKAY, ..) => {}
                _ => return Some(out),
            }
        }
    };
    assert_eq!(
        ask("localabstract:com.tumr.mate.link", "hello\n").unwrap(),
        "HELLO\n"
    );
    assert_eq!(
        ask("tcp:42101", "get\n").unwrap(),
        "GET\n",
        "MATE-153: a port of the phone"
    );
    assert_eq!(ask("tcp:0", ""), None);
    assert_eq!(ask("localabstract:other", ""), None);
    assert_eq!(ask("sync:", ""), None);
    assert_eq!(
        ask("shell:pm list packages com.tumr.mate", "").unwrap(),
        "package:com.tumr.mate\n"
    );
    assert_eq!(
        ask("shell:pm list packages -U com.x", "").unwrap(),
        "package:com.x uid:10124\n"
    );
    let info = ask("shell:dumpsys package com.tumr.mate", "").unwrap();
    let info = tumr_device::app::parse_package_info(&info, "com.tumr.mate").unwrap();
    assert_eq!(
        (info.version_code, info.version_name.as_deref()),
        (Some(7), Some("0.1.0"))
    );
    assert!(
        ask("shell:am start -S -n com.tumr.mate/com.tumr.mate.X", "")
            .unwrap()
            .contains("Status: ok")
    );
    ask("shell:unzip -p \"$(pm path com.tumr.mate | x)\" y", "").unwrap();
    // a project's address: only the ports TUMR opened
    let near = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let to = near.local_addr().unwrap().port();
    assert_eq!(
        ask(&format!("reverse:forward:tcp:8081;tcp:{to}"), "").unwrap(),
        "OKAY"
    );
    assert!(ask("reverse:killforward:tcp:9", "")
        .unwrap()
        .starts_with("FAIL"));
    let mut page = c.dial(&hello("reverse", 8081.into())).unwrap();
    page.get_mut().write_all(b"GET\n").unwrap();
    let (mut s, _) = near.accept().unwrap();
    assert_eq!(line(&mut BufReader::new(s.try_clone().unwrap())), "GET\n");
    s.write_all(b"page\n").unwrap();
    assert_eq!(line(&mut page), "page\n");
    let mut none = c.dial(&hello("reverse", 5137.into())).unwrap();
    let mut l = String::new();
    assert!(!matches!(none.read_line(&mut l), Ok(n) if n > 0), "{l}");
    let asked = lock(&asked).clone();
    assert!(asked.contains(&"reverse:8081".to_string()));
    assert!(
        asked
            .iter()
            .any(|s| s == "shell:unzip -p \"$(echo package:/a/base.apk | x)\" y"),
        "{asked:?}"
    );
}

/// MATE-166: a phone, a foldable and a tablet with one name: all three stay, and so do their order,
/// their shapes and the names their owner gives them.
#[test]
fn the_owners_order_and_names_are_kept() {
    let (w, kept) = pc();
    let pair = |form: &str| {
        let c = Code::of(&w.offer(&[HOST.into()], None).unwrap());
        let me = c.ask(
            &json!({ "pair": c.key, "name": "A phone", "package": "com.tumr.mate",
            "device": format!("mark-{form}") }),
        );
        (c, me)
    };
    let mut ids = Vec::new();
    for form in ["phone", "foldable", "tablet"] {
        let (c, me) = pair(form);
        let who = json!({ "phone": me["phone"], "secret": me["secret"], "control": true,
            "facts": { "model": "M1", "form": form, "device": format!("mark-{form}") } });
        let mut stays = c.dial(&who).unwrap();
        assert!(line(&mut stays).contains("\"ok\""));
        ids.push(me["phone"].as_str().unwrap().to_string());
    }
    // the tablet first; what is not named keeps its order behind it
    w.arrange(&ids[2..]).unwrap();
    assert!(w.rename(&ids[1], "My fold\n").unwrap());
    assert!(!w.rename(&ids[1], "  ").unwrap(), "a device needs a name");
    assert!(!w.rename("nobody", "x").unwrap());
    // MATE-167: one at a time until the owner wants all of them
    assert!(!w.together());
    w.set_together(true).unwrap();
    let text = kept.0.lock().unwrap().0.clone();
    let again = Wifi::new(Box::new(Kept::default()), "PC", Some(&text));
    assert!(again.together() && again.state()["together"] == true);
    let again = again.phones();
    let seen: Vec<_> = again.iter().map(|p| (p.name.as_str(), p.form)).collect();
    let wanted = [
        ("A phone 3", Form::Tablet),
        ("A phone", Form::Phone),
        ("My fold", Form::Foldable),
    ];
    assert_eq!(seen, wanted);
    assert!(again.iter().all(|p| p.model == "M1" && p.seen_unix > 0));
    // the fold is paired once more: its old place, and the name it was given
    let (_, me) = pair("foldable");
    let now = w.phones();
    assert_eq!(now.len(), 3);
    assert_eq!(now[2].name, "My fold");
    assert_eq!(now[2].id, me["phone"].as_str().unwrap());
}
