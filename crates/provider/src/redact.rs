//! Takes secrets out of text before it is kept in the log buffer or shown.
//! The Depot does not log secrets to begin with: this is the second lock,
//! for what a library or a service's error message may repeat.

/// Shorter secrets would blank ordinary words.
const MIN_KNOWN_CHARS: usize = 4;
/// A run of letters and digits this long is a key or a token.
const KEY_RUN_CHARS: usize = 24;
const UUID_CHARS: usize = 36;
pub const HIDDEN: &str = "[hidden]";
/// Names that announce a secret in `name=value` or `"name":"value"`.
const SECRET_NAMES: [&str; 6] = [
    "key",
    "token",
    "password",
    "secret",
    "passwd",
    "authorization",
];

/// Of the certificate: public, and there to be compared.
const FINGERPRINT: &str = "fingerprint";
const AUTH_SCHEMES: [&str; 3] = ["bearer", "bot", "basic"];

/// Every way `text` could carry a secret, replaced.
pub fn text(text: &str, known: &[String]) -> String {
    let mut clean = text.to_owned();
    for secret in known {
        if secret.chars().count() >= MIN_KNOWN_CHARS {
            clean = clean.replace(secret.as_str(), HIDDEN);
        }
    }
    // A name and its value can be apart: `token: abc`, `"key":"abc"`.
    let mut after_name = false;
    let mut is_value = false;
    let mut is_fingerprint = false;
    each_word(&clean, |part| {
        let is_sign = part == ":" || part == "=";
        if is_sign {
            is_value = after_name;
            return part.to_owned();
        }
        if std::mem::take(&mut is_value) {
            is_value = AUTH_SCHEMES
                .iter()
                .any(|scheme| part.eq_ignore_ascii_case(scheme));
            return if is_value { part } else { HIDDEN }.to_owned();
        }
        // `fingerprint="abc"` is two words.
        if std::mem::take(&mut is_fingerprint) {
            return part.to_owned();
        }
        let name = part.trim_end_matches([':', '=']);
        is_fingerprint = name == FINGERPRINT && name.len() < part.len();
        after_name = is_secret_name(name);
        is_value = after_name && name.len() < part.len();
        word(part)
    })
}

fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SECRET_NAMES.iter().any(|secret| lower.ends_with(secret))
}

/// Applies `change` to every run of characters between spaces and quotes.
pub fn each_word(text: &str, mut change: impl FnMut(&str) -> String) -> String {
    let is_edge = |character: char| {
        character.is_whitespace() || matches!(character, '"' | '\'' | '<' | '>' | '(' | ')' | ',')
    };
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(is_edge).unwrap_or(rest.len());
        if end > 0 {
            result.push_str(&change(&rest[..end]));
        }
        let edges = rest[end..]
            .find(|character| !is_edge(character))
            .map_or(rest.len(), |start| end + start);
        result.push_str(&rest[end..edges]);
        rest = &rest[edges..];
    }
    result
}

fn word(word: &str) -> String {
    if let Some(start) = word.find("://") {
        return address(word, start);
    }
    if let Some((name, value)) = word.split_once('=')
        && !value.is_empty()
    {
        if is_secret_name(name) {
            return format!("{name}={HIDDEN}");
        }
        if name == FINGERPRINT {
            return word.to_owned();
        }
    }
    keys(word)
}

/// `scheme://host/...`: no sign-in, path or query, any of which can hold a key.
fn address(word: &str, scheme_end: usize) -> String {
    let (scheme, rest) = word.split_at(scheme_end + 3);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or_default();
    let has_more = rest[end..].len() > 1;
    format!("{scheme}{host}{}", if has_more { "/..." } else { "" })
}

/// Hides UUIDs (client keys are UUIDs) and long runs of letters and digits.
fn keys(word: &str) -> String {
    let mut result = String::with_capacity(word.len());
    let mut run = String::new();
    let flush = |run: &mut String, result: &mut String| {
        result.push_str(&hide_run(run));
        run.clear();
    };
    for character in word.chars() {
        if character.is_ascii_alphanumeric() || character == '-' {
            run.push(character);
        } else {
            flush(&mut run, &mut result);
            result.push(character);
        }
    }
    flush(&mut run, &mut result);
    result
}

fn hide_run(run: &str) -> String {
    if run.len() == UUID_CHARS && uuid::Uuid::try_parse(run).is_ok() {
        return HIDDEN.to_owned();
    }
    run.split('-')
        .map(|part| {
            let has_digit = part.bytes().any(|byte| byte.is_ascii_digit());
            let has_letter = part.bytes().any(|byte| byte.is_ascii_alphabetic());
            if part.len() >= KEY_RUN_CHARS && has_digit && has_letter {
                HIDDEN
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// A service address as the page may show it: without a sign-in.
pub fn without_sign_in(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_leave_no_trace() {
        let known = vec!["hunter2".to_owned(), "abc".to_owned()];
        for (dirty, clean) in [
            ("login failed for hunter2", "login failed for [hidden]"),
            (
                "error for url (http://sam:pw@jackett:9117/api?apikey=1234)",
                "error for url (http://jackett:9117/...)",
            ),
            ("GET http://prowlarr:9696", "GET http://prowlarr:9696"),
            ("api_key=short, abc", "api_key=[hidden], abc"),
            (
                "key 0b5f7b8e-9a4c-4b1e-8f3d-2c6a1e9d7f20 was revoked",
                "key [hidden] was revoked",
            ),
            (
                "token A1b2C3d4E5f6G7h8I9j0K1l2M3n4 refused",
                "token [hidden] refused",
            ),
            (
                r#"{"api_key":"short","password": "pw"} Authorization: Bearer xyz"#,
                r#"{"api_key":"[hidden]","password": "[hidden]"} Authorization: Bearer [hidden]"#,
            ),
            ("the key is wrong", "the key is wrong"),
            (
                "listening fingerprint=A1b2C3d4E5f6G7h8I9j0K1l2M3n4",
                "listening fingerprint=A1b2C3d4E5f6G7h8I9j0K1l2M3n4",
            ),
            (
                "fingerprint=\"A1b2C3d4E5f6G7h8I9j0K1l2M3n4\" A1b2C3d4E5f6G7h8I9j0K1l2M3n4",
                "fingerprint=\"A1b2C3d4E5f6G7h8I9j0K1l2M3n4\" [hidden]",
            ),
            (
                "could not read /games/pc/native/Some Long-Game-2024",
                "could not read /games/pc/native/Some Long-Game-2024",
            ),
        ] {
            assert_eq!(text(dirty, &known), clean);
        }
    }

    #[test]
    fn addresses_lose_their_sign_in() {
        assert_eq!(
            without_sign_in("http://sam:p@ss@host:1/x"),
            "http://host:1/x"
        );
        assert_eq!(without_sign_in("http://host/a@b"), "http://host/a@b");
    }
}
