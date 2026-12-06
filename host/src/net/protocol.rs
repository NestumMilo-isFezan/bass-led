//! The LED packet the board understands (see firmware/main.py).
//!
//! One UDP datagram per frame, ASCII: `<level>,<pulse>,<fade_ms>`, e.g. `96,1,150`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedPacket {
    /// Bass amount now, 0-255 (soft glow).
    pub level: u8,
    /// A bass hit: flash to full brightness.
    pub pulse: bool,
    /// Flash fade-out time.
    pub fade_ms: u32,
}

impl LedPacket {
    pub fn encode(&self) -> String {
        format!("{},{},{}", self.level, u8::from(self.pulse), self.fade_ms)
    }

    pub fn decode(s: &str) -> Option<LedPacket> {
        let mut parts = s.trim().split(',');
        let level = parts.next()?.parse().ok()?;
        let pulse = match parts.next() {
            Some("1") => true,
            Some("0") | None => false,
            Some(_) => return None,
        };
        let fade_ms = match parts.next() {
            Some(v) => v.parse().ok()?,
            None => 150,
        };
        Some(LedPacket {
            level,
            pulse,
            fade_ms,
        })
    }
}
