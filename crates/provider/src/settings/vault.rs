//! Encrypts the secrets the owner saves in the admin page. AES-256-GCM-SIV
//! with a random nonce per value (repeating one by chance would not give
//! anything away), and the setting's name as associated data, so a value
//! cannot be moved to another setting.
//!
//! The key is `<data>/settings.key`, or the file named by
//! `PATINA_DEPOT_SETTINGS_KEY_FILE`. It is not in backups. Without it, or
//! with another one, saved secrets count as not set: the Depot still starts.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};

pub const KEY_FILE: &str = "settings.key";
/// A key that is being written. Left by a crash, it is made again.
const UNFINISHED_KEY_FILE: &str = "settings.key.new";
const KEY_BYTES: usize = 32;
/// A key file made by hand is 64 hex digits (`openssl rand -hex 32`), maybe
/// with a line end. Anything much longer is not a key.
const MAX_KEY_FILE_BYTES: u64 = 1024;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("the settings key cannot be used")]
    NoKey,
    #[error("the value cannot be encrypted or decrypted")]
    Crypto,
}

/// A value as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub nonce: Vec<u8>,
    /// Ciphertext, then the tag.
    pub value: Vec<u8>,
}

pub struct Vault {
    key: Option<RandomizedNonceKey>,
}

impl Vault {
    /// Reads the key, or makes one in the data folder. Never fails: a Depot
    /// without a usable key starts, keeps every other setting, and says so
    /// in its diagnostics. Blocking.
    pub fn open(data_dir: &Path, key_file: Option<&str>) -> Self {
        let read = match key_file.map(str::trim).filter(|path| !path.is_empty()) {
            Some(path) => read_key(Path::new(path)),
            None => {
                let path = data_dir.join(KEY_FILE);
                match read_key(&path) {
                    Err(error) if error.kind() == ErrorKind::NotFound => create_key(&path),
                    read => read,
                }
            }
        };
        Self::with(read)
    }

    /// Reads the key without making one, for commands that run beside the
    /// Depot, maybe as another user.
    pub fn open_existing(data_dir: &Path, key_file: Option<&str>) -> Self {
        let path = match key_file.map(str::trim).filter(|path| !path.is_empty()) {
            Some(path) => Path::new(path).to_owned(),
            None => data_dir.join(KEY_FILE),
        };
        Self::with(read_key(&path))
    }

    fn with(read: std::io::Result<[u8; KEY_BYTES]>) -> Self {
        let key = match read {
            Ok(bytes) => RandomizedNonceKey::new(&AES_256_GCM_SIV, &bytes)
                .map_err(|_| tracing::error!("the settings key was refused"))
                .ok(),
            Err(error) => {
                tracing::error!(%error, "the settings key cannot be used: saved secrets count as not set");
                None
            }
        };
        Self { key }
    }

    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    pub fn seal(&self, name: &str, value: &str) -> Result<Sealed, VaultError> {
        let key = self.key.as_ref().ok_or(VaultError::NoKey)?;
        let mut sealed = value.as_bytes().to_vec();
        let nonce = key
            .seal_in_place_append_tag(Aad::from(name.as_bytes()), &mut sealed)
            .map_err(|_| VaultError::Crypto)?;
        Ok(Sealed {
            nonce: nonce.as_ref().to_vec(),
            value: sealed,
        })
    }

    pub fn open_value(&self, name: &str, sealed: &Sealed) -> Result<String, VaultError> {
        let key = self.key.as_ref().ok_or(VaultError::NoKey)?;
        let nonce: [u8; NONCE_LEN] = sealed
            .nonce
            .as_slice()
            .try_into()
            .map_err(|_| VaultError::Crypto)?;
        let mut buffer = sealed.value.clone();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(name.as_bytes()),
                &mut buffer,
            )
            .map_err(|_| VaultError::Crypto)?;
        std::str::from_utf8(plain)
            .map(str::to_owned)
            .map_err(|_| VaultError::Crypto)
    }
}

fn read_key(path: &Path) -> std::io::Result<[u8; KEY_BYTES]> {
    let mut content = Vec::new();
    File::open(path)?
        .take(MAX_KEY_FILE_BYTES)
        .read_to_end(&mut content)?;
    parse_key(&content).ok_or_else(|| {
        std::io::Error::new(
            ErrorKind::InvalidData,
            "a settings key is 32 bytes or 64 hex digits",
        )
    })
}

fn parse_key(content: &[u8]) -> Option<[u8; KEY_BYTES]> {
    if let Ok(raw) = content.try_into() {
        return Some(raw);
    }
    let text = std::str::from_utf8(content).ok()?.trim();
    if text.len() != KEY_BYTES * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0; KEY_BYTES];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

