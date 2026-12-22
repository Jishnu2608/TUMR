//! TB-25: which key signed an app: the APK on this PC, the app on the device, a debug keystore.
//!
//! Android updates an app only when the new APK has the installed one's key. TUMR's builds use
//! TUMR's own debug key, Android Studio's use another, so both tools can meet on one device.
//! Everything here only reads.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};

use sha1::Digest as _;

/// The name and the public password of every Android debug key.
pub const DEBUG_ALIAS: &str = "androiddebugkey";
pub const DEBUG_PASSWORD: &str = "android";

/// A signing certificate (X.509, DER).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cert(pub Vec<u8>);

impl Cert {
    /// The fingerprint Google's and Firebase's pages ask for: `89:32:63:…`.
    #[must_use]
    pub fn sha1(&self) -> String {
        colons(&sha1::Sha1::digest(&self.0))
    }
    #[must_use]
    pub fn sha256(&self) -> String {
        colons(&sha2::Sha256::digest(&self.0))
    }
    /// The short form `dumpsys package` prints: Java's `Arrays.hashCode` of the certificate.
    #[must_use]
    pub fn short(&self) -> u32 {
        self.0.iter().fold(1u32, |h, b| {
            // Java's bytes are signed
            h.wrapping_mul(31)
                .wrapping_add(i32::from(b.cast_signed()).cast_unsigned())
        })
    }
}

fn colons(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Who signed a file for a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signed {
    /// A key of the project's own.
    Own,
    /// A debug key: fine for testing, refused by app stores.
    Debug,
    No,
}

/// Looks into an APK or an AAB (which is signed like a JAR).
#[must_use]
pub fn signed(file: &Path) -> Signed {
    // every tool writes this name into the debug keys it makes
    let by = |cert: &[u8]| {
        if cert.windows(13).any(|w| w == b"Android Debug") {
            Signed::Debug
        } else {
            Signed::Own
        }
    };
    apk_cert(file)
        .map(|c| c.0)
        .or_else(|| jar_signature(file))
        .map_or(Signed::No, |c| by(&c))
}

fn jar_signature(file: &Path) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).ok()?).ok()?;
    let name = zip.file_names().flatten().map(String::from).find(|n| {
        n.starts_with("META-INF/") && [".RSA", ".EC", ".DSA"].iter().any(|e| n.ends_with(e))
    })?;
    let mut v = Vec::new();
    zip.by_name(&name).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

/// The certificate in a debug keystore, read with the JDK's `keytool`. `None`: no such file, or
/// not an Android debug key (another alias or password).
#[must_use]
pub fn keystore_cert(keytool: &Path, store: &Path) -> Option<Cert> {
    if !store.is_file() {
        return None;
    }
    let out = Command::new(keytool)
        .args(["-exportcert", "-alias", DEBUG_ALIAS, "-storepass"])
        .args([DEBUG_PASSWORD, "-keystore"])
        .arg(store)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    // DER: a sequence
    (out.status.success() && out.stdout.first() == Some(&0x30)).then_some(Cert(out.stdout))
}

/// The certificate that signed an APK (signature scheme v2 or v3; every debug build has v2).
#[must_use]
pub fn apk_cert(apk: &Path) -> Option<Cert> {
    let mut f = std::fs::File::open(apk).ok()?;
    let len = f.metadata().ok()?.len();
    // the end record: the last 22 bytes, or earlier when the ZIP has a comment
    let tail = len.min(22 + 65_535);
    let end = read_at(&mut f, len - tail, tail)?;
    let at = end.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let directory = u64::from(u32_at(&end, at + 16)?);
    // the signing block ends right before the central directory: size (8), magic (16)
    let foot = read_at(&mut f, directory.checked_sub(24)?, 24)?;
    if &foot[8..] != b"APK Sig Block 42" {
        return None;
    }
    let size = u64_at(&foot, 0)?;
    if size > 16 << 20 {
        return None;
    }
    let block = read_at(&mut f, directory.checked_sub(size)?, size.checked_sub(24)?)?;
    certificate(&block)
}

fn read_at(f: &mut std::fs::File, at: u64, len: u64) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut v = vec![0; usize::try_from(len).ok()?];
    f.read_exact(&mut v).ok()?;
    Some(v)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Takes one part with its length (4 bytes) in front.
