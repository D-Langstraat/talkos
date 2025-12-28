// ============================================================================
// File: talkos-core/src/core/tts/espeak_backend.rs
// Module: Espeak TTS Backend Implementation
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Implements TtsBackend trait using espeak-ng (or espeak) as external binary.
//
// This backend calls espeak-ng via std::process::Command, making it:
//   - Simple - no FFI bindings needed
//   - Cross-platform - works wherever espeak-ng is installed
//   - Lightweight - minimal dependencies
//
// Requirements:
//   - espeak-ng (recommended) or espeak must be in PATH
//   - Windows: choco install espeak-ng
//   - Linux: sudo apt install espeak-ng
//   - macOS: brew install espeak-ng
// ============================================================================

use std::process::Command;
use std::sync::Mutex;

use super::{TtsBackend, TtsError};

// ----------------------------------------------------------------------------
// EspeakTtsBackend
// ----------------------------------------------------------------------------
//
// Simple TTS backend using espeak-ng (or espeak) command-line tool.
//
// Features:
//   - Cross-platform
//   - Actively maintained (espeak-ng)
//   - Lightweight (~5MB)
//   - No model files needed
//   - Adjustable speed, pitch, voice
//
// Implementation Details:
//   - Prefers espeak-ng (newer, better quality, actively maintained)
//   - Falls back to espeak (legacy, but still works)
//   - Calls external binary via std::process::Command
//   - Blocks until speech completes
//
// Limitations:
//   - Robotic voice quality (compared to neural TTS)
//   - No GPU acceleration
//   - Blocking playback (can wrap in async if needed)
//   - External process overhead (~50-100ms)
//
// ----------------------------------------------------------------------------

pub struct EspeakTtsBackend {
    initialized: Mutex<bool>,
    voice: String,      // e.g., "en-us", "en-gb", "es", "fr"
    speed: u32,         // words per minute (80-450, default: 175)
    pitch: u32,         // 0-99 (default: 50)
}

impl EspeakTtsBackend {
    /// Create a new espeak backend with default settings.
    ///
    /// Defaults:
    ///   - Voice: en-us (US English)
    ///   - Speed: 175 words per minute
    ///   - Pitch: 50 (neutral)
    pub fn new() -> Self {
        Self {
            initialized: Mutex::new(false),
            voice: "en-us".to_string(),
            speed: 175,
            pitch: 50,
        }
    }

    /// Create with custom settings.
    ///
    /// Args:
    ///   voice - Voice identifier (e.g., "en-us", "en-gb", "es")
    ///   speed - Words per minute (80-450, typical: 150-200)
    ///   pitch - Pitch adjustment (0-99, 50 is neutral)
    ///
    /// Example:
    /// ```
    /// let tts = EspeakTtsBackend::with_settings("en-gb", 160, 55);
    /// ```
    pub fn with_settings(voice: &str, speed: u32, pitch: u32) -> Self {
        Self {
            initialized: Mutex::new(false),
            voice: voice.to_string(),
            speed,
            pitch,
        }
    }

    /// Check if espeak-ng or espeak is available in PATH.
    ///
    /// Tries espeak-ng first (recommended), then espeak (legacy).
    fn check_espeak_available() -> Result<(), TtsError> {
        // Try espeak-ng first (recommended - actively maintained, better quality)
        let result = Command::new("espeak-ng")
            .arg("--version")
            .output();

        if result.is_ok() {
            return Ok(());
        }

        // Fall back to espeak (legacy, but still works)
        let result = Command::new("espeak")
            .arg("--version")
            .output();

        match result {
            Ok(_) => Ok(()),
            Err(e) => Err(TtsError::InitializationFailed(format!(
                "espeak-ng/espeak not found in PATH: {}. Install with: choco install espeak-ng (Windows), sudo apt install espeak-ng (Linux), or brew install espeak-ng (macOS)",
                e
            ))),
        }
    }

    /// Get the espeak command name (prefers espeak-ng, falls back to espeak).
    ///
    /// Returns:
    ///   "espeak-ng" if available, otherwise "espeak"
    fn get_espeak_command() -> String {
        if Command::new("espeak-ng").arg("--version").output().is_ok() {
            "espeak-ng".to_string()
        } else {
            "espeak".to_string()
        }
    }
}

impl Default for EspeakTtsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsBackend for EspeakTtsBackend {
    fn initialize(&self) -> Result<(), TtsError> {
        // Check that espeak-ng or espeak is available
        Self::check_espeak_available()?;

        // Mark as initialized
        let mut init = self.initialized.lock().unwrap();
        *init = true;

        Ok(())
    }

    fn speak(&self, text: &str) -> Result<(), TtsError> {
        // Ensure backend is initialized
        if !self.is_initialized() {
            return Err(TtsError::NotInitialized);
        }

        // Skip empty text
        if text.trim().is_empty() {
            return Ok(());
        }

        // Get the appropriate command (espeak-ng or espeak)
        let espeak_cmd = Self::get_espeak_command();

        // Execute espeak with configured settings
        // Example: espeak-ng -v en-us -s 175 -p 50 "Hello world"
        let result = Command::new(&espeak_cmd)
            .arg("-v")
            .arg(&self.voice)
            .arg("-s")
            .arg(self.speed.to_string())
            .arg("-p")
            .arg(self.pitch.to_string())
            .arg(text)
            .output();

        match result {
            Ok(output) => {
                if output.status.success() {
                    Ok(())
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(TtsError::SynthesisFailed(format!(
                        "{} failed: {}",
                        espeak_cmd, stderr
                    )))
                }
            }
            Err(e) => Err(TtsError::CommandFailed(format!(
                "Failed to execute {}: {}",
                espeak_cmd, e
            ))),
        }
    }

    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    fn name(&self) -> &str {
        "espeak-ng"
    }
}

// ============================================================================
// USAGE EXAMPLES
// ============================================================================
//
// Basic usage:
// ```
// let tts = EspeakTtsBackend::new();
// tts.initialize()?;
// tts.speak("Hello, world!")?;
// ```
//
// Custom settings:
// ```
// let tts = EspeakTtsBackend::with_settings("en-gb", 160, 55);
// tts.initialize()?;
// tts.speak("Good day, mate!")?;
// ```
//
// Error handling:
// ```
// match tts.speak("Hello") {
//     Ok(()) => println!("Speech completed"),
//     Err(e) => eprintln!("TTS error: {}", e),
// }
// ```
//
// ============================================================================
// END OF FILE
// ============================================================================