//! LAN mode: announces the Depot by mDNS so linked launchers find it again
//! when its address changes. The announcement carries only the certificate
//! fingerprint, which launchers already pin; it opens nothing.

use std::collections::HashMap;
use std::net::SocketAddr;

use mdns_sd::{ServiceDaemon, ServiceInfo};
use patina_core::api::{DEPOT_MDNS_FINGERPRINT_KEY, DEPOT_MDNS_SERVICE};

/// DNS labels are at most 63 bytes.
const MAX_INSTANCE_BYTES: usize = 63;
const HOST_PREFIX: &str = "patina-depot-";
const HOST_FINGERPRINT_CHARACTERS: usize = 12;

/// Keeps announcing until dropped.
pub struct Announcement {
    daemon: ServiceDaemon,
}

impl Drop for Announcement {
    fn drop(&mut self) {
        if let Err(error) = self.daemon.shutdown() {
            tracing::warn!(%error, "could not stop the mDNS announcement");
        }
    }
}

/// Cuts a name to a valid instance label without splitting a character.
fn instance_name(name: &str) -> String {
    let mut end = name.len().min(MAX_INSTANCE_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_owned()
}

/// Announces only when launchers could reach the address: not on loopback.
pub fn should_announce(bind_addr: SocketAddr) -> bool {
    !bind_addr.ip().is_loopback()
}

pub fn start(
    name: &str,
    bind_addr: SocketAddr,
    fingerprint: &str,
) -> Result<Announcement, mdns_sd::Error> {
    let daemon = ServiceDaemon::new()?;
    let short = &fingerprint[..HOST_FINGERPRINT_CHARACTERS.min(fingerprint.len())];
    let host_name = format!("{HOST_PREFIX}{short}.local.");
    let properties = HashMap::from([(
        DEPOT_MDNS_FINGERPRINT_KEY.to_owned(),
        fingerprint.to_owned(),
    )]);
    let info = ServiceInfo::new(
        DEPOT_MDNS_SERVICE,
        &instance_name(name),
        &host_name,
        (),
        bind_addr.port(),
        properties,
    )?
    // The machine's own addresses, kept current when they change.
    .enable_addr_auto();
    daemon.register(info)?;
    tracing::info!(
        service = DEPOT_MDNS_SERVICE,
        "announcing the Depot on the local network"
    );
    Ok(Announcement { daemon })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_long_names_on_a_character_boundary() {
        let name = "é".repeat(40);
        let cut = instance_name(&name);
        assert!(cut.len() <= MAX_INSTANCE_BYTES);
        assert!(cut.chars().all(|character| character == 'é'));
        assert_eq!(instance_name("Patina Depot"), "Patina Depot");
    }

    #[test]
    fn never_announces_a_loopback_address() {
        assert!(!should_announce("127.0.0.1:8787".parse().unwrap()));
        assert!(should_announce("0.0.0.0:8787".parse().unwrap()));
        assert!(should_announce("192.168.1.20:8787".parse().unwrap()));
    }
}
