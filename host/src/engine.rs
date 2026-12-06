//! The engine thread: audio samples in, bass frames out, LED packets sent on time.
//!
//! Audio arrives on ScreenCaptureKit's queue and is handed over through a
//! channel. This thread runs the detector, holds packets back by the delay
//! setting (to match Bluetooth audio), and updates the shared `Live` state the
//! TUI draws from.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{Mode, Settings};
use crate::dsp::detector::Detector;
use crate::dsp::spectrum::BARS_HZ;
use crate::net::protocol::LedPacket;
use crate::net::sender::{self, Sender};

/// History is sampled every few frames (~23 per second) so it spans a few seconds.
const HISTORY_EVERY: usize = 4;
pub const HISTORY_LEN: usize = 120;

/// What the dashboard shows. The engine writes it, the TUI reads it.
#[derive(Clone, Debug)]
pub struct Live {
    pub level: u8,
    pub total_hits: u64,
    pub last_hit: Option<Instant>,
    pub hit_times: VecDeque<Instant>,
    pub history: VecDeque<(u8, bool)>,
    pub spectrum: [f32; BARS_HZ.len()],
    pub sent: u64,
    pub failed: u64,
    pub last_error: Option<String>,
    pub message: Option<String>,
    pub audio_seen: bool,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            level: 0,
            total_hits: 0,
            last_hit: None,
            hit_times: VecDeque::new(),
            history: VecDeque::new(),
            spectrum: [0.0; BARS_HZ.len()],
            sent: 0,
            failed: 0,
            last_error: None,
            message: None,
            audio_seen: false,
        }
    }
}

impl Live {
    /// Rough tempo from the gaps between recent hits, folded into 70-180 BPM.
    pub fn bpm(&self) -> Option<u32> {
        let now = Instant::now();
        let recent: Vec<_> = self
            .hit_times
            .iter()
            .filter(|t| now.duration_since(**t) < Duration::from_secs(8))
            .collect();
        if recent.len() < 5 {
            return None;
        }
        let mut gaps: Vec<f64> = recent
            .windows(2)
            .map(|w| w[1].duration_since(*w[0]).as_secs_f64())
            .collect();
        gaps.sort_by(f64::total_cmp);
        let median = gaps[gaps.len() / 2];
        if median <= 0.0 {
            return None;
        }
        let mut bpm = 60.0 / median;
        while bpm < 70.0 {
            bpm *= 2.0;
        }
        while bpm > 180.0 {
            bpm /= 2.0;
        }
        Some(bpm.round() as u32)
    }

    pub fn flashing(&self, fade_ms: u32) -> bool {
        self.last_hit
            .is_some_and(|t| t.elapsed() < Duration::from_millis(fade_ms as u64))
    }
}

pub type Shared<T> = Arc<Mutex<T>>;

/// Switches the engine shares with the rest of the program.
#[derive(Debug, Default)]
pub struct Control {
    /// Audio is being captured and turned into LED packets.
    pub listening: AtomicBool,
    /// Cleared to make the engine turn the LED off and stop.
    pub running: AtomicBool,
    /// Set while searching for boards: LED packets are dropped, not sent, so
    /// the search request isn't lost among them.
    pub hold: AtomicBool,
}

impl Control {
    pub fn new() -> Arc<Control> {
        Arc::new(Control {
            listening: AtomicBool::new(false),
            running: AtomicBool::new(true),
            hold: AtomicBool::new(false),
        })
    }

    pub fn is_listening(&self) -> bool {
        self.listening.load(Ordering::Relaxed)
    }
}

