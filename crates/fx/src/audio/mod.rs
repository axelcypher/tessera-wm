//! System audio for audio reactive packages: the platform independent analysis (FFT, bands,
//! smoothing, sample conversion) and the snapshot shared with the render thread. The WASAPI
//! loopback capture lives in the Windows layer.

pub mod analysis;
pub mod fft;
pub mod format;
pub mod onset;

use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

pub use analysis::{Analyzer, AudioFrame};

/// The latest analysis, written by the capture thread and read by the render thread once per
/// frame. A mutex is fine: both sides hold it for a copy of 23 numbers.
#[derive(Debug, Clone, Default)]
pub struct SharedAudio(Arc<Mutex<AudioFrame>>);

impl SharedAudio {
    /// The latest frame.
    #[must_use]
    pub fn get(&self) -> AudioFrame {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Publishes a frame.
    pub fn set(&self, frame: AudioFrame) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = frame;
    }
}

/// State of the capture, reported in `tesserac fx status`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum AudioStatus {
    /// Not needed (no audio reactive package visible, or `wallpaper.audio = false`).
    #[default]
    Stopped,
    /// Capturing from the named endpoint.
    Running {
        /// Friendly name or id of the render endpoint.
        device: String,
        /// Mix format sample rate.
        sample_rate: u32,
    },
    /// Capture failed; retried with backoff.
    Error {
        /// What went wrong.
        message: String,
    },
}
