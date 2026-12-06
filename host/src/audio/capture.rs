//! System audio capture with ScreenCaptureKit: everything the Mac plays
//! (Apple Music, Spotify, browser, ...) as mono f32 samples.
//!
//! Needs "Screen & System Audio Recording" permission for the app that runs
//! this tool (for example Terminal).

use std::sync::mpsc::SyncSender;

use anyhow::{Context, anyhow};
use screencapturekit::prelude::*;

/// 24 kHz is plenty for bass and half the work of 48 kHz.
pub const SAMPLE_RATE: i32 = 24_000;

pub struct Capture {
    stream: SCStream,
}

impl Capture {
    /// Starts capturing; each audio buffer is sent on `tx` (dropped if the engine is behind).
    pub fn start(tx: SyncSender<Vec<f32>>) -> anyhow::Result<Capture> {
        let content = SCShareableContent::get()
            .map_err(|e| anyhow!("{e}"))
            .context(
                "could not read shareable content. Allow your terminal app in System Settings → \
             Privacy & Security → Screen & System Audio Recording, then quit and reopen it",
            )?;
        let display = content
            .displays()
            .into_iter()
            .next()
            .context("no display found")?;

        // Audio is captured system-wide; the display is only required by the API.
        let filter = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_windows(&[])
            .build()
            .map_err(|e| anyhow!("{e}"))?;

        let config = SCStreamConfiguration::new()
            .with_width(2)
            .with_height(2)
            .with_captures_audio(true)
            .with_sample_rate(SAMPLE_RATE)
            .with_channel_count(1)
            .with_excludes_current_process_audio(true);

        let mut stream = SCStream::new(&filter, &config).map_err(|e| anyhow!("{e}"))?;
        stream
            .add_output_handler(
                move |sample: CMSampleBuffer, _of_type: SCStreamOutputType| {
                    if let Some(samples) = mono_f32(&sample) {
                        let _ = tx.try_send(samples);
                    }
                },
                SCStreamOutputType::Audio,
            )
            .map_err(|e| anyhow!("{e}"))?;
        // A no-op screen output, so unused video frames are dropped quietly.
        stream
            .add_output_handler(
                |_: CMSampleBuffer, _: SCStreamOutputType| {},
                SCStreamOutputType::Screen,
            )
            .map_err(|e| anyhow!("{e}"))?;
        stream
            .start_capture()
            .map_err(|e| anyhow!("{e}"))
            .context("could not start audio capture")?;
        Ok(Capture { stream })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
    }
}

/// First channel of a Float32 audio buffer.
fn mono_f32(sample: &CMSampleBuffer) -> Option<Vec<f32>> {
    let list = sample.audio_buffer_list().ok()?;
    let buffer = list.get(0)?;
    let bytes = buffer.data();
    Some(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_ne_bytes(b))
            .collect(),
    )
}
