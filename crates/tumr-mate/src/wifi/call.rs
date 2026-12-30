//! MATE-158: "I am here". A paired phone knows this PC by the addresses it had when it was paired.
//! In another Wi-Fi, on the phone's own hotspot or over USB tethering it has a new one, so while a
//! paired phone is missing this PC says where it is: one small datagram into each of its networks,
//! every few seconds. The phone takes its sender's address and calls there, and still accepts only
//! the PC whose certificate it knows. The message names nobody: only who knows that certificate
//! can tell whose it is, and it looks different each time.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{hex, lock, random, Wifi};

/// Where Mate listens on the phone (`Wifi.kt`).
pub const PORT: u16 = 27_183;
const EVERY: Duration = Duration::from_secs(3);

/// Out of which of this PC's addresses, and where to.
pub type Way = (Ipv4Addr, SocketAddrV4);

pub(super) fn message(pin: &str, port: u16, once: &str) -> String {
    let proof = Sha256::digest(format!("tumr-here {pin} {port} {once}").as_bytes());
    format!("TUMR1 {port} {once} {}", &hex(&proof)[..32])
}

/// Until `stop`: that is as long as this PC listens for phones.
pub(super) fn keep(wifi: Weak<Wifi>, pin: String, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new()
        .name("mate-call".into())
        .spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let Some(w) = wifi.upgrade() else { return };
                if w.misses_a_phone() {
                    let port = lock(&w.saved).port;
                    if let Ok(once) = random(8) {
                        let text = message(&pin, port, &once);
                        for (from, to) in w.home.ways() {
                            say(from, to, &text);
                        }
                    }
                }
                drop(w);
                std::thread::sleep(EVERY);
            }
        });
}

/// A network that does not take it is no reason to stop: the next one may.
fn say(from: Ipv4Addr, to: SocketAddrV4, text: &str) {
    if let Ok(s) = UdpSocket::bind((from, 0)) {
        let _ = s.set_broadcast(true);
        let _ = s.send_to(text.as_bytes(), to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_is_the_one_mate_checks() {
        // the same line stands in `HereTest.kt`
        assert_eq!(
            message(&"ab".repeat(32), 23_973, "0011223344556677"),
            include_str!("here.txt").trim()
        );
        assert_ne!(
            message("a", 1, "x")[8..],
            message("a", 1, "y")[8..],
            "not the same twice"
        );
    }
}
