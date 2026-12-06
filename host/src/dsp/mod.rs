pub mod detector;
pub mod spectrum;

/// A DFT probe at one frequency: windowed cos/sin tables for a fixed window size.
/// Probing a handful of frequencies is cheaper than a full FFT for the bass range.
pub struct Probe {
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Probe {
    pub fn new(hz: f64, sample_rate: f64, window: &[f32]) -> Probe {
        let w = 2.0 * std::f64::consts::PI * hz / sample_rate;
        let (cos, sin) = window
            .iter()
            .enumerate()
            .map(|(n, &win)| {
                let a = w * n as f64;
                (a.cos() as f32 * win, a.sin() as f32 * win)
            })
            .unzip();
        Probe { cos, sin }
    }

    /// Amplitude (0-1 for a full-scale sine) of `frame` at this probe's frequency.
    pub fn amplitude(&self, frame: &[f32], window_gain: f32) -> f32 {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for ((x, c), s) in frame.iter().zip(&self.cos).zip(&self.sin) {
            re += x * c;
            im += x * s;
        }
        2.0 * (re * re + im * im).sqrt() / window_gain
    }
}

/// Periodic Hann window (same as vDSP's `hanningDenormalized`).
pub fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos())) as f32)
        .collect()
}
