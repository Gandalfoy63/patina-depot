//! Reverse proxies seen in front of the Depot, so the owner can pick the
//! address to trust instead of guessing it. Nothing here is trusted by
//! itself: any device on the network can claim to be a proxy.

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::HeaderMap;
use axum_server::accept::Accept;
use axum_server::tls_rustls::RustlsAcceptor;
use patina_core::api::AccessMode;
use patina_core::depot_settings::SeenProxy;
use tokio::net::TcpStream;

use crate::access;
use crate::db::now_seconds;

pub const FORWARDED_FOR: &str = "x-forwarded-for";
const MAX_SEEN: usize = 4;
/// The start of a request, which holds the headers a proxy adds.
const PEEKED_BYTES: usize = 4096;
/// Like the TLS handshake that follows.
const PEEK_TIMEOUT: Duration = Duration::from_secs(10);
const TLS_HANDSHAKE: u8 = 0x16;

/// Kept through restarts of the Depot, not of its process.
#[derive(Default)]
pub struct SeenProxies(Mutex<Vec<(IpAddr, i64)>>);

impl SeenProxies {
    /// Remembers an address of a private network. A proxy the Depot could
    /// trust is on one; anything else is a stranger writing headers.
    pub fn record(&self, address: IpAddr) {
        let address = access::canonical(address);
        if !access::is_allowed(AccessMode::Lan, address)
            && !access::is_allowed(AccessMode::Tailscale, address)
        {
            return;
        }
        let mut seen = self.0.lock().expect("never poisoned");
        seen.retain(|(known, _)| *known != address);
        seen.insert(0, (address, now_seconds()));
        seen.truncate(MAX_SEEN);
    }

    /// Newest first.
    pub fn list(&self) -> Vec<SeenProxy> {
        self.0
            .lock()
            .expect("never poisoned")
            .iter()
            .map(|(address, seen_at)| SeenProxy {
                address: address.to_string(),
                seen_at: *seen_at,
            })
            .collect()
    }
}

/// Whether someone passed this request on for another.
pub fn is_forwarded(headers: &HeaderMap) -> bool {
    headers.contains_key(FORWARDED_FOR)
}

/// Whether these first bytes are a plain http request a proxy passed on.
fn is_plain_forwarded(bytes: &[u8]) -> bool {
    let mut lines = bytes.split(|byte| *byte == b'\n');
    let is_request = lines
        .next()
        .is_some_and(|line| line.trim_ascii_end().ends_with(b"HTTP/1.1"));
    is_request
        && lines
            .take_while(|line| !line.trim_ascii().is_empty())
            .any(|line| {
                line.get(..FORWARDED_FOR.len())
                    .is_some_and(|name| name.eq_ignore_ascii_case(FORWARDED_FOR.as_bytes()))
                    && line.get(FORWARDED_FOR.len()) == Some(&b':')
            })
}

/// Accepts TLS, and notices proxies that speak plain http to it: until the
/// Depot trusts a proxy it serves https, so those requests never arrive.
#[derive(Clone)]
pub struct ProxyWatch {
    tls: RustlsAcceptor,
    seen: Arc<SeenProxies>,
}

impl ProxyWatch {
    pub fn new(tls: RustlsAcceptor, seen: Arc<SeenProxies>) -> Self {
        Self { tls, seen }
    }
}

type TlsStreamOf<S> = <RustlsAcceptor as Accept<TcpStream, S>>::Stream;
type TlsServiceOf<S> = <RustlsAcceptor as Accept<TcpStream, S>>::Service;

impl<S: Send + 'static> Accept<TcpStream, S> for ProxyWatch {
    type Stream = TlsStreamOf<S>;
    type Service = TlsServiceOf<S>;
    type Future = Pin<Box<dyn Future<Output = io::Result<(Self::Stream, Self::Service)>> + Send>>;

    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        let Self { tls, seen } = self.clone();
        Box::pin(async move {
            let mut start = [0; 1];
            tokio::time::timeout(PEEK_TIMEOUT, stream.peek(&mut start)).await??;
            if start[0] != TLS_HANDSHAKE {
                let mut head = vec![0; PEEKED_BYTES];
                let length = tokio::time::timeout(PEEK_TIMEOUT, stream.peek(&mut head)).await??;
                if is_plain_forwarded(&head[..length])
                    && let Ok(peer) = stream.peer_addr()
                {
                    seen.record(peer.ip());
                }
            }
            tls.accept(stream, service).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(seen: &SeenProxies) -> Vec<String> {
        seen.list().into_iter().map(|proxy| proxy.address).collect()
    }

    #[test]
    fn remembers_the_last_private_addresses_only() {
        let seen = SeenProxies::default();
        for address in [
            "8.8.8.8",
            "2001:db8::1",
            "172.18.0.2",
            "::ffff:192.168.144.1",
            "100.64.0.9",
            "172.18.0.2",
        ] {
            seen.record(address.parse().unwrap());
        }
        assert_eq!(
            addresses(&seen),
            ["172.18.0.2", "100.64.0.9", "192.168.144.1"]
        );
        for last in 1..=9 {
            seen.record(IpAddr::from([10, 0, 0, last]));
        }
        assert_eq!(
            addresses(&seen),
            ["10.0.0.9", "10.0.0.8", "10.0.0.7", "10.0.0.6"]
        );
    }

    #[test]
    fn a_plain_request_counts_only_when_it_was_passed_on() {
        let passed_on =
            b"GET / HTTP/1.1\r\nHost: depot.example.org\r\nX-Forwarded-For: 203.0.113.7\r\n\r\n";
        assert!(is_plain_forwarded(passed_on));
        for other in [
            &b"GET / HTTP/1.1\r\nHost: depot.example.org\r\n\r\n"[..],
            b"POST / HTTP/1.1\r\nHost: a\r\n\r\nX-Forwarded-For: 203.0.113.7\r\n",
            b"X-Forwarded-For: 203.0.113.7\r\n",
            b"\x00\xff\x13",
            b"",
        ] {
            assert!(!is_plain_forwarded(other));
        }
    }
}
