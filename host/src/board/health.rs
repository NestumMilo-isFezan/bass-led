//! The board's reply to `?health` (see firmware/main.py).

use serde::{Deserialize, Serialize};

/// Every field is optional, so replies from older firmware still parse;
/// fields this host doesn't know are ignored.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Health {
    /// "bass-led" when our firmware is running.
    pub app: String,
    /// Our firmware version (FW_VERSION).
    pub fw: String,
    /// MicroPython version.
    pub mpy: String,
    pub ip: String,
    pub mac: String,
    /// Wi-Fi signal in dBm (closer to 0 is stronger).
    pub rssi: Option<i32>,
    pub uptime_s: u64,
    pub free_mem: u64,
    /// LED packets received since the board started.
    pub packets: u64,
    pub hits: u64,
    /// Milliseconds since the last LED packet, if any arrived.
    pub idle_ms: Option<u64>,
    /// Why the board last restarted (firmware 0.3.0 and later).
    pub reset: Option<String>,
}

impl Health {
    /// Parses a reply. Any device on the network can answer, so every text
    /// field is cleaned of control characters (terminal escape codes) and
    /// cut to a sane length before it can reach the screen.
    pub fn parse(bytes: &[u8]) -> anyhow::Result<Health> {
        let mut h: Health = serde_json::from_slice(bytes)?;
        for field in [&mut h.app, &mut h.fw, &mut h.mpy, &mut h.ip, &mut h.mac] {
            *field = clean(field);
        }
        if let Some(r) = h.reset.as_mut() {
            *r = clean(r);
        }
        Ok(h)
    }

    pub fn is_bass_led(&self) -> bool {
        self.app == "bass-led"
    }

    /// 0-4 bars and a word for the Wi-Fi signal.
    pub fn signal(&self) -> Option<(u8, &'static str)> {
        self.rssi.map(|r| match r {
            r if r >= -55 => (4, "strong"),
            r if r >= -67 => (3, "good"),
            r if r >= -75 => (2, "fair"),
            _ => (1, "weak"),
        })
    }
}

/// Drops control characters (ESC, CR, C1 codes, ...) and keeps at most 40 characters.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(40).collect()
}

/// "▂▄▆█" with the missing bars dimmed by the caller; here just the filled part.
pub fn bars(n: u8) -> String {
    ["▂", "▄", "▆", "█"]
        .iter()
        .take(n as usize)
        .copied()
        .collect()
}

/// 45 → "45s", 724 → "12m 04s", 11100 → "3h 05m", 200000 → "2d 07h".
pub fn duration(secs: u64) -> String {
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s if s < 86_400 => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
        s => format!("{}d {:02}h", s / 86_400, s % 86_400 / 3600),
    }
}

/// 30688 → "30.0 KB".
pub fn kilobytes(bytes: u64) -> String {
    format!("{:.1} KB", bytes as f64 / 1024.0)
}

/// Plain-text lines for the `health` command.
pub fn summary(h: &Health) -> Vec<String> {
    let mut lines = vec![];
    if h.is_bass_led() {
        lines.push(format!(
            "bass-led firmware {}  ·  MicroPython {}",
            h.fw, h.mpy
        ));
    } else {
        lines.push(format!("not bass-led firmware (app: {:?})", h.app));
    }
    lines.push(format!("ip        {}", h.ip));
    lines.push(format!("mac       {}", h.mac));
    if let (Some(r), Some((n, word))) = (h.rssi, h.signal()) {
        lines.push(format!("signal    {r} dBm  {}  {word}", bars(n)));
    }
    lines.push(format!("uptime    {}", duration(h.uptime_s)));
    if let Some(reset) = &h.reset {
        lines.push(format!("restart   {reset}"));
    }
    lines.push(format!("free mem  {}", kilobytes(h.free_mem)));
    let idle = match h.idle_ms {
        Some(ms) => format!("last {ms} ms ago"),
        None => "none yet".into(),
    };
    lines.push(format!(
        "packets   {} received, {} hits, {idle}",
        h.packets, h.hits
    ));
    lines
}
