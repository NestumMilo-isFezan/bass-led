//! Asking boards for their health over UDP.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::Context;

use super::health::Health;
use crate::net::broadcast;

pub const REQUEST: &[u8] = b"?health";
/// How long `ask` waits for one board.
pub const ASK_TIMEOUT: Duration = Duration::from_millis(500);
/// How long `discover` listens for replies.
pub const DISCOVER_WAIT: Duration = Duration::from_millis(1500);

/// A board that answered `discover`.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub addr: SocketAddr,
    pub health: Health,
}

/// A fresh socket per request, so a late reply to an earlier request can
/// never be mistaken for this one.
fn socket(timeout: Duration) -> anyhow::Result<UdpSocket> {
    let socket = UdpSocket::bind("0.0.0.0:0").context("could not open a UDP socket")?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(timeout))?;
    Ok(socket)
}

/// Asks one board for its health.
pub fn ask(addr: SocketAddr, timeout: Duration) -> anyhow::Result<Health> {
    let socket = socket(timeout)?;
    socket
        .send_to(REQUEST, addr)
        .with_context(|| format!("could not reach {addr}"))?;
    let mut buf = [0u8; 1024];
    loop {
        let (n, from) = socket.recv_from(&mut buf).map_err(|e| {
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) {
                anyhow::anyhow!(
                    "no reply from {addr} within {} ms; is it powered and on 2.4 GHz Wi-Fi?",
                    timeout.as_millis()
                )
            } else {
                anyhow::Error::new(e).context(format!("no reply from {addr}"))
            }
        })?;
        if from.ip() == addr.ip() {
            return Health::parse(&buf[..n]).context("the reply is not a bass-led health reply");
        }
    }
}

/// Finds boards on every local network. Broadcasts are tried a few times,
/// and every address on small subnets (/22 or smaller) is also asked
/// directly once, because many routers throttle or drop broadcasts.
pub fn discover(port: u16) -> anyhow::Result<Vec<Found>> {
    let mut broadcasts: Vec<SocketAddr> = broadcast::local()
        .into_iter()
        .map(|ip| SocketAddr::from((ip, port)))
        .collect();
    broadcasts.push(SocketAddr::from((Ipv4Addr::BROADCAST, port)));
    let hosts: Vec<SocketAddr> = broadcast::subnets()
        .iter()
        .flat_map(|s| s.hosts())
        .map(|ip| SocketAddr::from((ip, port)))
        .collect();
    search(&broadcasts, &hosts, DISCOVER_WAIT)
}

/// Times each broadcast is sent during a search. Broadcasts over Wi-Fi get
/// lost, so one is not enough.
pub const DISCOVER_TRIES: u32 = 3;

/// Asks each of `targets` a few times across `wait` (see `search`).
pub fn discover_at(targets: &[SocketAddr], wait: Duration) -> anyhow::Result<Vec<Found>> {
    search(targets, &[], wait)
}

/// Sends a health request to each of `repeat` a few times across `wait`, and
/// to each of `once` one time, then collects every reply. Boards are listed
/// once each, sorted by address.
fn search(
    repeat: &[SocketAddr],
    once: &[SocketAddr],
    wait: Duration,
) -> anyhow::Result<Vec<Found>> {
    let socket = socket(Duration::from_millis(50))?;
    let send = |targets: &[SocketAddr]| -> anyhow::Result<()> {
        let mut last_err = None;
        let mut sent = 0;
        for target in targets {
            match socket.send_to(REQUEST, target) {
                Ok(_) => sent += 1,
                Err(e) => last_err = Some((*target, e)),
            }
        }
        match last_err {
            Some((target, e)) if sent == 0 => {
                Err(e).with_context(|| format!("could not send to {target}"))
            }
            _ => Ok(()),
        }
    };
    if !once.is_empty() {
        // Some addresses may refuse (no such host); that's expected.
        let _ = send(once);
    }
    let start = Instant::now();
    let mut sends = 0;
    let deadline = Instant::now() + wait;
    let mut found = BTreeMap::new();
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        if sends < DISCOVER_TRIES && start.elapsed() >= wait * sends / DISCOVER_TRIES {
            send(repeat)?;
            sends += 1;
        }
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Ok(health) = Health::parse(&buf[..n]) {
                    found.insert(from, health);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(e).context("could not read replies"),
        }
    }
    Ok(found
        .into_iter()
        .map(|(addr, health)| Found { addr, health })
        .collect())
}