fn part<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = usize::try_from(u32_at(b, 0)?).ok()?;
    let v = b.get(4..n.checked_add(4)?)?;
    *b = &b[4 + n..];
    Some(v)
}

/// The first signer's certificate in the block's pairs (length, id, value).
fn certificate(mut pairs: &[u8]) -> Option<Cert> {
    const V2: u32 = 0x7109_871a;
    const V3: u32 = 0xf053_68c0;
    while !pairs.is_empty() {
        let n = usize::try_from(u64_at(pairs, 0)?).ok()?;
        let pair = pairs.get(8..n.checked_add(8)?)?;
        pairs = &pairs[8 + n..];
        if matches!(u32_at(pair, 0)?, V2 | V3) {
            // signers → signer → signed data → digests, certificates → certificate
            let mut value = &pair[4..];
            let mut signers = part(&mut value)?;
            let mut first = part(&mut signers)?;
            let mut data = part(&mut first)?;
            part(&mut data)?;
            let mut certs = part(&mut data)?;
            return Some(Cert(part(&mut certs)?.to_vec()));
        }
    }
    None
}

/// The installed app's signer in the short form ([`Cert::short`]). `None`: not installed, or
/// the device did not say.
#[must_use]
pub fn installed_short(port: u16, serial: &str, package: &str) -> Option<u32> {
    if !crate::app::valid_package(package) {
        return None;
    }
    let out = crate::adb::shell(
        port,
        serial,
        &format!("dumpsys package {package} | grep signatures=PackageSignatures"),
    )
    .ok()?;
    parse_short(&out)
}

/// `signatures=PackageSignatures{394f95a version:2, signatures:[95ea1d77], past signatures:[]}`.
fn parse_short(dump: &str) -> Option<u32> {
    let rest = &dump[dump.find("signatures:[")? + "signatures:[".len()..];
    let hex = rest.split([']', ',']).next()?.trim();
    u32::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lp(b: &[u8]) -> Vec<u8> {
        let mut v = u32::try_from(b.len()).unwrap().to_le_bytes().to_vec();
        v.extend_from_slice(b);
        v
    }

    /// An APK's end: signing block, central directory (empty here), end record.
    fn apk(cert: &[u8]) -> Vec<u8> {
        let data = [lp(b"digests"), lp(&lp(cert)), lp(b"")].concat();
        let signer = [lp(&data), lp(b"sig"), lp(b"key")].concat();
        let value = lp(&lp(&signer));
        let mut pairs = Vec::new();
        for (id, v) in [(0x4272_6577_u32, b"pad".to_vec()), (0x7109_871a, value)] {
            pairs.extend((v.len() as u64 + 4).to_le_bytes());
            pairs.extend(id.to_le_bytes());
            pairs.extend(v);
        }
        let size = (pairs.len() as u64 + 24).to_le_bytes();
        let mut f = b"files".to_vec();
        f.extend(size);
        f.extend(&pairs);
        f.extend(size);
        f.extend(b"APK Sig Block 42");
        let directory = u32::try_from(f.len()).unwrap();
        f.extend(b"PK\x05\x06");
        f.extend([0; 12]);
        f.extend(directory.to_le_bytes());
        f.extend([0; 2]);
        f
    }

    #[test]
    fn the_signer_of_an_apk_is_read() {
        let d = std::env::temp_dir().join(format!("tumr-sign-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.apk");
        let whole = apk(b"\x30certificate");
        std::fs::write(&p, &whole).unwrap();
        assert_eq!(apk_cert(&p), Some(Cert(b"\x30certificate".to_vec())));
        // broken files give no answer, never a panic
        for cut in 0..whole.len() {
            std::fs::write(&p, &whole[cut..]).unwrap();
            let _ = apk_cert(&p);
            std::fs::write(&p, &whole[..cut]).unwrap();
            // the last two bytes are the ZIP comment's length
            assert_eq!(apk_cert(&p).is_some(), cut + 2 >= whole.len());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_short_form_is_javas() {
        // java.util.Arrays.hashCode(new byte[] {1, -1}) == (31 + 1) * 31 - 1
        assert_eq!(Cert(vec![1, 0xff]).short(), 991);
        let l = "    signatures=PackageSignatures{394f95a version:2, signatures:[95ea1d77], past signatures:[]}";
        assert_eq!(parse_short(l), Some(0x95ea_1d77));
        assert_eq!(parse_short("signatures:[]"), None);
        assert_eq!(parse_short(""), None);
    }
}
