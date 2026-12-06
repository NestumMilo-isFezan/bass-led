//! Finds bass hits in a mono audio stream.
//!
//! Every `HOP` samples it takes the last `WINDOW` samples, measures the energy
//! between `low_hz` and `high_hz` (DFT probes every 10 Hz), and compares it to
//! the last second. A hit must be above silence, a jump over the recent
//! average, outside normal wobble, rising, and a real share of this song's
//! strongest bass. The last two stop steady noise from flickering the LED.

use super::spectrum::Spectrum;
use super::{Probe, hann};
use crate::config::Settings;

pub const WINDOW: usize = 1024;
pub const HOP: usize = 256;

/// Below this the music is treated as silence.
const NOISE_FLOOR: f32 = 1e-4;

/// One analysis step, about every 10 ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// Bass amount relative to the recent peak, 0-255.
    pub level: u8,
    /// A bass hit (kick) starts here.
    pub hit: bool,
}

pub struct Detector {
    sample_rate: f64,
    ring: Vec<f32>,
    ring_pos: usize,
    since_hop: usize,
    window: Vec<f32>,
    window_gain: f32,
    unrolled: Vec<f32>,

    band: (f64, f64),
    probes: Vec<Probe>,

    history: Vec<f32>,
    history_pos: usize,
    history_filled: usize,
    peak: f32,
    slow_peak: f32,
    previous: f32,
    samples_since_hit: usize,

    pub spectrum: Spectrum,
}

impl Detector {
    pub fn new(sample_rate: f64) -> Detector {
        let window = hann(WINDOW);
        let window_gain = window.iter().sum();
        let hops_per_second = (sample_rate as usize / HOP).max(8);
        let spectrum = Spectrum::new(sample_rate, &window);
        Detector {
            sample_rate,
            ring: vec![0.0; WINDOW],
            ring_pos: 0,
            since_hop: 0,
            window,
            window_gain,
            unrolled: vec![0.0; WINDOW],
            band: (-1.0, -1.0),
            probes: Vec::new(),
            history: vec![0.0; hops_per_second],
            history_pos: 0,
            history_filled: 0,
            peak: 1e-6,
            slow_peak: 1e-6,
            previous: 0.0,
            samples_since_hit: usize::MAX / 2,
            spectrum,
        }
    }

    /// Feed new samples; returns one Frame per completed hop.
    pub fn process(&mut self, samples: &[f32], s: &Settings) -> Vec<Frame> {
        if (s.low_hz, s.high_hz) != self.band {
            self.build_probes(s.low_hz, s.high_hz);
        }
        let mut frames = Vec::new();
        for &x in samples {
            self.ring[self.ring_pos] = x;
            self.ring_pos = (self.ring_pos + 1) % WINDOW;
            self.since_hop += 1;
            self.samples_since_hit = self.samples_since_hit.saturating_add(1);
            if self.since_hop == HOP {
                self.since_hop = 0;
                frames.push(self.analyse(s));
            }
        }
        frames
    }

    fn build_probes(&mut self, low: f64, high: f64) {
        self.band = (low, high);
        self.probes.clear();
        let mut f = low;
        while f <= high {
            self.probes
                .push(Probe::new(f, self.sample_rate, &self.window));
            f += 10.0;
        }
    }

    fn analyse(&mut self, s: &Settings) -> Frame {
        // Unroll the ring so the oldest sample is first.
        let (newer, older) = self.ring.split_at(self.ring_pos);
        self.unrolled[..older.len()].copy_from_slice(older);
        self.unrolled[older.len()..].copy_from_slice(newer);
        let frame = &self.unrolled;

        let mut energy: f32 = self
            .probes
            .iter()
            .map(|p| p.amplitude(frame, self.window_gain).powi(2))
            .sum();
        energy /= self.probes.len().max(1) as f32;

        self.spectrum.update(frame, self.window_gain);

        // Mean and spread of the last second.
        let past = &self.history[..self.history_filled];
        let average = if past.is_empty() {
            energy
        } else {
            past.iter().sum::<f32>() / past.len() as f32
        };
        let spread = if past.is_empty() {
            0.0
        } else {
            (past.iter().map(|e| (e - average).powi(2)).sum::<f32>() / past.len() as f32).sqrt()
        };
        self.history[self.history_pos] = energy;
        self.history_pos = (self.history_pos + 1) % self.history.len();
        self.history_filled = (self.history_filled + 1).min(self.history.len());

        // Slowly falling peaks: a fast one for the glow level, a slow one (~10 s)
        // that remembers how strong this song's kicks are.
        self.peak = energy.max(self.peak * 0.995).max(1e-6);
        self.slow_peak = energy.max(self.slow_peak * 0.999).max(1e-6);
        let level = ((energy / self.peak).sqrt() * 255.0).round().min(255.0) as u8;

        let cooldown = (s.cooldown_ms / 1000.0 * self.sample_rate) as usize;
        let hit = energy > NOISE_FLOOR
            && energy > s.sensitivity as f32 * average
            && energy > average + 2.5 * spread
            && energy > self.previous
            && energy > 0.2 * self.slow_peak
            && self.samples_since_hit >= cooldown;
        self.previous = energy;
        if hit {
            self.samples_since_hit = 0;
        }

        Frame {
            level: if energy > NOISE_FLOOR { level } else { 0 },
            hit,
        }
    }
}
