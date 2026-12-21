//! Owner password hashing. Blocking: Argon2 is deliberately slow, so callers
//! run these on a blocking thread.

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};

pub const MIN_PASSWORD_LENGTH: usize = 12;
const MAX_PASSWORD_LENGTH: usize = 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PasswordError {
    #[error("the password must be at least {MIN_PASSWORD_LENGTH} characters")]
    TooShort,
    #[error("the password is longer than {MAX_PASSWORD_LENGTH} characters")]
    TooLong,
    #[error("the password could not be hashed")]
    Hashing,
}

pub fn hash_password(password: &str) -> Result<String, PasswordError> {
    let length = password.chars().count();
    if length < MIN_PASSWORD_LENGTH {
        return Err(PasswordError::TooShort);
    }
    if length > MAX_PASSWORD_LENGTH {
        return Err(PasswordError::TooLong);
    }
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| PasswordError::Hashing)
}

pub fn is_password_correct(password: &str, stored: &str) -> bool {
    if password.len() > MAX_PASSWORD_LENGTH * 4 {
        return false;
    }
    PasswordHash::new(stored).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

/// Spends the same time as a real check, so a wrong username cannot be told
/// apart from a wrong password by timing.
pub fn spend_verification_time(password: &str) {
    const DECOY: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$Z0Yx3RJ2wL3QG7WVgV1QnS3fQk8m9b5n3u3c0b0cR8Q";
    let _ = is_password_correct(password, DECOY);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_checks_a_password() {
        let stored = hash_password("correct horse battery").unwrap();
        assert!(stored.starts_with("$argon2id$"));
        assert!(is_password_correct("correct horse battery", &stored));
        assert!(!is_password_correct("correct horse batterY", &stored));
    }

    #[test]
    fn refuses_short_passwords() {
        assert_eq!(hash_password("short"), Err(PasswordError::TooShort));
    }

    #[test]
    fn a_damaged_hash_never_matches() {
        assert!(!is_password_correct("anything at all", "not a hash"));
    }
}