/// Starts the engine thread. It turns the LED off and ends when
/// `control.running` is cleared or the audio channel closes.
pub fn spawn(
    rx: Receiver<Vec<f32>>,
    sample_rate: f64,
    settings: Shared<Settings>,
    live: Shared<Live>,
    control: Arc<Control>,
    mut sender: Sender,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("bass-led-engine".into())
        .spawn(move || {
            let mut detector = Detector::new(sample_rate);
            let mut queue: VecDeque<(Instant, LedPacket)> = VecDeque::new();
            let (mut pushed, mut push_level, mut push_hit) = (0usize, 0u8, false);
            let mut was_listening = false;
            let off = |sender: &mut Sender, fade_ms: u32| {
                sender.send(LedPacket {
                    level: 0,
                    pulse: false,
                    fade_ms,
                });
            };

            loop {
                if !control.running.load(Ordering::Relaxed) {
                    off(&mut sender, settings.lock().unwrap().fade_ms);
                    return;
                }

                // Follow target changes made in the Board screen.
                {
                    let s = settings.lock().unwrap();
                    if !sender.targets(&s.host, s.port)
                        && let Err(e) = sender.set_target(&s.host, s.port)
                    {
                        live.lock().unwrap().message = Some(format!("{e:#}"));
                    }
                }

                let listening = control.is_listening();
                if listening && !was_listening {
                    detector = Detector::new(sample_rate);
                } else if !listening && was_listening {
                    // Stopped: drop what is still delayed and turn the LED off now.
                    queue.clear();
                    off(&mut sender, settings.lock().unwrap().fade_ms);
                    let mut live = live.lock().unwrap();
                    live.level = 0;
                    live.spectrum = [0.0; BARS_HZ.len()];
                    live.sent = sender.sent;
                }
                was_listening = listening;

                // Wait for audio, but wake up in time for the next delayed packet.
                let wait = queue
                    .front()
                    .map(|(due, _)| due.saturating_duration_since(Instant::now()))
                    .unwrap_or(Duration::from_millis(50))
                    .min(Duration::from_millis(50));

                match rx.recv_timeout(wait) {
                    Ok(_) if !listening => {} // late buffers after a stop
                    Ok(samples) => {
                        let s = settings.lock().unwrap().clone();
                        let frames = detector.process(&samples, &s);
                        let due = Instant::now() + Duration::from_secs_f64(s.delay_ms / 1000.0);
                        let mut live = live.lock().unwrap();
                        live.audio_seen = true;
                        for f in &frames {
                            queue.push_back((
                                due,
                                LedPacket {
                                    level: if s.mode == Mode::Pulse { 0 } else { f.level },
                                    pulse: s.mode != Mode::Level && f.hit,
                                    fade_ms: s.fade_ms,
                                },
                            ));

                            live.level = f.level;
                            if f.hit {
                                let now = Instant::now();
                                live.total_hits += 1;
                                live.last_hit = Some(now);
                                live.hit_times.push_back(now);
                                if live.hit_times.len() > 32 {
                                    live.hit_times.pop_front();
                                }
                            }
                            push_level = push_level.max(f.level);
                            push_hit |= f.hit;
                            pushed += 1;
                            if pushed >= HISTORY_EVERY {
                                live.history.push_back((push_level, push_hit));
                                if live.history.len() > HISTORY_LEN {
                                    live.history.pop_front();
                                }
                                (pushed, push_level, push_hit) = (0, 0, false);
                            }
                        }
                        if !frames.is_empty() {
                            live.spectrum = detector.spectrum.bars;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        off(&mut sender, settings.lock().unwrap().fade_ms);
                        return;
                    }
                }

                // Send everything that is due.
                let now = Instant::now();
                let mut sent_any = false;
                while queue.front().is_some_and(|(due, _)| *due <= now) {
                    let (_, packet) = queue.pop_front().unwrap();
                    if control.hold.load(Ordering::Relaxed) {
                        continue;
                    }
                    if let Some(err) = sender.send(packet) {
                        let hint = if sender::is_local_network_block(&err) {
                            "macOS blocks local network: allow your terminal in Privacy & Security → Local Network"
                                .to_string()
                        } else {
                            format!("cannot send: {}", sender::short_error(&err))
                        };
                        live.lock().unwrap().message = Some(hint);
                    }
                    sent_any = true;
                }
                if sent_any {
                    let mut live = live.lock().unwrap();
                    live.sent = sender.sent;
                    live.failed = sender.failed;
                    live.last_error = sender.last_error_text.clone();
                }
            }
        })
        .expect("could not start engine thread")
}
