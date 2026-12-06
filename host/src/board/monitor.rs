//! Polls the current board for its health and keeps a running picture of it:
//! online or not, how many LED packets arrive, and whether it restarted.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::client;
use super::health::Health;
use crate::config::Settings;
use crate::engine::{Control, Live, Shared};
use crate::net::broadcast;

pub const POLL_EVERY: Duration = Duration::from_secs(2);
/// Missed replies in a row before the board counts as offline.
pub const OFFLINE_AFTER: u32 = 3;
/// Delivery is only worked out once this many packets were sent in a window.
const MIN_SENT: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Packets go to every board (255.255.255.255), so there is no one board to ask.
    Broadcast,
    /// No reply yet, but not enough misses to call it offline.
    Checking,
    Online,
    Offline,
}

/// What the TUI shows about the board.
#[derive(Clone, Debug)]
pub struct BoardStatus {
    pub state: State,
    pub health: Option<Health>,
    pub last_reply: Option<Instant>,
    /// Restarts seen while bass-led was running.
    pub restarts: u32,
    /// Share of LED packets that reached the board in the last window, 0-1.
    pub delivered: Option<f64>,
}

impl Default for BoardStatus {
    fn default() -> Self {
        BoardStatus {
            state: State::Checking,
            health: None,
            last_reply: None,
            restarts: 0,
            delivered: None,
        }
    }
}

/// Turns a series of poll results into a `BoardStatus`.
#[derive(Debug, Default)]
pub struct Tracker {
    pub status: BoardStatus,
    missed: u32,
    /// (packets the board had, packets the host had sent) at the window start.
    base: Option<(u64, u64)>,
}

impl Tracker {
    /// Starts over, for example after switching to another board.
    pub fn reset(&mut self) {
        *self = Tracker::default();
    }

    pub fn broadcast(&mut self) {
        self.reset();
        self.status.state = State::Broadcast;
    }

    /// One poll: the reply (if any) and how many packets the host has sent.
    pub fn update(&mut self, now: Instant, reply: Option<Health>, host_sent: u64) {
        let Some(h) = reply else {
            self.missed += 1;
            if self.missed >= OFFLINE_AFTER {
                self.status.state = State::Offline;
                self.status.delivered = None;
            }
            return;
        };
        self.missed = 0;
        self.status.state = State::Online;
        self.status.last_reply = Some(now);

        if let Some(prev) = &self.status.health
            && h.uptime_s < prev.uptime_s
        {
            self.status.restarts += 1;
            self.base = None; // the board's packet count started over
        }

        match self.base {
            Some((board0, host0)) if h.packets >= board0 && host_sent >= host0 => {
                let sent = host_sent - host0;
                if sent >= MIN_SENT {
                    let got = h.packets - board0;
                    self.status.delivered = Some((got as f64 / sent as f64).min(1.0));
                    self.base = Some((h.packets, host_sent));
                }
            }
            _ => self.base = Some((h.packets, host_sent)),
        }
        self.status.health = Some(h);
    }
}

/// Starts the monitor thread. It follows the Board IP setting and stops when
/// `control.running` is cleared.
pub fn spawn(
    settings: Shared<Settings>,
    live: Shared<Live>,
    board: Shared<BoardStatus>,
    control: Arc<Control>,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("bass-led-monitor".into())
        .spawn(move || {
            let mut tracker = Tracker::default();
            let mut target: Option<SocketAddr> = None;
            let mut next = Instant::now();
            while control.running.load(Ordering::Relaxed) {
                if Instant::now() < next {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                next = Instant::now() + POLL_EVERY;

                let (host, port) = {
                    let s = settings.lock().unwrap();
                    (s.host.clone(), s.port)
                };
                let Ok(ip) = host.parse::<Ipv4Addr>() else {
                    continue;
                };
                let addr = SocketAddr::from((ip, port));
                if target != Some(addr) {
                    target = Some(addr);
                    tracker.reset();
                }
                if broadcast::is_broadcast(ip) {
                    tracker.broadcast();
                } else {
                    let reply = client::ask(addr, client::ASK_TIMEOUT).ok();
                    let sent = live.lock().unwrap().sent;
                    tracker.update(Instant::now(), reply, sent);
                }
                *board.lock().unwrap() = tracker.status.clone();
            }
        })
        .expect("could not start monitor thread")
}
