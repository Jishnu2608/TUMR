//! DEC-011: the Knowledge Pack's release key on disk, encrypted with the owner's passphrase
//! (Argon2id, then AES-256-GCM). The file alone signs nothing, so a copy of it can be a backup.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Shortest passphrase accepted for a new key.
pub const MIN_PASSPHRASE: usize = 14;

const FORMAT: &str = "tumr-locked-key-1";
/// Argon2id: 256 MiB, 4 passes. Fixed by the format name, so a changed file cannot weaken them.
const MEMORY_KIB: u32 = 256 * 1024;
const PASSES: u32 = 4;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    /// The public key it belongs to (base64), so a key can be recognised without the passphrase.
    public: String,
    salt: String,
    nonce: String,
    key: String,
}

fn cipher(passphrase: &str, salt: &[u8]) -> Result<Aes256Gcm, String> {
    let params = argon2::Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| e.to_string())?;
    Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| e.to_string())
}

/// Encrypts a base64 secret seed; returns the file's text.
///
/// # Errors
/// The passphrase is too short, or Windows gives no random numbers.
pub fn lock(secret_b64: &str, public_b64: &str, passphrase: &str) -> Result<String, String> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(format!(
            "the passphrase needs at least {MIN_PASSPHRASE} characters"
        ));
    }
    let (mut salt, mut nonce) = ([0u8; 16], [0u8; 12]);
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let public = public_b64.trim();
    let sealed = cipher(passphrase, &salt)?
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: secret_b64.trim().as_bytes(),
                aad: public.as_bytes(),
            },
        )
        .map_err(|_| "encryption failed".to_string())?;
    let file = File {
        format: FORMAT.into(),
        public: public.into(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        key: B64.encode(sealed),
    };
    serde_json::to_string_pretty(&file)
        .map(|t| t + "\n")
        .map_err(|e| e.to_string())
}

/// Whether a key file's text is an encrypted key (else it is a plain development key).
#[must_use]
pub fn is_locked(text: &str) -> bool {
    text.trim_start().starts_with('{')
}

/// Decrypts a key file; returns the base64 secret seed.
///
/// # Errors
/// Not such a file, or the passphrase is wrong.
pub fn unlock(text: &str, passphrase: &str) -> Result<Zeroizing<String>, String> {
    let f: File = serde_json::from_str(text).map_err(|e| format!("not a key file: {e}"))?;
    if f.format != FORMAT {
        return Err(format!("unknown key format '{}'", f.format));
    }
    let bytes = |s: &str| B64.decode(s).map_err(|e| format!("not a key file: {e}"));
    let nonce = bytes(&f.nonce)?;
    if nonce.len() != 12 {
        return Err("not a key file: wrong nonce".into());
    }
    let plain = cipher(passphrase, &bytes(&f.salt)?)?
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &bytes(&f.key)?,
                aad: f.public.as_bytes(),
            },
        )
        .map_err(|_| "wrong passphrase, or the key file is damaged".to_string())?;
    let plain = Zeroizing::new(plain);
    let secret = std::str::from_utf8(&plain).map_err(|e| e.to_string())?;
    Ok(Zeroizing::new(secret.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_key_opens_only_with_its_passphrase() {
        let (secret, public) = crate::pack::generate_keypair().unwrap();
        assert!(lock(&secret, &public, "too short").is_err());
        let text = lock(&secret, &public, "correct horse battery").unwrap();
        assert!(is_locked(&text) && !is_locked(&secret));
        assert!(!text.contains(&secret));
        let open = unlock(&text, "correct horse battery").unwrap();
        assert_eq!(open.as_str(), secret);
        assert!(unlock(&text, "correct horse batterx")
            .unwrap_err()
            .contains("wrong passphrase"));
        // the public key in the file cannot be swapped for another one
        let (_, other) = crate::pack::generate_keypair().unwrap();
        let swapped = text.replace(&public, &other);
        assert!(unlock(&swapped, "correct horse battery").is_err());
        // and it signs what the public key verifies
        let sig = crate::pack::sign(b"pack", &open).unwrap();
        assert!(crate::pack::verify_with(b"pack", &sig, &public).is_ok());
        assert!(crate::pack::verify_with(b"pack", &sig, &other).is_err());
    }
}
