//! `kp` — Knowledge Pack maintenance tool (maintainers only).
//!
//! ```text
//! kp keygen <secret-key-file> <public-key-file>   create a signing key pair
//! kp release-key <secret> <public> <pack.json>     the owner's release key: encrypted, then sign
//! kp check-key <secret> <public>                   try a key file (a restored backup)
//! kp sign <pack.json> <secret-key-file>            write <pack.json>.sig
//! kp verify <pack.json>                            check signature + validation
//! kp verify <pack.json> <public-key-file>          check that exactly this key signed it
//! ```
//! An encrypted key asks for its passphrase at the terminal only, never from a pipe (DEC-011).
//! The secret key file is written with owner-only permissions and must never be committed.

use std::path::Path;
use std::process::ExitCode;

use zeroize::Zeroizing;

use tumr_resolver::locked_key;
use tumr_resolver::pack::{generate_keypair, sign, verify_with, Pack};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["keygen", secret, public] => keygen(Path::new(secret), Path::new(public)),
        ["sign", pack, secret] => sign_pack(Path::new(pack), Path::new(secret)),
        ["release-key", secret, public, pack] => {
            release_key(Path::new(secret), Path::new(public), Path::new(pack))
        }
        ["check-key", secret, public] => check_key(Path::new(secret), Path::new(public)),
        ["verify", pack] => verify(Path::new(pack)),
        ["verify", pack, public] => verify_one(Path::new(pack), Path::new(public)),
        _ => Err("usage: kp keygen <secret> <public> | kp release-key <secret> <public> <pack.json> | kp check-key <secret> <public> | kp sign <pack.json> <secret> | kp verify <pack.json> [<public>]".into()),
    };
    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("kp: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(secret: &Path, public: &Path) -> Result<String, String> {
    if secret.exists() {
        return Err(format!(
            "{} already exists; refusing to overwrite a signing key",
            secret.display()
        ));
    }
    let (s, p) = generate_keypair().map_err(|e| e.to_string())?;
    if let Some(dir) = secret.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    tumr_platform_write(secret, s.as_bytes())?;
    #[cfg(not(windows))]
    std::fs::write(secret, s.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::write(public, format!("{p}\n")).map_err(|e| e.to_string())?;
    Ok(format!(
        "secret key: {} (owner-only)\npublic key: {} ({p})",
        secret.display(),
        public.display()
    ))
}

#[cfg(windows)]
fn tumr_platform_write(path: &Path, data: &[u8]) -> Result<(), String> {
    tumr_platform::secure_file::write_private(path, data).map_err(|e| e.to_string())
}

fn ask(prompt: &str) -> Result<Zeroizing<String>, String> {
    tumr_platform::console::read_hidden(prompt)
        .map(Zeroizing::new)
        .map_err(|e| e.to_string())
}

/// The secret seed of a key file; an encrypted one asks its owner for the passphrase.
fn read_secret(secret: &Path) -> Result<Zeroizing<String>, String> {
    let text = std::fs::read_to_string(secret).map_err(|e| format!("{}: {e}", secret.display()))?;
    if locked_key::is_locked(&text) {
        locked_key::unlock(&text, &ask("Passphrase of the release key: ")?)
    } else {
        Ok(Zeroizing::new(text))
    }
}

/// DEC-011: makes the release key, encrypted with a passphrase only the owner types, and signs
/// the pack with it.
fn release_key(secret: &Path, public: &Path, pack: &Path) -> Result<String, String> {
    for f in [secret, public] {
        if f.exists() {
            return Err(format!(
                "{} already exists; refusing to overwrite a key",
                f.display()
            ));
        }
    }
    let first = ask(&format!(
        "New passphrase, at least {} characters (nothing shows while you type): ",
        locked_key::MIN_PASSPHRASE
    ))?;
    if first != ask("The same passphrase again: ")? {
        return Err("the two passphrases differ; nothing was written".into());
    }
    let (seed, public_b64) = generate_keypair().map_err(|e| e.to_string())?;
    let seed = Zeroizing::new(seed);
    let text = locked_key::lock(&seed, &public_b64, &first)?;
    // opens again before anything depends on it
    if *locked_key::unlock(&text, &first)? != *seed {
        return Err("the new key could not be read back; nothing was written".into());
    }
    if let Some(dir) = secret.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    tumr_platform::secure_file::write_private(secret, text.as_bytes())
        .map_err(|e| e.to_string())?;
    std::fs::write(public, format!("{public_b64}\n")).map_err(|e| e.to_string())?;
    let signed = sign_with(pack, &seed)?;
    Ok(format!(
        "{signed}\n\nRelease key: {}\nBackup, do it now: store the passphrase AND the whole content of that file in your password manager.\nWithout both, the key cannot be recovered.",
        secret.display()
    ))
}

/// Shows that a key file (for example a restored backup) and the passphrase belong together.
fn check_key(secret: &Path, public: &Path) -> Result<String, String> {
    let key = read_secret(secret)?;
    let public = std::fs::read_to_string(public).map_err(|e| e.to_string())?;
    let sig = sign(b"check", &key)?;
    verify_with(b"check", &sig, &public).map_err(|_| "this is another key".to_string())?;
    Ok(format!(
        "OK: {} is the key to {}",
        secret.display(),
        public.trim()
    ))
}

fn sign_pack(pack: &Path, secret: &Path) -> Result<String, String> {
    sign_with(pack, &read_secret(secret)?)
}

fn sign_with(pack: &Path, key: &str) -> Result<String, String> {
    let data = std::fs::read(pack).map_err(|e| format!("{}: {e}", pack.display()))?;
    // Never sign an invalid pack.
    let parsed: Pack =
        serde_json::from_slice(&data).map_err(|e| format!("pack is not valid: {e}"))?;
    let errors = parsed.validate();
    if !errors.is_empty() {
        return Err(format!("pack has errors:\n  {}", errors.join("\n  ")));
    }
    let sig = sign(&data, key)?;
    let sig_path = format!("{}.sig", pack.display());
    std::fs::write(&sig_path, format!("{sig}\n")).map_err(|e| e.to_string())?;
    Ok(format!(
        "signed {} (pack_version {}) -> {sig_path}",
        pack.display(),
        parsed.pack_version
    ))
}

fn verify(pack: &Path) -> Result<String, String> {
    let json = std::fs::read_to_string(pack).map_err(|e| format!("{}: {e}", pack.display()))?;
    let sig = std::fs::read_to_string(format!("{}.sig", pack.display()))
        .map_err(|e| format!("signature: {e}"))?;
    let p = Pack::load_verified(&json, &sig).map_err(|e| e.to_string())?;
    Ok(format!(
        "OK: pack_version {}, {} AGP rules, {} Gradle/Java rules, {} sources",
        p.pack_version,
        p.agp.len(),
        p.gradle_java.len(),
        p.sources.len()
    ))
}

/// Whether exactly this key signed the pack (the release build asks for the release key).
fn verify_one(pack: &Path, public: &Path) -> Result<String, String> {
    let data = std::fs::read(pack).map_err(|e| format!("{}: {e}", pack.display()))?;
    let sig = std::fs::read_to_string(format!("{}.sig", pack.display()))
        .map_err(|e| format!("signature: {e}"))?;
    let key = std::fs::read_to_string(public).map_err(|e| format!("{}: {e}", public.display()))?;
    verify_with(&data, &sig, &key)
        .map_err(|_| format!("{} is not signed with {}", pack.display(), public.display()))?;
    Ok(format!("OK: signed with {}", public.display()))
}
