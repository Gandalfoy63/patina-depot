//! Redirects for requests that carry a key. reqwest drops only the standard
//! sign-in headers when a redirect leaves the host, not `X-Api-Key`, and a
//! key in an address would travel in `Referer`: clients that use this turn
//! `referer` off too.

use reqwest::Url;
use reqwest::redirect::Policy;

const MAX_REDIRECTS: usize = 3;

/// Follows a redirect only when `is_allowed` says so for the address it
/// leaves and the one it goes to. Another one is the answer, a `3xx`.
pub fn only(is_allowed: impl Fn(&Url, &Url) -> bool + Send + Sync + 'static) -> Policy {
    Policy::custom(move |attempt| {
        let is_followed = attempt.previous().len() <= MAX_REDIRECTS
            && attempt
                .previous()
                .last()
                .is_some_and(|from| is_allowed(from, attempt.url()));
        if is_followed {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// The same scheme, host and port, or the same host moving from plain HTTP
/// to HTTPS on their usual ports, as many reverse proxies ask.
pub fn stays_there(from: &Url, to: &Url) -> bool {
    let is_upgrade = from.scheme() == "http"
        && to.scheme() == "https"
        && from.port().is_none()
        && to.port().is_none()
        && from.host() == to.host();
    from.origin() == to.origin() || is_upgrade
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_stays_on_the_same_server() {
        let stays = |from: &str, to: &str| {
            stays_there(&Url::parse(from).unwrap(), &Url::parse(to).unwrap())
        };
        assert!(stays("http://jackett:9117/a", "http://jackett:9117/b"));
        assert!(stays("http://feeds.example/a", "https://feeds.example/a"));
        assert!(!stays("https://feeds.example/a", "http://feeds.example/a"));
        assert!(!stays("http://jackett:9117/a", "http://jackett:9118/a"));
        assert!(!stays("http://jackett:9117/a", "https://jackett/a"));
        assert!(!stays("https://a.example/", "https://b.example/"));
    }
}
