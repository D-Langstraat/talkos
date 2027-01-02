// ============================================================================
// File: talkos-core/src/core/tts/mod.rs
// Module: Text-to-Speech (interface)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines what a voice looks like to the older TalkOS shell: the trait that
// every text-to-speech (TTS) engine implements, and its errors.
//
//   - espeak_backend.rs: the program espeak-ng. Small, quick, and sounds like
//     a robot.
//   - piper_backend.rs: Piper, a natural voice on this computer. Needs a
//     voice file of about 30 to 100 MB.
//   - openai_backend.rs: the voice in the cloud. The most natural one. Needs
//     internet, a key and money on the account.
//   - router.rs: chooses between Piper and the cloud by the settings.
//   - loudness.rs: brings every voice to the same level.
//   - How it fits in: the text comes from a skill or a model, and the sound
//     goes to the speakers. The assistant has its own code for speaking, in
//     assistant/speech.rs. It uses CloudVoice, Speakers and the loudness from
//     here, and not the trait.
// ============================================================================

// ============================================================================
// Public API
// ============================================================================

/// What can go wrong while speaking. Every backend turns its own errors into
/// one of these.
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
    /// Writes the error as one line for a person to read.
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

// ============================================================================
// Public API: The Trait
// ============================================================================

/// What every voice can do.
///
/// The order is: `initialize` once, then `speak` as often as needed. Errors
/// come back as results, so a voice that is missing does not stop the program.
/// `Send + Sync` means that a voice may be used from several threads.
pub trait TtsBackend: Send + Sync {
    /// Gets the voice ready: checks that its programs, files or key are there.
    ///
    /// Called once at the start. Returns an error if something is missing.
    fn initialize(&self) -> Result<(), TtsError>;

    /// Speaks the text and returns when it was heard to the end.
    ///
    /// `text` is plain text, without marks for the voice. This blocks, so whoever
    /// has other work to do calls it on a thread of its own. An error means that
    /// making or playing the sound failed.
    fn speak(&self, text: &str) -> Result<(), TtsError>;

    /// Returns true after `initialize` worked.
    fn is_initialized(&self) -> bool;

    /// Returns the name of this backend, for messages.
    fn name(&self) -> &str {
        "UnknownTTS"
    }
}

// ============================================================================
// Integration Points: The Backends
// ============================================================================

pub mod espeak_backend;
pub mod loudness;
pub mod openai_backend;
pub mod piper_backend;
pub mod router;

// Shorter paths to what the older shell uses.
#[allow(unused_imports)]
pub use openai_backend::OpenAiTtsBackend;
#[allow(unused_imports)]
pub use piper_backend::PiperTtsBackend;
#[allow(unused_imports)]
pub use router::VoiceRouter;

// END OF FILE
