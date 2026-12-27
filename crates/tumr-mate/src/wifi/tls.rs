//! TLS over a blocking socket that two threads use, one for each direction.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::lock;

/// A new certificate and its key (PEM). Its name says nothing: the phone knows it by its hash.
pub fn certificate() -> io::Result<(String, String)> {
    let c = rcgen::generate_simple_self_signed(["tumr".to_string()]).map_err(io::Error::other)?;
    Ok((c.cert.pem(), c.signing_key.serialize_pem()))
}

/// The server's settings, and the certificate's SHA-256.
pub fn config(certificate: &str, key: &str) -> io::Result<(Arc<ServerConfig>, String)> {
    let cert = CertificateDer::from_pem_slice(certificate.as_bytes()).map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(io::Error::other)?;
    let pin = super::hex(&Sha256::digest(&cert));
    #[allow(deprecated)] // no key exchange against quantum computers; Android has none either here
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(io::Error::other)?;
    // nobody resumes a connection; and a phone that hangs up before it has read a ticket would make
    // its network code drop what it had just sent
    config.send_tls13_tickets = 0;
    Ok((Arc::new(config), pin))
}

struct Inner {
    tls: Mutex<ServerConnection>,
    socket: TcpStream,
    /// What TLS has made ready goes out in the same order.
    out: Mutex<()>,
}

impl Inner {
    /// Sends what TLS wants to send, after `fill`.
    fn flush(&self, fill: impl FnOnce(&mut ServerConnection) -> io::Result<()>) -> io::Result<()> {
        let _turn = lock(&self.out);
        let mut bytes = Vec::new();
        {
            let mut tls = lock(&self.tls);
            fill(&mut tls)?;
            while tls.wants_write() {
                tls.write_tls(&mut bytes)?;
            }
        }
        (&self.socket).write_all(&bytes)
    }
}

pub struct Stream(Reader, Writer);

pub struct Reader {
    inner: Arc<Inner>,
    raw: Vec<u8>,
    at: usize,
    end: usize,
}

#[derive(Clone)]
pub struct Writer(Arc<Inner>);

impl Stream {
    pub fn accept(
        mut socket: TcpStream,
        config: Arc<ServerConfig>,
        within: Duration,
    ) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(within))?;
        socket.set_write_timeout(Some(within))?;
        let mut tls = ServerConnection::new(config).map_err(io::Error::other)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut socket)?;
        }
        let inner = Arc::new(Inner {
            tls: Mutex::new(tls),
            socket,
            out: Mutex::new(()),
        });
        let reader = Reader {
            inner: inner.clone(),
            raw: vec![0; 16 * 1024],
            at: 0,
            end: 0,
        };
        Ok(Self(reader, Writer(inner)))
    }

    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.1 .0.socket.set_read_timeout(t)
    }

    pub fn send_line(&self, v: &Value) -> io::Result<()> {
        self.1.send(format!("{v}\n").as_bytes())
    }

    pub fn split(self) -> (Reader, Writer) {
        (self.0, self.1)
    }
}

impl Reader {
    pub fn join(self, w: Writer) -> Stream {
        Stream(self, w)
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            {
                let mut tls = lock(&self.inner.tls);
                match tls.reader().read(buf) {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    // the phone was switched off, or its Wi-Fi: no more comes
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
                    done => return done,
                }
                if self.at < self.end {
                    let mut left = &self.raw[self.at..self.end];
                    let n = tls.read_tls(&mut left)?;
                    self.at += n;
                    tls.process_new_packets().map_err(io::Error::other)?;
                    if !tls.wants_write() {
                        continue;
                    }
                }
            }
            if self.at < self.end || lock(&self.inner.tls).wants_write() {
                self.inner.flush(|_| Ok(()))?;
                continue;
            }
            self.at = 0;
            self.end = (&self.inner.socket).read(&mut self.raw)?;
            if self.end == 0 {
                return Ok(0);
            }
        }
    }
}

impl Writer {
    pub fn send(&self, bytes: &[u8]) -> io::Result<()> {
        for part in bytes.chunks(16 * 1024) {
            self.0.flush(|tls| tls.writer().write_all(part))?;
        }
        Ok(())
    }

    /// Nothing more comes from here; the other direction stays open.
    pub fn finish(&self) {
        let _ = self.0.flush(|tls| {
            tls.send_close_notify();
            Ok(())
        });
        let _ = self.0.socket.shutdown(Shutdown::Write);
    }

    pub fn close(&self) {
        self.finish();
        let _ = self.0.socket.shutdown(Shutdown::Both);
    }
}

/// Carries bytes both ways until both are done.
pub fn join(far: Stream, near: TcpStream) {
    let (mut r, w) = far.split();
    let Ok(mut near_in) = near.try_clone() else {
        return w.close();
    };
    let up = std::thread::spawn(move || {
        let mut near = near;
        let _ = io::copy(&mut r, &mut near);
        let _ = near.shutdown(Shutdown::Write);
    });
    let mut b = vec![0; 32 * 1024];
    while let Ok(n) = near_in.read(&mut b) {
        if n == 0 || w.send(&b[..n]).is_err() {
            break;
        }
    }
    w.finish();
    let _ = up.join();
}
