//! Starts and stops system audio capture while the program runs.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;

use crate::audio::capture::Capture;
use crate::engine::Control;

pub struct Listener {
    tx: SyncSender<Vec<f32>>,
    capture: Option<Capture>,
    control: Arc<Control>,
}

impl Listener {
    pub fn new(tx: SyncSender<Vec<f32>>, control: Arc<Control>) -> Listener {
        Listener {
            tx,
            capture: None,
            control,
        }
    }

    pub fn control(&self) -> &Arc<Control> {
        &self.control
    }

    pub fn is_on(&self) -> bool {
        self.capture.is_some()
    }

    /// Starts capturing (asks macOS for audio). Does nothing if already on.
    pub fn start(&mut self) -> anyhow::Result<()> {
        if self.capture.is_none() {
            self.capture = Some(Capture::start(self.tx.clone())?);
            self.control.listening.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Stops capturing; the engine then turns the LED off.
    pub fn stop(&mut self) {
        self.control.listening.store(false, Ordering::Relaxed);
        self.capture = None; // dropping it stops the stream
    }

    pub fn toggle(&mut self) -> anyhow::Result<()> {
        if self.is_on() {
            self.stop();
            Ok(())
        } else {
            self.start()
        }
    }
}
