//! The editable settings shown in the dashboard's Settings list.

use crate::config::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Sensitivity,
    Low,
    High,
    Cooldown,
    Fade,
    Delay,
    Mode,
}

impl Field {
    pub const ALL: [Field; 7] = [
        Field::Sensitivity,
        Field::Low,
        Field::High,
        Field::Cooldown,
        Field::Fade,
        Field::Delay,
        Field::Mode,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Field::Sensitivity => "Sensitivity",
            Field::Low => "Bass from",
            Field::High => "Bass to",
            Field::Cooldown => "Cooldown",
            Field::Fade => "Fade",
            Field::Delay => "Delay",
            Field::Mode => "Mode",
        }
    }

    pub fn value(self, s: &Settings) -> String {
        match self {
            Field::Sensitivity => format!("{:.2}×", s.sensitivity),
            Field::Low => format!("{:.0} Hz", s.low_hz),
            Field::High => format!("{:.0} Hz", s.high_hz),
            Field::Cooldown => format!("{:.0} ms", s.cooldown_ms),
            Field::Fade => format!("{} ms", s.fade_ms),
            Field::Delay => format!("{:.0} ms", s.delay_ms),
            Field::Mode => s.mode.to_string(),
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Field::Sensitivity => "hit when bass > this × recent average",
            Field::Low => "lowest frequency counted as bass",
            Field::High => "highest frequency counted as bass",
            Field::Cooldown => "minimum time between two hits",
            Field::Fade => "how long a flash takes to fade out",
            Field::Delay => "hold LED back to match Bluetooth audio",
            Field::Mode => "pulse: flash · level: glow · both",
        }
    }

    /// Change the setting one step in direction `dir` (+1 or -1).
    pub fn adjust(self, s: &mut Settings, dir: i32) {
        let d = f64::from(dir);
        match self {
            Field::Sensitivity => s.sensitivity = (s.sensitivity + 0.05 * d).clamp(1.0, 5.0),
            Field::Low => s.low_hz = (s.low_hz + 5.0 * d).clamp(20.0, s.high_hz - 10.0),
            Field::High => s.high_hz = (s.high_hz + 10.0 * d).clamp(s.low_hz + 10.0, 400.0),
            Field::Cooldown => s.cooldown_ms = (s.cooldown_ms + 10.0 * d).clamp(30.0, 1000.0),
            Field::Fade => {
                s.fade_ms = (s.fade_ms as i64 + 10 * i64::from(dir)).clamp(10, 1000) as u32
            }
            Field::Delay => s.delay_ms = (s.delay_ms + 10.0 * d).clamp(0.0, 1000.0),
            Field::Mode => {
                s.mode = if dir > 0 {
                    s.mode.next()
                } else {
                    s.mode.prev()
                }
            }
        }
    }
}
