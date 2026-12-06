//! The editable settings shown on the Capture and Board screens.

use crate::config::Settings;
use crate::net::sender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Sensitivity,
    Low,
    High,
    Cooldown,
    Host,
    Port,
    Mode,
    Fade,
    Delay,
    /// Not a setting: Enter searches the network for boards.
    Find,
}

impl Field {
    /// How bass hits are found in the audio.
    pub const CAPTURE: [Field; 4] = [Field::Sensitivity, Field::Low, Field::High, Field::Cooldown];

    /// Where packets go and what the LED does with them.
    pub const BOARD: [Field; 6] = [
        Field::Host,
        Field::Port,
        Field::Mode,
        Field::Fade,
        Field::Delay,
        Field::Find,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Field::Sensitivity => "Sensitivity",
            Field::Low => "Bass from",
            Field::High => "Bass to",
            Field::Cooldown => "Cooldown",
            Field::Host => "Board IP",
            Field::Port => "UDP port",
            Field::Mode => "LED mode",
            Field::Fade => "Fade",
            Field::Delay => "Delay",
            Field::Find => "Find boards",
        }
    }

    pub fn value(self, s: &Settings) -> String {
        match self {
            Field::Sensitivity => format!("{:.2}×", s.sensitivity),
            Field::Low => format!("{:.0} Hz", s.low_hz),
            Field::High => format!("{:.0} Hz", s.high_hz),
            Field::Cooldown => format!("{:.0} ms", s.cooldown_ms),
            Field::Host => s.host.clone(),
            Field::Port => s.port.to_string(),
            Field::Mode => s.mode.to_string(),
            Field::Fade => format!("{} ms", s.fade_ms),
            Field::Delay => format!("{:.0} ms", s.delay_ms),
            Field::Find => "↵".into(),
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Field::Sensitivity => "hit when bass > this × recent average",
            Field::Low => "lowest frequency counted as bass",
            Field::High => "highest frequency counted as bass",
            Field::Cooldown => "minimum time between two hits",
            Field::Host => "enter to type · 255.255.255.255 = every board",
            Field::Port => "enter to type · must match the firmware",
            Field::Mode => "pulse: flash · level: glow · both",
            Field::Fade => "how long a flash takes to fade out",
            Field::Delay => "hold LED back to match Bluetooth audio",
            Field::Find => "enter to search the network and pick a board",
        }
    }

    /// Typed in with Enter instead of stepped with ←→.
    pub fn is_text(self) -> bool {
        matches!(self, Field::Host | Field::Port)
    }

    /// Change the setting one step in direction `dir` (+1 or -1).
    pub fn adjust(self, s: &mut Settings, dir: i32) {
        let d = f64::from(dir);
        match self {
            Field::Sensitivity => s.sensitivity = (s.sensitivity + 0.05 * d).clamp(1.0, 5.0),
            Field::Low => s.low_hz = (s.low_hz + 5.0 * d).clamp(20.0, s.high_hz - 10.0),
            Field::High => s.high_hz = (s.high_hz + 10.0 * d).clamp(s.low_hz + 10.0, 400.0),
            Field::Cooldown => s.cooldown_ms = (s.cooldown_ms + 10.0 * d).clamp(30.0, 1000.0),
            Field::Host | Field::Port | Field::Find => {}
            Field::Mode => {
                s.mode = if dir > 0 {
                    s.mode.next()
                } else {
                    s.mode.prev()
                }
            }
            Field::Fade => {
                s.fade_ms = (s.fade_ms as i64 + 10 * i64::from(dir)).clamp(10, 1000) as u32
            }
            Field::Delay => s.delay_ms = (s.delay_ms + 10.0 * d).clamp(0.0, 1000.0),
        }
    }

    /// Applies typed text to a text field. Leaves `s` unchanged on error.
    pub fn set_text(self, s: &mut Settings, text: &str) -> Result<(), String> {
        let text = text.trim();
        match self {
            Field::Host => {
                sender::target(text, s.port).map_err(|e| e.to_string())?;
                s.host = text.to_string();
            }
            Field::Port => {
                s.port = match text.parse::<u16>() {
                    Ok(p) if p > 0 => p,
                    _ => return Err(format!("not a port (1-65535): {text}")),
                };
            }
            _ => {}
        }
        Ok(())
    }

    /// Puts this setting back to its value in `start`.
    pub fn reset(self, s: &mut Settings, start: &Settings) {
        match self {
            Field::Sensitivity => s.sensitivity = start.sensitivity,
            Field::Low => s.low_hz = start.low_hz,
            Field::High => s.high_hz = start.high_hz,
            Field::Cooldown => s.cooldown_ms = start.cooldown_ms,
            Field::Host => s.host = start.host.clone(),
            Field::Port => s.port = start.port,
            Field::Mode => s.mode = start.mode,
            Field::Fade => s.fade_ms = start.fade_ms,
            Field::Delay => s.delay_ms = start.delay_ms,
            Field::Find => {}
        }
    }
}
