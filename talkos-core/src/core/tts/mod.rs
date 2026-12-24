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
//   Skill/LLM -> speech_text -> TTS Backend -> Audio Output
//
// This module contains:
//   - TtsError (error types)
//   - TtsBackend trait (interface all TTS engines must implement)
//
// Backend implementations are in separate files:
//   - espeak_backend.rs (espeak-ng/espeak external binary)
//   - piper_backend.rs (Piper neural TTS)
//   - openai_backend.rs (OpenAI cloud TTS)
//   - Future: azure_backend.rs, google_backend.rs, etc.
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
// Every TTS engine-local or cloud-must implement this trait. It creates a
// consistent contract for the rest of TalkOS.
//
// The lifecycle is simple:
//   1. initialize() - one-time setup, check dependencies
//   2. speak(text) - synthesize and play audio (blocking)
//   3. is_initialized() - check readiness
//
// Design principles:
//   - Synchronous blocking API (wrap in async if needed)
//   - No panics - returns Result types
//   - Thread-safe (Send + Sync)
//   - Clean separation from voice pipeline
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
pub mod loudness;
pub mod openai_backend;
pub mod piper_backend;
pub mod router;

// Re-export for convenience (used by talkos-shell)
#[allow(unused_imports)]
pub use openai_backend::OpenAiTtsBackend;
#[allow(unused_imports)]
pub use piper_backend::PiperTtsBackend;
#[allow(unused_imports)]
pub use router::VoiceRouter;

// ============================================================================
// TTS BACKEND SELECTION GUIDE
// ============================================================================
//
// Choose the right backend for your needs:
//
// EspeakTtsBackend:
//   [OK] Lightweight (~5MB)
//   [OK] No model files needed
//   [OK] Very fast
//   [OK] Cross-platform
//   [X] Robotic voice quality
//   -> Best for: Development, testing, minimal installations
//
// PiperTtsBackend:
//   [OK] Natural-sounding (neural TTS)
//   [OK] Offline (no API)
//   [OK] Multiple high-quality voices
//   [OK] Fast CPU inference
//   [X] Requires model files (~60-100MB per voice)
//   [X] Slightly slower than espeak
//   -> Best for: Production use, better UX, natural conversation
//
// OpenAiTtsBackend:
//   [OK] Highest quality (cloud neural TTS)
//   [OK] Low latency (~1-2 seconds)
//   [OK] Multiple premium voices (6 options)
//   [OK] No local models needed
//   [X] Requires internet connection
//   [X] Requires OpenAI API key + credits
//   [X] Usage costs (~$0.015 per 1K characters)
//   -> Best for: Maximum quality, low-latency cloud deployment
//
// ============================================================================
// END OF FILE
// ============================================================================
