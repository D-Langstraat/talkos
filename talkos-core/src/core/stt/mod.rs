// ============================================================================
// TalkOS Core - Speech-to-Text (STT) Module
// File: talkos-core/src/core/stt.rs
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the interface and control structures for converting raw
// audio frames into recognized text. In the TalkOS architecture, STT is a
// first-class subsystem because natural language input is the primary interface.
//
// Voice Input Layer:
//     - Produces AudioFrame objects (microphone slices)
//
// STT Layer (this file):
//     - Accepts AudioFrame
//     - Streams them to an STT backend (local or cloud)
//     - Emits text segments to the downstream inference router
//
// We define only an abstraction here. Real implementations might include:
//   - Local Whisper.cpp backend (CPU / GPU)
//   - Remote server inference backend
//   - Hybrid offline-first configurations
//
// This file contains:
//   - STTError
//   - STTResult
//   - SpeechToTextBackend trait
//   - Stub backend for early dev
// ============================================================================

use std::time::SystemTime;

use super::voice_input::AudioFrame;

// ----------------------------------------------------------------------------
// STTResult: Output of the transcription pipeline.
// ----------------------------------------------------------------------------
//
// Transcription generally comes in two forms:
//   1. Partial results (for real-time UI responsiveness)
//   2. Finalized results (for command parsing / downstream inference)
//
// We support both through a simple enum.
//
#[derive(Debug, Clone)]
pub enum STTResult {
    /// Real-time partial transcript (non-final)
    Partial { text: String, timestamp: SystemTime },

    /// Fully committed text (used by the inference router)
    Final { text: String, timestamp: SystemTime },
}

// ----------------------------------------------------------------------------
// STTError: Standardized error type for transcription failures.
// ----------------------------------------------------------------------------
//
// This type ensures that all hardware-specific or model-specific errors
// unify into a Core-friendly error surface.
//
#[derive(Debug)]
pub enum STTError {
    /// Backend is missing required models or config.
    ModelNotLoaded,

    /// Underlying inference engine error.
    EngineFailure(String),

    /// Generic fallback.
    InternalError(String),
}

// ----------------------------------------------------------------------------
// SpeechToTextBackend Trait
// ----------------------------------------------------------------------------
//
// Every STT engine-local or cloud-must implement this trait. It creates a
// consistent contract for the rest of TalkOS and for the dispatcher.
//
// The lifecycle is simple:
//   1. initialize()
//   2. feed_audio_frame()
//   3. on partial/final results, call result callback
//   4. shutdown()
//
// The callback-driven design avoids blocking, allows streaming,
// and supports both offline and online inference modes.
//
pub trait SpeechToTextBackend: Send + Sync {
    /// Initialize the model or remote session.
    fn initialize(&self) -> Result<(), STTError>;

    /// Feed one audio frame into the STT engine.
    /// Backend may emit Partial or Final results through the callback.
    fn feed_audio_frame<F>(&self, frame: AudioFrame, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static;

    /// Finalize and cleanup resources.
    fn shutdown(&self) -> Result<(), STTError>;

    /// Does the backend currently have an active session?
    fn is_active(&self) -> bool;
}

// ----------------------------------------------------------------------------
// StubSTTBackend
// ----------------------------------------------------------------------------
//
// This stub exists so the rest of the OS can compile and run without any
// functional STT engine. It simply emits no text, and pretends everything
// works. Useful for:
//   - Early shell development
//   - UI prototyping
//   - CI pipelines without heavy model files
//
pub struct StubSTTBackend {
    active: std::sync::atomic::AtomicBool,
}

impl Default for StubSTTBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl StubSTTBackend {
    pub fn new() -> Self {
        Self {
            active: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl SpeechToTextBackend for StubSTTBackend {
    fn initialize(&self) -> Result<(), STTError> {
        self.active.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn feed_audio_frame<F>(&self, _frame: AudioFrame, _on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static,
    {
        // No-op: produces no transcription.
        Ok(())
    }

    fn shutdown(&self) -> Result<(), STTError> {
        self.active
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::SeqCst)
    }
}
// Backend implementations
#[cfg(feature = "voice")]
pub mod whisper_backend;

// Re-export for convenience (used by talkos-shell)
#[allow(unused_imports)]
#[cfg(feature = "voice")]
pub use whisper_backend::WhisperSTTBackend;

// ============================================================================
// END OF FILE
// ============================================================================
