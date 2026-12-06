//! Synthetic-audio tests for the bass detector: a 55 Hz kick every 500 ms
//! over a 1 kHz "vocal" tone and white noise.

use bass_led::config::Settings;
use bass_led::dsp::detector::{Detector, HOP};

const SR: f64 = 24_000.0;

/// Small deterministic noise source (xorshift), so the tests never flake.
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// Returns (hits while kicks play, hits after `kick_until`).
fn run(kick_until: f64, noise_amp: f64, seconds: f64, seed: u64) -> (usize, usize) {
    let s = Settings::default();
    let mut det = Detector::new(SR);
    let mut noise = Noise(seed);
    let mut hits = Vec::new();
    let mut t = 0usize;
    let mut chunk = Vec::with_capacity(480);
    for n in 0..(SR * seconds) as usize {
        let time = n as f64 / SR;
        let since = time % 0.5;
        let kick = if time < kick_until {
            0.6 * (-since * 18.0).exp() * (2.0 * std::f64::consts::PI * 55.0 * time).sin()
        } else {
            0.0
        };
        let other =
            0.2 * (2.0 * std::f64::consts::PI * 1000.0 * time).sin() + noise_amp * noise.next();
        chunk.push((kick + other) as f32);
        if chunk.len() == 480 {
            for f in det.process(&chunk, &s) {
                if f.hit {
                    hits.push(t as f64 / SR);
                }
                t += HOP;
            }
            chunk.clear();
        }
    }
    let before = hits.iter().filter(|&&h| h < kick_until).count();
    (before, hits.len() - before)
}

#[test]
fn catches_every_kick() {
    assert_eq!(run(8.0, 0.15, 8.0, 1), (16, 0));
}

#[test]
fn quiet_during_breakdown() {
    assert_eq!(run(4.0, 0.15, 8.0, 2), (8, 0));
}

#[test]
fn catches_kicks_under_loud_noise() {
    assert_eq!(run(8.0, 0.4, 8.0, 3), (16, 0));
}

#[test]
fn hits_are_on_the_beat() {
    // Every hit should land within 30 ms after a kick starts.
    let s = Settings::default();
    let mut det = Detector::new(SR);
    let mut t = 0usize;
    let mut chunk = Vec::new();
    for n in 0..(SR * 4.0) as usize {
        let time = n as f64 / SR;
        let since = time % 0.5;
        let kick = 0.6 * (-since * 18.0).exp() * (2.0 * std::f64::consts::PI * 55.0 * time).sin();
        chunk.push(kick as f32);
        if chunk.len() == 480 {
            for f in det.process(&chunk, &s) {
                if f.hit {
                    let at = t as f64 / SR;
                    let offset = at % 0.5;
                    assert!(
                        offset < 0.03,
                        "hit at {at:.3}s is {offset:.3}s after the kick"
                    );
                }
                t += HOP;
            }
            chunk.clear();
        }
    }
}

#[test]
fn silence_gives_no_level_and_no_hits() {
    let s = Settings::default();
    let mut det = Detector::new(SR);
    let frames = det.process(&vec![0.0; 24_000], &s);
    assert!(!frames.is_empty());
    assert!(frames.iter().all(|f| f.level == 0 && !f.hit));
}
