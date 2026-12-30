// ============================================================================
// File: talkos-core/src/core/voice_input/mod.rs
// Module: Voice Input (interface)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines what a microphone looks like to the rest of TalkOS: the trait that
// every source of sound implements, the frames it gives out, and its errors.
//
//   - Why a trait: nothing else has to know about sound cards. It only gets
//     frames of samples with a time.
//   - How it fits in: core/speech_pipeline.rs passes the frames on to speech
//     recognition in core/stt.
//   - Sources: cpal_backend.rs records from a real microphone, and is only
//     built with the "voice" feature. StubVoiceInputBackend records nothing.
//   - Limits: this is for the older shell. A frame does not say how many
//     channels it has.
// ============================================================================

use std::time::SystemTime;

/// A short piece of sound, about 30 milliseconds of it.
#[derive(Debug, Clone)]
pub struct AudioFrame {
    /// When the frame was put together, by the clock of the computer
    pub timestamp: SystemTime,

    /// The samples, normally between -1.0 and 1.0. With two channels, left and
    /// right come in turn.
    pub samples: Vec<f32>,

    /// Samples a second for each channel (e.g., 16_000 or 48_000)
    pub sample_rate: u32,
}

/// What can go wrong with a microphone. Every backend turns the errors of its
/// library into one of these.
#[derive(Debug)]
pub enum VoiceInputError {
    /// Microphone not found, not allowed, or currently in use.
    DeviceUnavailable,

    /// Underlying OS/hardware-level failure.
    HardwareFailure(String),

    /// Generic internal error.
    InternalError(String),
}

// ============================================================================
// Public API
// ============================================================================

/// What every source of sound can do.
///
/// Sound comes through a callback, so each frame can be used as soon as it is
/// there.
pub trait VoiceInputBackend {
    /// Starts to record from the default microphone.
    ///
    /// `on_frame` is called for every frame, with samples as f32 and every frame
    /// of the same size. It may be called on another thread, which is why it has
    /// to be Send and Sync. Returns an error if recording can not start.
    fn start_capture<F>(&self, on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static;

    /// Stops recording. Returns an error if the device does not stop.
    fn stop_capture(&self) -> Result<(), VoiceInputError>;

    /// Returns true while it is recording.
    fn is_capturing(&self) -> bool;
}

/// STUB: a microphone that never gives out any sound.
///
/// With it, code that needs a microphone can run where there is none.
#[derive(Default)]
pub struct StubVoiceInputBackend {
    active: std::sync::atomic::AtomicBool,
}

impl StubVoiceInputBackend {
    /// Returns a stub that is not recording.
    pub fn new() -> Self {
        Self {
            active: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl VoiceInputBackend for StubVoiceInputBackend {
    /// Marks the stub as recording. Never fails.
    fn start_capture<F>(&self, _on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static,
    {
        self.active.store(true, std::sync::atomic::Ordering::SeqCst);
        // STUB: `on_frame` is never called, and it still says it records.
        Ok(())
    }

    /// Marks the stub as not recording. Never fails.
    fn stop_capture(&self) -> Result<(), VoiceInputError> {
        self.active
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Returns true between start and stop.
    fn is_capturing(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// The real microphone. It needs the sound libraries of the system, so it is
// only built on request.
#[cfg(feature = "voice")]
pub mod cpal_backend;

// A shorter path to the backend, for the older shell.
#[allow(unused_imports)]
#[cfg(feature = "voice")]
pub use cpal_backend::CpalAudioBackend;

// END OF FILE
