//! Input checks shared by the endpoints. Messages are shown to the owner.

use crate::error::ApiError;

const MAX_NAME_CHARACTERS: usize = 64;
const MIN_USERNAME_CHARACTERS: usize = 2;
const MAX_USERNAME_CHARACTERS: usize = 32;

/// A display name, key label or Depot name: trimmed, 1 to 64 characters, no
/// control characters.
pub fn name(value: &str, field: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    let length = trimmed.chars().count();
    if length == 0 || length > MAX_NAME_CHARACTERS {
        return Err(ApiError::InvalidInput(format!(
            "The {field} must be 1 to {MAX_NAME_CHARACTERS} characters."
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(ApiError::InvalidInput(format!(
            "The {field} cannot contain control characters."
        )));
    }
    Ok(trimmed.to_owned())
}

/// Letters, digits, `.`, `_` and `-`, 2 to 32 characters.
pub fn username(value: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    let length = trimmed.chars().count();
    let is_allowed = trimmed
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'));
    if !(MIN_USERNAME_CHARACTERS..=MAX_USERNAME_CHARACTERS).contains(&length) || !is_allowed {
        return Err(ApiError::InvalidInput(format!(
            "A username is {MIN_USERNAME_CHARACTERS} to {MAX_USERNAME_CHARACTERS} letters, digits, dots, dashes or underscores."
        )));
    }
    Ok(trimmed.to_owned())
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
pub fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(
            name("  Living room PC ", "label").unwrap(),
            "Living room PC"
        );
        assert!(name("   ", "label").is_err());
        assert!(name(&"x".repeat(65), "label").is_err());
        assert!(name("tab\tinside", "label").is_err());
    }

    #[test]
    fn usernames_use_a_safe_alphabet() {
        assert_eq!(username(" sam.k ").unwrap(), "sam.k");
        assert!(username("s").is_err());
        assert!(username("sam k").is_err());
        assert!(username("<script>").is_err());
    }

    #[test]
    fn encodes_url_parts() {
        assert_eq!(
            percent_encode("https://a.b:8787"),
            "https%3A%2F%2Fa.b%3A8787"
        );
        assert_eq!(percent_encode("a-b_c.d~e"), "a-b_c.d~e");
    }
}
