//! Client keys, session tokens and their hashes.

use sha2::{Digest, Sha256};
use uuid::{Uuid, Version};

/// A new client key: a random UUIDv4, 122 bits of entropy.
pub fn new_client_key() -> Uuid {
    Uuid::new_v4()
}

/// Accepts only a canonical, hyphenated UUIDv4, so one key has one spelling
/// and one hash.
pub fn parse_client_key(text: &str) -> Option<Uuid> {
    let key = Uuid::try_parse(text).ok()?;
    let is_canonical = key.hyphenated().to_string() == text.to_ascii_lowercase();
    (is_canonical && key.get_version() == Some(Version::Random)).then_some(key)
}

/// A session cookie value: two UUIDv4, 244 random bits, as 64 hex digits.
pub fn new_session_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Random enough for a CSRF token, which only matters next to a session.
pub fn new_csrf_token() -> String {
    Uuid::new_v4().simple().to_string()
}

/// Keys and tokens are random, so a fast hash is enough: there is nothing to
/// guess from it.
pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Compares in time that does not depend on where the inputs differ.
pub fn is_equal_constant_time(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_keys_are_canonical_uuid_v4() {
        let key = new_client_key();
        let text = key.hyphenated().to_string();
        assert_eq!(parse_client_key(&text), Some(key));
        assert_eq!(parse_client_key(&text.to_ascii_uppercase()), Some(key));
    }

    #[test]
    fn rejects_other_spellings_and_versions() {
        let key = new_client_key();
        assert_eq!(parse_client_key(&key.simple().to_string()), None);
        assert_eq!(parse_client_key(&format!("{{{key}}}")), None);
        assert_eq!(
            parse_client_key("00000000-0000-0000-0000-000000000000"),
            None
        );
        // A version 1 UUID.
        assert_eq!(
            parse_client_key("c232ab00-9414-11ec-b3c8-9f6bdeced846"),
            None
        );
        assert_eq!(parse_client_key(""), None);
    }

    #[test]
    fn session_tokens_are_long_and_unique() {
        let first = new_session_token();
        assert_eq!(first.len(), 64);
        assert_ne!(first, new_session_token());
    }

    #[test]
    fn hashes_are_stable_hex() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn constant_time_comparison() {
        assert!(is_equal_constant_time("abc", "abc"));
        assert!(!is_equal_constant_time("abc", "abd"));
        assert!(!is_equal_constant_time("abc", "abcd"));
    }
}
