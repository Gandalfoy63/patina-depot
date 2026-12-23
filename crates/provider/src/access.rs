//! Access modes, enforced on every request by the client's address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use patina_core::api::AccessMode;

use crate::config::TlsSource;
use crate::error::ApiError;
use crate::proxies;
use crate::state::AppState;

/// The address of the person making the request, after a trusted proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientIp(pub IpAddr);

/// Plain IPv4 for IPv4-mapped IPv6 addresses, as dual-stack sockets report them.
pub(crate) fn canonical(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

fn is_private_v4(address: Ipv4Addr) -> bool {
    address.is_loopback() || address.is_private() || address.is_link_local()
}

fn is_private_v6(address: Ipv6Addr) -> bool {
    let first = address.segments()[0];
    let is_unique_local = first & 0xfe00 == 0xfc00;
    let is_link_local = first & 0xffc0 == 0xfe80;
    address.is_loopback() || is_unique_local || is_link_local
}

fn is_tailnet(address: IpAddr) -> bool {
    match address {
        // 100.64.0.0/10, the shared address space Tailscale assigns from.
        IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            v4.is_loopback() || (first == 100 && (second & 0xc0) == 64)
        }
        // fd7a:115c:a1e0::/48, Tailscale's IPv6 range.
        IpAddr::V6(v6) => {
            let segments = v6.segments();
            v6.is_loopback()
                || (segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0)
        }
    }
}

pub fn is_allowed(mode: AccessMode, address: IpAddr) -> bool {
    let address = canonical(address);
    match mode {
        AccessMode::Public => true,
        AccessMode::Tailscale => is_tailnet(address),
        AccessMode::Lan => match address {
            IpAddr::V4(v4) => is_private_v4(v4),
            IpAddr::V6(v6) => is_private_v6(v6),
        },
    }
}

/// The client address: the connection's, or behind the trusted proxy, the
/// last address the proxy appended to `X-Forwarded-For`. Anything else in
/// that header was written by the client and is ignored.
pub fn client_ip(tls: &TlsSource, peer: IpAddr, headers: &HeaderMap) -> Option<IpAddr> {
    let peer = canonical(peer);
    let TlsSource::Proxy(proxy) = tls else {
        return Some(peer);
    };
    if peer != canonical(*proxy) {
        return None;
    }
    headers
        .get_all(proxies::FORWARDED_FOR)
        .iter()
        .next_back()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .and_then(|last| last.trim().parse::<IpAddr>().ok())
        .map(canonical)
}

/// Refuses requests from outside the access mode before any handler runs.
pub async fn enforce(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    // Also the ones refused below: that is when the owner needs to know.
    if proxies::is_forwarded(request.headers()) {
        state.run.proxies.record(peer.ip());
    }
    let Some(address) = client_ip(&state.config.tls, peer.ip(), request.headers()) else {
        tracing::warn!(peer = %peer.ip(), "request bypassed the trusted proxy");
        return Err(ApiError::NotThroughProxy);
    };
    if !is_allowed(state.access_mode, address) {
        tracing::info!(%address, "request from outside the access mode");
        return Err(ApiError::OutsideAccessMode);
    }
    request.extensions_mut().insert(ClientIp(address));
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn lan_mode_accepts_private_addresses_only() {
        for allowed in [
            "192.168.1.20",
            "10.0.0.3",
            "172.20.1.1",
            "127.0.0.1",
            "169.254.3.4",
            "::1",
            "fd12::1",
            "fe80::1",
            "::ffff:192.168.1.20",
        ] {
            assert!(is_allowed(AccessMode::Lan, ip(allowed)), "{allowed}");
        }
        for refused in [
            "8.8.8.8",
            "100.101.102.103",
            "2001:db8::1",
            "::ffff:8.8.8.8",
            "172.32.0.1",
        ] {
            assert!(!is_allowed(AccessMode::Lan, ip(refused)), "{refused}");
        }
    }

    #[test]
    fn tailscale_mode_accepts_tailnet_addresses_only() {
        for allowed in [
            "100.64.0.1",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
            "127.0.0.1",
        ] {
            assert!(is_allowed(AccessMode::Tailscale, ip(allowed)), "{allowed}");
        }
        for refused in [
            "100.128.0.1",
            "100.63.255.255",
            "192.168.1.20",
            "fd7a:115c:a1e1::1",
        ] {
            assert!(!is_allowed(AccessMode::Tailscale, ip(refused)), "{refused}");
        }
    }

    #[test]
    fn public_mode_accepts_anyone() {
        assert!(is_allowed(AccessMode::Public, ip("8.8.8.8")));
    }

    #[test]
    fn only_the_trusted_proxy_may_forward_an_address() {
        let proxy = TlsSource::Proxy(ip("172.18.0.2"));
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.0.0.9, 203.0.113.7"),
        );

        assert_eq!(
            client_ip(&proxy, ip("172.18.0.2"), &headers),
            Some(ip("203.0.113.7"))
        );
        assert_eq!(client_ip(&proxy, ip("172.18.0.9"), &headers), None);
        assert_eq!(client_ip(&proxy, ip("172.18.0.2"), &HeaderMap::new()), None);
        // Without a proxy the header is the client's own claim and is ignored.
        assert_eq!(
            client_ip(&TlsSource::SelfSigned, ip("192.168.1.4"), &headers),
            Some(ip("192.168.1.4"))
        );
    }
}