/// Never replaces a key: losing it loses every saved secret. Written whole
/// under another name first, so a crash cannot leave half a key in its place.
/// The data folder is locked, so nothing else makes one meanwhile.
fn create_key(path: &Path) -> std::io::Result<[u8; KEY_BYTES]> {
    let mut key = [0; KEY_BYTES];
    aws_lc_rs::rand::fill(&mut key)
        .map_err(|_| std::io::Error::other("the system gave no random numbers"))?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let unfinished = folder.join(UNFINISHED_KEY_FILE);
    match std::fs::remove_file(&unfinished) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&unfinished)?;
    file.write_all(&key)?;
    file.sync_all()?;
    drop(file);
    // A link fails when the name is taken, where a rename would replace it.
    match std::fs::hard_link(&unfinished, path) {
        Ok(()) => std::fs::remove_file(&unfinished)?,
        // Some network shares and memory cards have no hard links.
        Err(error) if error.kind() != ErrorKind::AlreadyExists && !path.try_exists()? => {
            std::fs::rename(&unfinished, path)?;
        }
        Err(error) => {
            std::fs::remove_file(&unfinished)?;
            return Err(error);
        }
    }
    #[cfg(unix)]
    if let Err(error) = File::open(folder).and_then(|folder| folder.sync_all()) {
        // The key is there and whole; only a power cut now could lose it.
        tracing::warn!(%error, "could not flush the data folder after making the settings key");
    }
    tracing::info!("made the key that encrypts saved secrets");
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "steam_api_key";
    const VALUE: &str = "fake-steam-key";

    #[test]
    fn a_secret_comes_back_and_each_nonce_is_new() {
        let data = tempfile::tempdir().unwrap();
        let vault = Vault::open(data.path(), None);
        let first = vault.seal(NAME, VALUE).unwrap();
        let second = vault.seal(NAME, VALUE).unwrap();
        assert_eq!(vault.open_value(NAME, &first).unwrap(), VALUE);
        assert_ne!(first.nonce, second.nonce);
        assert_ne!(first.value, second.value);
        assert!(!String::from_utf8_lossy(&first.value).contains("steam"));
        // The key stays: another start reads the same values.
        let again = Vault::open(data.path(), None);
        assert_eq!(again.open_value(NAME, &first).unwrap(), VALUE);
    }

    #[test]
    fn another_key_another_name_or_a_changed_byte_opens_nothing() {
        let data = tempfile::tempdir().unwrap();
        let vault = Vault::open(data.path(), None);
        let sealed = vault.seal(NAME, VALUE).unwrap();

        let other = tempfile::tempdir().unwrap();
        assert!(
            Vault::open(other.path(), None)
                .open_value(NAME, &sealed)
                .is_err()
        );
        assert!(vault.open_value("modio_api_key", &sealed).is_err());
        for index in 0..sealed.value.len() {
            let mut changed = sealed.clone();
            changed.value[index] ^= 1;
            assert!(vault.open_value(NAME, &changed).is_err(), "byte {index}");
        }
        let mut changed = sealed.clone();
        changed.nonce[0] ^= 1;
        assert!(vault.open_value(NAME, &changed).is_err());
        changed.nonce.pop();
        assert!(vault.open_value(NAME, &changed).is_err());
    }

    #[test]
    fn a_damaged_key_is_kept_and_seals_nothing() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join(KEY_FILE);
        std::fs::write(&path, b"too short").unwrap();
        let vault = Vault::open(data.path(), None);
        assert!(!vault.has_key());
        assert!(matches!(vault.seal(NAME, VALUE), Err(VaultError::NoKey)));
        assert_eq!(std::fs::read(&path).unwrap(), b"too short");
    }

    #[test]
    fn a_key_cut_short_by_a_crash_is_made_again() {
        let data = tempfile::tempdir().unwrap();
        // What a crash while writing leaves.
        std::fs::write(data.path().join(UNFINISHED_KEY_FILE), b"half").unwrap();
        let vault = Vault::open(data.path(), None);
        let sealed = vault.seal(NAME, VALUE).unwrap();
        let content = std::fs::read(data.path().join(KEY_FILE)).unwrap();
        assert_eq!(content.len(), KEY_BYTES);
        assert!(!data.path().join(UNFINISHED_KEY_FILE).exists());
        let again = Vault::open(data.path(), None);
        assert_eq!(again.open_value(NAME, &sealed).unwrap(), VALUE);
        // A key that is there is never replaced.
        assert!(create_key(&data.path().join(KEY_FILE)).is_err());
        assert_eq!(std::fs::read(data.path().join(KEY_FILE)).unwrap(), content);
    }

    #[test]
    fn a_key_file_of_hex_digits_works() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("mounted");
        std::fs::write(&path, format!("{}\n", "0f".repeat(KEY_BYTES))).unwrap();
        let vault = Vault::open(data.path(), path.to_str());
        let sealed = vault.seal(NAME, VALUE).unwrap();
        assert_eq!(vault.open_value(NAME, &sealed).unwrap(), VALUE);
        assert!(
            !data.path().join(KEY_FILE).exists(),
            "no second key in the data folder"
        );
        // A missing Docker secret is not replaced by a new key.
        assert!(!Vault::open(data.path(), data.path().join("absent").to_str()).has_key());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_depot_reads_its_key() {
        use std::os::unix::fs::PermissionsExt;
        let data = tempfile::tempdir().unwrap();
        Vault::open(data.path(), None);
        let mode = std::fs::metadata(data.path().join(KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
