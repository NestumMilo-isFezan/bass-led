//! UDP sender that keeps count of what worked and what failed.

use std::io;
use std::net::{SocketAddr, UdpSocket};

use anyhow::Context;

use super::protocol::LedPacket;

pub struct Sender {
    socket: UdpSocket,
    target: SocketAddr,
    pub sent: u64,
    pub failed: u64,
    pub last_error: Option<io::ErrorKind>,
    pub last_error_text: Option<String>,
}

impl Sender {
    pub fn new(host: &str, port: u16) -> anyhow::Result<Sender> {
        let target = target(host, port)?;
        let socket = UdpSocket::bind("0.0.0.0:0").context("could not open a UDP socket")?;
        socket.set_broadcast(true)?;
        Ok(Sender {
            socket,
            target,
            sent: 0,
            failed: 0,
            last_error: None,
            last_error_text: None,
        })
    }

    /// True if packets already go to `host:port`.
    pub fn targets(&self, host: &str, port: u16) -> bool {
        target(host, port).is_ok_and(|t| t == self.target)
    }

    /// Sends future packets to `host:port`.
    pub fn set_target(&mut self, host: &str, port: u16) -> anyhow::Result<()> {
        self.target = target(host, port)?;
        Ok(())
    }

    /// Sends one packet. Returns the error the first time sending fails,
    /// so the caller can show a hint once.
    pub fn send(&mut self, packet: LedPacket) -> Option<io::Error> {
        match self.socket.send_to(packet.encode().as_bytes(), self.target) {
            Ok(_) => {
                self.sent += 1;
                None
            }
            Err(e) => {
                self.failed += 1;
                self.last_error = Some(e.kind());
                self.last_error_text = Some(short_error(&e));
                (self.failed == 1).then_some(e)
            }
        }
    }
}

/// Parses an IPv4 board address (or 255.255.255.255 for broadcast).
pub fn target(host: &str, port: u16) -> anyhow::Result<SocketAddr> {
    let ip: std::net::Ipv4Addr = host
        .parse()
        .with_context(|| format!("not an IPv4 address: {host}"))?;
    Ok(SocketAddr::from((super::broadcast::resolve(ip), port)))
}

/// "No route to host (os error 65)" → "No route to host".
pub fn short_error(e: &io::Error) -> String {
    let s = e.to_string();
    match s.find(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// macOS reports a blocked Local Network permission as EHOSTUNREACH.
pub fn is_local_network_block(e: &io::Error) -> bool {
    e.raw_os_error() == Some(65)
}
