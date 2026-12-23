// ============================================================================
// TalkOS Core - Voice Input Module
// File: voice_input.rs
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the abstraction layer for capturing live audio from the
// microphone and preparing it for speech-to-text (STT) inference. The goal of
// the voice input subsystem is simple:
//
//      Capture -> Normalize -> Buffer -> Emit AudioFrames
//
// The rest of the system (skills runtime, router, memory layer) should not
// need to know anything about hardware details. They only receive clean,
// timestamped audio frames.
//
// Right now this module contains **interfaces and stubs only**. The real audio
// backend will be implemented once:
//   - The OS can detect hardware
//   - The STT inference module is wired
//   - The user selects local vs cloud processing
//
// This file exists early so dependent modules can safely import the types
// and traits without blocking compilation.
// ============================================================================

use std::time::SystemTime;

// ----------------------------------------------------------------------------
// AudioFrame: The basic unit of raw voice data flowing through TalkOS.
// ----------------------------------------------------------------------------
//
// Audio is chunked into small slices (e.g., 20-30 milliseconds). These slices
// are uniform, timestamped, and contain normalized samples. This allows the
// inference pipeline to operate on predictable, stream-friendly data.
//
#[derive(Debug, Clone)]
pub struct AudioFrame {
    /// Unique timestamp (OS monotonic time)
    pub timestamp: SystemTime,

    /// Normalized PCM samples (values typically in -1.0..1.0 range)
    pub samples: Vec<f32>,

    /// Sample rate in Hz (e.g., 16_000 or 48_000)
    pub sample_rate: u32,
}

// ----------------------------------------------------------------------------
// VoiceInputError: Standardized error type for all microphone operations.
// ----------------------------------------------------------------------------
//
// We avoid binding to any external audio library here. Instead, all concrete
// backends (PulseAudio, WASAPI, ALSA, Linux Kernel driver hooks) will convert
// their native errors into this enum.
//
#[derive(Debug)]
pub enum VoiceInputError {
    /// Microphone not found, not allowed, or currently in use.
    DeviceUnavailable,

    /// Underlying OS/hardware-level failure.
    HardwareFailure(String),

    /// Generic internal error.
    InternalError(String),
}

// ----------------------------------------------------------------------------
// VoiceInputBackend Trait
// ----------------------------------------------------------------------------
//
// Every OS/platform-specific implementation (Linux ALSA, Windows WASAPI,
// macOS CoreAudio, or even a mock test backend) must implement this trait.
// This allows TalkOS Core to:
//   - Start microphone capture
//   - Stop it
//   - Receive frames through a callback
//
// The callback-based design avoids over-buffering and reduces latency,
// which is critical for real-time speech recognition.
//
pub trait VoiceInputBackend {
    /// Start capturing audio from the default microphone.
    ///
    /// The implementation must:
    ///   - Begin streaming audio
    ///   - Convert samples to normalized f32 PCM
    ///   - Split into fixed-size frames
    ///   - Invoke the provided callback for each frame
    fn start_capture<F>(&self, on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static;

    /// Stop capturing audio.
    fn stop_capture(&self) -> Result<(), VoiceInputError>;

    /// Return true if the backend is actively capturing.
    fn is_capturing(&self) -> bool;
}

// ----------------------------------------------------------------------------
// StubVoiceInputBackend
// ----------------------------------------------------------------------------
//
// During early development, we often want to compile and run the OS without
// real microphone hardware configured. This stub backend satisfies the trait
// but performs no audio operations.
//
// It allows:
//   - Integration testing
//   - Router and shell testing
//   - CI pipelines without audio drivers
//
#[derive(Default)]
pub struct StubVoiceInputBackend {
    active: std::sync::atomic::AtomicBool,
}

impl StubVoiceInputBackend {
    /// Create a new stub backend.
    pub fn new() -> Self {
        Self {
            active: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl VoiceInputBackend for StubVoiceInputBackend {
    fn start_capture<F>(&self, _on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static,
    {
        self.active.store(true, std::sync::atomic::Ordering::SeqCst);
        // No-op, but system thinks audio is flowing.
        Ok(())
    }

    fn stop_capture(&self) -> Result<(), VoiceInputError> {
        self.active
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn is_capturing(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// Backend implementations
#[cfg(feature = "voice")]
pub mod cpal_backend;

// Re-export for convenience (used by talkos-shell)
#[allow(unused_imports)]
#[cfg(feature = "voice")]
pub use cpal_backend::CpalAudioBackend;

// ============================================================================
// END OF FILE
// ============================================================================
