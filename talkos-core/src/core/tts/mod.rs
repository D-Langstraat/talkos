// ============================================================================
// TalkOS Core - Text-to-Speech (TTS) Module
// File: talkos-core/src/core/tts/mod.rs
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the interface and control structures for converting
// text into spoken audio output. In TalkOS, TTS is a first-class subsystem
// that mirrors the STT (Speech-to-Text) architecture.
//
// Architecture Flow:
//   Skill/LLM → speech_text → TTS Backend → Audio Output
//
// This module contains:
//   - TtsError (error types)
//   - TtsBackend trait (interface all TTS engines must implement)
//
// Backend implementations are in separate files:
//   - espeak_backend.rs (espeak-ng/espeak external binary)
//   - Future: piper_backend.rs, azure_backend.rs, etc.
// ============================================================================

// ----------------------------------------------------------------------------
// TtsError: Standardized error type for TTS failures
// ----------------------------------------------------------------------------
//
// This type ensures that all backend-specific errors (missing binaries,
// synthesis failures, etc.) unify into a Core-friendly error surface.
//
#[derive(Debug)]
pub enum TtsError {
    /// Backend initialization failed (missing binary, model, etc.)
    InitializationFailed(String),
    
    /// Speech synthesis failed during execution
    SynthesisFailed(String),
    
    /// Backend was not initialized before use
    NotInitialized,
    
    /// External command execution failed
    CommandFailed(String),
}

impl std::fmt::Display for TtsError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            TtsError::InitializationFailed(msg) => write!(f, "TTS init failed: {}", msg),
            TtsError::SynthesisFailed(msg) => write!(f, "TTS synthesis failed: {}", msg),
            TtsError::NotInitialized => write!(f, "TTS not initialized"),
            TtsError::CommandFailed(msg) => write!(f, "TTS command failed: {}", msg),
        }
    }
}

impl std::error::Error for TtsError {}

// ----------------------------------------------------------------------------
// TtsBackend Trait
// ----------------------------------------------------------------------------
//
// Every TTS engine—local or cloud—must implement this trait. It creates a
// consistent contract for the rest of TalkOS.
//
// The lifecycle is simple:
//   1. initialize() - one-time setup, check dependencies
//   2. speak(text) - synthesize and play audio (blocking)
//   3. is_initialized() - check readiness
//
// Design principles:
//   • Synchronous blocking API (wrap in async if needed)
//   • No panics - returns Result types
//   • Thread-safe (Send + Sync)
//   • Clean separation from voice pipeline
//
pub trait TtsBackend: Send + Sync {
    /// Initialize the TTS engine.
    ///
    /// This should:
    ///   - Check for required binaries/models
    ///   - Perform any necessary setup
    ///   - Return error if dependencies missing
    ///
    /// Called once at startup.
    fn initialize(&self) -> Result<(), TtsError>;

    /// Synthesize and play the given text.
    ///
    /// This is a BLOCKING call - it won't return until audio finishes.
    /// For async behavior, wrap in tokio::spawn_blocking or similar.
    ///
    /// Args:
    ///   text - The text to speak (plain text, not SSML)
    ///
    /// Returns:
    ///   Ok(()) if speech completed successfully
    ///   Err(TtsError) if synthesis or playback failed
    fn speak(&self, text: &str) -> Result<(), TtsError>;

    /// Check if the backend is initialized and ready.
    fn is_initialized(&self) -> bool;

    /// Optional: Get the name of this TTS backend.
    fn name(&self) -> &str {
        "UnknownTTS"
    }
}

// ----------------------------------------------------------------------------
// Backend Implementations
// ----------------------------------------------------------------------------

pub mod espeak_backend;

// Re-export for convenience
pub use espeak_backend::EspeakTtsBackend;

// ============================================================================
// FUTURE TTS BACKENDS
// ============================================================================
// Additional backends can be added as separate files:
//
// • piper_backend.rs - Neural TTS, high quality, offline
// • azure_backend.rs - Cloud TTS with SSML support
// • google_backend.rs - Google Cloud TTS
// • coqui_backend.rs - Local neural TTS
//
// Each would implement the TtsBackend trait above and be re-exported here.
// ============================================================================

// END OF FILE