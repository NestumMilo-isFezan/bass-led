//! Broadcast addresses that actually reach boards.
//!
//! Many home routers and access points drop the general broadcast address
//! 255.255.255.255 but pass the subnet's own one (for example 10.211.43.255).
//! So "every board" means every local subnet's broadcast address.

use std::net::Ipv4Addr;
use std::sync::OnceLock;

/// One of this Mac's IPv4 networks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subnet {
    /// This Mac's address on it.
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub broadcast: Ipv4Addr,
}

impl Subnet {
    /// Every other address on the subnet, for asking boards one by one.
    /// Empty for subnets bigger than /22 (1022 hosts), which would take too long.
    pub fn hosts(&self) -> Vec<Ipv4Addr> {
        if !(22..=30).contains(&self.prefix) {
            return Vec::new();
        }
        let mask = u32::MAX << (32 - self.prefix);
        let network = u32::from(self.ip) & mask;
        let last = network | !mask;
        (network + 1..last)
            .map(Ipv4Addr::from)
            .filter(|&a| a != self.ip)
            .collect()
    }
}

/// This Mac's networks (Wi-Fi, Ethernet), read once. Loopback and
/// point-to-point links (VPNs) are skipped.
pub fn subnets() -> &'static [Subnet] {
    static CACHE: OnceLock<Vec<Subnet>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut out: Vec<Subnet> = Vec::new();
        for iface in if_addrs::get_if_addrs().unwrap_or_default() {
            if iface.is_loopback() || iface.is_p2p() {
                continue;
            }
            if let if_addrs::IfAddr::V4(v4) = iface.addr
                && let Some(broadcast) = v4.broadcast
                && !out.iter().any(|s| s.broadcast == broadcast)
            {
                out.push(Subnet {
                    ip: v4.ip,
                    prefix: v4.prefixlen,
                    broadcast,
                });
            }
        }
        out
    })
}

/// Broadcast addresses of this Mac's networks.
pub fn local() -> Vec<Ipv4Addr> {
    subnets().iter().map(|s| s.broadcast).collect()
}

/// The address to send to when every board should get the packets:
/// the first local subnet broadcast, or 255.255.255.255 if there is none.
pub fn every_board() -> Ipv4Addr {
    subnets()
        .first()
        .map(|s| s.broadcast)
        .unwrap_or(Ipv4Addr::BROADCAST)
}

/// True for 255.255.255.255 and for this Mac's subnet broadcast addresses.
pub fn is_broadcast(ip: Ipv4Addr) -> bool {
    ip.is_broadcast() || subnets().iter().any(|s| s.broadcast == ip)
}

/// What to really send to: 255.255.255.255 becomes the subnet broadcast,
/// which routers pass on.
pub fn resolve(ip: Ipv4Addr) -> Ipv4Addr {
    if ip.is_broadcast() { every_board() } else { ip }
}
