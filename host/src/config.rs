//! Tunable settings, shared by the CLI, the audio engine and the TUI.

use std::fmt;

use clap::{Args, ValueEnum};

/// What the LED does with the bass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    /// Flash on each hit, then fade.
    Pulse,
    /// Glow follows the bass level.
    Level,
    /// Glow plus flashes.
    Both,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Mode::Both => Mode::Pulse,
            Mode::Pulse => Mode::Level,
            Mode::Level => Mode::Both,
        }
    }

    pub fn prev(self) -> Self {
        self.next().next()
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Mode::Pulse => "pulse",
            Mode::Level => "level",
            Mode::Both => "both",
        })
    }
}

/// `--host` value meaning "find the board on the network".
pub const AUTO: &str = "auto";
/// Sends to every board on the network.
pub const BROADCAST: &str = "255.255.255.255";

/// Options for the dashboard (also the defaults when no subcommand is given).
#[derive(Clone, Debug, Args)]
pub struct Settings {
    /// Board IP, "auto" to find it on the network, or 255.255.255.255 for every board
    #[arg(long, default_value = AUTO)]
    pub host: String,

    /// UDP port the board listens on
    #[arg(long, default_value_t = 4210)]
    pub port: u16,

    /// Bass range start (Hz)
    #[arg(long = "low", default_value_t = 40.0)]
    pub low_hz: f64,

    /// Bass range end (Hz)
    #[arg(long = "high", default_value_t = 150.0)]
    pub high_hz: f64,

    /// Hit when bass > this × recent average
    #[arg(long, default_value_t = 1.4)]
    pub sensitivity: f64,

    /// Minimum time between hits (ms)
    #[arg(long = "cooldown", default_value_t = 120.0)]
    pub cooldown_ms: f64,

    /// Flash fade-out time (ms)
    #[arg(long = "fade", default_value_t = 150)]
    pub fade_ms: u32,

    /// Delay the LED to match Bluetooth audio (ms)
    #[arg(long = "delay", default_value_t = 200.0)]
    pub delay_ms: f64,

    /// What the LED does with the bass
    #[arg(long, value_enum, default_value_t = Mode::Both)]
    pub mode: Mode,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            host: AUTO.into(),
            port: 4210,
            low_hz: 40.0,
            high_hz: 150.0,
            sensitivity: 1.4,
            cooldown_ms: 120.0,
            fade_ms: 150,
            delay_ms: 200.0,
            mode: Mode::Both,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.low_hz < self.high_hz, "--low must be below --high");
        anyhow::ensure!(self.low_hz >= 10.0, "--low must be at least 10 Hz");
        anyhow::ensure!(
            self.host == AUTO || self.host.parse::<std::net::Ipv4Addr>().is_ok(),
            "--host must be an IPv4 address or \"auto\", not {:?}",
            self.host
        );
        Ok(())
    }
}
