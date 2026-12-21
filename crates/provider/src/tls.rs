//! HTTPS material: the owner's files, or a self-signed certificate made once.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub const TLS_DIR: &str = "tls";
const CERT_FILE: &str = "depot-cert.pem";
pub const KEY_FILE: &str = "depot-key.pem";
const FINGERPRINT_FILE: &str = "depot-cert.sha256";
/// Everything a self-signed setup keeps in `TLS_DIR`, as backed up.
pub const SELF_SIGNED_FILES: [&str; 3] = [CERT_FILE, KEY_FILE, FINGERPRINT_FILE];
const SUBJECT_NAMES: [&str; 2] = ["patina-depot", "localhost"];

#[derive(Debug, Clone)]
pub struct SelfSigned {
    pub cert: PathBuf,
    pub key: PathBuf,
    /// SHA-256 of the DER certificate, lowercase hex.
    pub fingerprint: String,
}

#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    #[error("could not write the certificate in {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not generate a certificate: {0}")]
    Generate(#[from] rcgen::Error),
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> TlsError + '_ {
    move |source| TlsError::Io {
        path: path.to_owned(),
        source,
    }
}

pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The private key is readable by the Depot's user only.
fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(contents.as_bytes())
}

/// Reuses the certificate made on an earlier start, so linked launchers keep
/// trusting it. Blocking: call from a blocking thread or at startup.
pub fn ensure_self_signed(data_dir: &Path) -> Result<SelfSigned, TlsError> {
    let folder = data_dir.join(TLS_DIR);
    let cert = folder.join(CERT_FILE);
    let key = folder.join(KEY_FILE);
    let fingerprint_path = folder.join(FINGERPRINT_FILE);
    let saved = std::fs::read_to_string(&fingerprint_path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if let Some(saved) = saved
        && cert.is_file()
        && key.is_file()
    {
        return Ok(SelfSigned {
            cert,
            key,
            fingerprint: saved,
        });
    }

    std::fs::create_dir_all(&folder).map_err(io_error(&folder))?;
    for stale in [&cert, &key, &fingerprint_path] {
        match std::fs::remove_file(stale) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(stale)(error)),
        }
    }
    let names: Vec<String> = SUBJECT_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let generated = rcgen::generate_simple_self_signed(names)?;
    let fingerprint = fingerprint(generated.cert.der());
    write_private(&key, &generated.signing_key.serialize_pem()).map_err(io_error(&key))?;
    std::fs::write(&cert, generated.cert.pem()).map_err(io_error(&cert))?;
    std::fs::write(&fingerprint_path, &fingerprint).map_err(io_error(&fingerprint_path))?;
    tracing::info!(%fingerprint, "generated a self-signed certificate");
    Ok(SelfSigned {
        cert,
        key,
        fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_once_and_reuses_the_certificate() {
        let data = tempfile::tempdir().unwrap();
        let first = ensure_self_signed(data.path()).unwrap();
        assert_eq!(first.fingerprint.len(), 64);
        let second = ensure_self_signed(data.path()).unwrap();
        assert_eq!(first.fingerprint, second.fingerprint);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first.key).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn replaces_a_half_written_certificate() {
        let data = tempfile::tempdir().unwrap();
        let first = ensure_self_signed(data.path()).unwrap();
        std::fs::remove_file(data.path().join(TLS_DIR).join(FINGERPRINT_FILE)).unwrap();
        let second = ensure_self_signed(data.path()).unwrap();
        assert_ne!(first.fingerprint, second.fingerprint);
    }
}
