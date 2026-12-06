//! A small fixed spectrum (25-270 Hz) for the dashboard.

use super::Probe;

/// Frequencies shown as bars.
pub const BARS_HZ: [f64; 12] = [
    25.0, 35.0, 45.0, 55.0, 65.0, 80.0, 100.0, 120.0, 150.0, 180.0, 220.0, 270.0,
];

pub struct Spectrum {
    probes: Vec<Probe>,
    /// Latest bar heights, 0-1 (-50 dBFS to -5 dBFS).
    pub bars: [f32; BARS_HZ.len()],
}

impl Spectrum {
    pub fn new(sample_rate: f64, window: &[f32]) -> Spectrum {
        Spectrum {
            probes: BARS_HZ
                .iter()
                .map(|&hz| Probe::new(hz, sample_rate, window))
                .collect(),
            bars: [0.0; BARS_HZ.len()],
        }
    }

    pub fn update(&mut self, frame: &[f32], window_gain: f32) {
        for (bar, probe) in self.bars.iter_mut().zip(&self.probes) {
            let db = 20.0 * probe.amplitude(frame, window_gain).max(1e-6).log10();
            *bar = ((db + 50.0) / 45.0).clamp(0.0, 1.0);
        }
    }
}
