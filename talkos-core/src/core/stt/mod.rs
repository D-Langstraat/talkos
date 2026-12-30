// ============================================================================
// File: talkos-core/src/core/stt/mod.rs
// Module: Speech-to-Text (interface)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines what speech recognition looks like to the rest of TalkOS: the
// trait that every speech-to-text (STT) engine implements, what it returns,
// and its errors.
//
//   - Input: AudioFrame, a short piece of sound from core/voice_input.
//   - Output: STTResult, a piece of text.
//   - How it fits in: core/speech_pipeline.rs connects a microphone backend
//     with an engine from here.
//   - Engines: whisper_backend.rs runs Whisper on this computer, and is only
//     built with the "voice" feature. StubSTTBackend recognizes nothing.
//   - Limits: there is no engine for the cloud.
// ============================================================================

use super::voice_input::AudioFrame;
use std::time::SystemTime;

/// A piece of recognized text, with the time at which it was ready.
///
/// An engine can send Partial texts while someone is still speaking, to show
/// them at once, and a Final one that no longer changes. Only a Final text is
/// used as a command.
#[derive(Debug, Clone)]
pub enum STTResult {
    /// Real-time partial transcript (non-final)
    Partial { text: String, timestamp: SystemTime },

    /// Fully committed text (used by the inference router)
    Final { text: String, timestamp: SystemTime },
}

/// What can go wrong. Every engine turns its own errors into one of these, so
/// the caller does not have to know which engine runs.
#[derive(Debug)]
pub enum STTError {
    /// Backend is missing required models or config.
    ModelNotLoaded,

    /// Underlying inference engine error.
    EngineFailure(String),

    /// Generic fallback.
    InternalError(String),
}

// ============================================================================
// Public API
// ============================================================================

/// What every speech-to-text engine can do.
///
/// The order is: `initialize`, then `feed_audio_frame` for each piece of sound,
/// then `shutdown`. Text comes back through a callback and not as a return
/// value, because an engine often needs many frames before it has anything to
/// say.
pub trait SpeechToTextBackend: Send + Sync {
    /// Gets the engine ready, for example by loading its model. Returns an error
    /// if that is not possible.
    fn initialize(&self) -> Result<(), STTError>;

    /// Gives one piece of sound to the engine.
    ///
    /// `on_result` is called for every text that is ready, which can be never
    /// for this frame. Ok means that the frame was taken, not that there is text.
    fn feed_audio_frame<F>(&self, frame: AudioFrame, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static;

    /// Ends the session and frees what the engine used.
    fn shutdown(&self) -> Result<(), STTError>;

    /// Returns true between `initialize` and `shutdown`.
    fn is_active(&self) -> bool;
}

/// STUB: an engine that takes sound and never returns any text.
///
/// With it, code that needs an engine can run where there is no model file.
pub struct StubSTTBackend {
    active: std::sync::atomic::AtomicBool,
}

impl Default for StubSTTBackend {
    /// Returns the same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl StubSTTBackend {
    /// Returns a stub that is not active yet.
    pub fn new() -> Self {
        Self {
            active: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl SpeechToTextBackend for StubSTTBackend {
    /// Marks the stub as active. Never fails.
    fn initialize(&self) -> Result<(), STTError> {
        self.active.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Takes the frame and does nothing with it. Always returns Ok.
    fn feed_audio_frame<F>(&self, _frame: AudioFrame, _on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static,
    {
        // STUB: the sound is dropped, and `on_result` is never called.
        Ok(())
    }

    /// Marks the stub as not active. Never fails.
    fn shutdown(&self) -> Result<(), STTError> {
        self.active
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Returns true between `initialize` and `shutdown`.
    fn is_active(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::SeqCst)
    }
}
// The engines. Whisper needs large libraries, so it is only built on request.
#[cfg(feature = "voice")]
pub mod whisper_backend;

// A shorter path to the engine, for the older shell.
#[allow(unused_imports)]
#[cfg(feature = "voice")]
pub use whisper_backend::WhisperSTTBackend;

// END OF FILE
