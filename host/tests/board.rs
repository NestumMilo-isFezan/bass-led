//! Health replies, the monitor's tracking, and talking to a fake board.

use std::net::{SocketAddr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use bass_led::board::client;
use bass_led::board::health::{self, Health};
use bass_led::board::monitor::{OFFLINE_AFTER, State, Tracker};

/// A real reply from firmware 0.3.0.
const REPLY: &str = r#"{"ip": "10.211.43.179", "mpy": "1.29.0", "rssi": -37, "packets": 95,
    "idle_ms": 5, "reset": "soft", "mac": "40:f5:20:0c:ed:65", "hits": 1, "app": "bass-led",
    "fw": "0.3.0", "uptime_s": 1, "free_mem": 30688}"#;

#[test]
fn parses_a_real_reply() {
    let h = Health::parse(REPLY.as_bytes()).unwrap();
    assert!(h.is_bass_led());
    assert_eq!(h.fw, "0.3.0");
    assert_eq!(h.rssi, Some(-37));
    assert_eq!(h.reset.as_deref(), Some("soft"));
    assert_eq!(h.signal(), Some((4, "strong")));
}

#[test]
fn parses_older_firmware_without_reset() {
    let h = Health::parse(br#"{"app": "bass-led", "fw": "0.2.0", "idle_ms": null}"#).unwrap();
    assert_eq!(h.fw, "0.2.0");
    assert_eq!(h.reset, None);
    assert_eq!(h.idle_ms, None);
}

#[test]
fn ignores_fields_it_does_not_know() {
    let h = Health::parse(br#"{"app": "bass-led", "temperature": 41}"#).unwrap();
    assert!(h.is_bass_led());
}

#[test]
fn rejects_garbage() {
    assert!(Health::parse(b"96,1,150").is_err());
    assert!(Health::parse(b"").is_err());
    assert!(Health::parse(b"[1,2]").is_err());
}

#[test]
fn spots_other_firmware() {
    let h = Health::parse(br#"{"app": "something-else"}"#).unwrap();
    assert!(!h.is_bass_led());
}

#[test]
fn formats_durations() {
    assert_eq!(health::duration(45), "45s");
    assert_eq!(health::duration(724), "12m 04s");
    assert_eq!(health::duration(11_100), "3h 05m");
    assert_eq!(health::duration(200_000), "2d 07h");
}

fn reply(uptime_s: u64, packets: u64) -> Option<Health> {
    Some(Health {
        app: "bass-led".into(),
        uptime_s,
        packets,
        ..Health::default()
    })
}

#[test]
fn goes_offline_after_missed_replies() {
    let mut t = Tracker::default();
    let now = Instant::now();
    t.update(now, reply(10, 0), 0);
    assert_eq!(t.status.state, State::Online);
    for _ in 1..OFFLINE_AFTER {
        t.update(now, None, 0);
        assert_eq!(
            t.status.state,
            State::Online,
            "one lost reply is not offline"
        );
    }
    t.update(now, None, 0);
    assert_eq!(t.status.state, State::Offline);
    t.update(now, reply(16, 0), 0);
    assert_eq!(t.status.state, State::Online);
}

#[test]
fn counts_restarts_from_uptime() {
    let mut t = Tracker::default();
    let now = Instant::now();
    t.update(now, reply(100, 500), 500);
    t.update(now, reply(102, 600), 600);
    assert_eq!(t.status.restarts, 0);
    t.update(now, reply(3, 10), 700);
    assert_eq!(t.status.restarts, 1);
    t.update(now, reply(5, 110), 800);
    assert_eq!(t.status.restarts, 1);
}

#[test]
fn works_out_delivery() {
    let mut t = Tracker::default();
    let now = Instant::now();
    t.update(now, reply(10, 1000), 2000);
    assert_eq!(t.status.delivered, None, "needs two polls");
    t.update(now, reply(12, 1090), 2100); // 90 of 100 arrived
    assert!((t.status.delivered.unwrap() - 0.9).abs() < 1e-9);
    t.update(now, reply(14, 1190), 2200);
    assert!((t.status.delivered.unwrap() - 1.0).abs() < 1e-9);
}

#[test]
fn notices_nothing_arriving() {
    // The "0 packets" problem: the host sends, the board gets nothing.
    let mut t = Tracker::default();
    let now = Instant::now();
    t.update(now, reply(10, 0), 0);
    t.update(now, reply(12, 0), 180);
    assert_eq!(t.status.delivered, Some(0.0));
}

#[test]
fn delivery_starts_over_after_a_restart() {
    let mut t = Tracker::default();
    let now = Instant::now();
    t.update(now, reply(100, 5000), 5000);
    t.update(now, reply(2, 40), 5200); // restarted: packets went back to 40
    t.update(now, reply(4, 220), 5400);
    assert!((t.status.delivered.unwrap() - 0.9).abs() < 1e-9);
}

#[test]
fn broadcast_has_no_single_board() {
    let mut t = Tracker::default();
    t.broadcast();
    assert_eq!(t.status.state, State::Broadcast);
}

/// A board on localhost that answers health requests `times` times.
fn fake_board(times: usize) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    thread::spawn(move || {
        let mut buf = [0u8; 64];
        for _ in 0..times {
            let (n, from) = socket.recv_from(&mut buf).unwrap();
            if &buf[..n] == client::REQUEST {
                socket.send_to(REPLY.as_bytes(), from).unwrap();
            }
        }
    });
    addr
}

#[test]
fn asks_a_board() {
    let addr = fake_board(1);
    let h = client::ask(addr, Duration::from_secs(2)).unwrap();
    assert_eq!(h.fw, "0.3.0");
}

#[test]
fn ask_times_out_when_nobody_answers() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = silent.local_addr().unwrap();
    let start = Instant::now();
    assert!(client::ask(addr, Duration::from_millis(200)).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn discovers_a_board() {
    let addr = fake_board(1);
    let found = client::discover_at(&[addr], Duration::from_millis(300)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].addr, addr);
    assert!(found[0].health.is_bass_led());
}

#[test]
fn discover_lists_each_board_once() {
    // The fake board answers all three requests; it must still be one row.
    let addr = fake_board(3);
    let found = client::discover_at(&[addr], Duration::from_millis(400)).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn lists_the_other_hosts_on_a_subnet() {
    use bass_led::net::broadcast::Subnet;
    let s = Subnet {
        ip: "10.211.43.254".parse().unwrap(),
        prefix: 24,
        broadcast: "10.211.43.255".parse().unwrap(),
    };
    let hosts = s.hosts();
    assert_eq!(hosts.len(), 253, "254 hosts minus this Mac");
    assert_eq!(hosts[0].to_string(), "10.211.43.1");
    assert!(!hosts.contains(&s.ip));
    assert!(!hosts.contains(&s.broadcast));
    let big = Subnet { prefix: 16, ..s };
    assert!(big.hosts().is_empty(), "too big to ask one by one");
}

#[test]
fn strips_terminal_escapes_from_replies() {
    let h = Health::parse(
        br#"{"app": "bass-led", "fw": "0.3.0\u001b[2J\u001b]0;pwned\u0007", "mac": "aa\r\nbb"}"#,
    )
    .unwrap();
    assert_eq!(h.fw, "0.3.0[2J]0;pwned");
    assert_eq!(h.mac, "aabb");
    assert!(h.fw.chars().all(|c| !c.is_control()));
}

#[test]
fn cuts_very_long_fields() {
    let long = "x".repeat(5000);
    let h = Health::parse(format!(r#"{{"fw": "{long}"}}"#).as_bytes()).unwrap();
    assert_eq!(h.fw.len(), 40);
}
