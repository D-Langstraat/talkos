// ============================================================================
// File: talkos-core/src/core/tts/espeak_backend.rs
// Module: eSpeak Voice (backend)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Speaks through the program espeak-ng, or the older espeak if that is what
// there is. It implements TtsBackend.
//
//   - Good for: a small voice (about 5 MB) without model files, whose speed,
//     pitch and language can be set.
//   - Limits: it sounds like a robot, and the caller waits until the last
//     word is spoken. Every call starts the program anew.
//   - Needs one of the two programs in PATH: "sudo apt install espeak-ng" on
//     Linux, "choco install espeak-ng" on Windows, "brew install espeak-ng"
//     on macOS.
//   - How it fits in: nothing in TalkOS uses this backend now. The assistant
//     calls eSpeak by itself, in assistant/speech.rs.
// ============================================================================

use super::{TtsBackend, TtsError};
use std::process::Command;
use std::sync::Mutex;

/// The eSpeak voice with its settings.
pub struct EspeakTtsBackend {
    initialized: Mutex<bool>,
    voice: String, // e.g., "en-us", "en-gb", "es", "fr"
    speed: u32,    // words per minute (80-450, default: 175)
    pitch: u32,    // 0-99 (default: 50)
}

impl EspeakTtsBackend {
    /// Returns a voice with the default settings: US English, 175 words a minute
    /// and a pitch of 50, which is in the middle.
    pub fn new() -> Self {
        Self {
            initialized: Mutex::new(false),
            voice: "en-us".to_string(),
            speed: 175,
            pitch: 50,
        }
    }

    /// Returns a voice with other settings.
    ///
    /// `voice` is a name that eSpeak knows, like "en-us", "en-gb" or "es". `speed`
    /// is in words a minute, from 80 to 450. `pitch` goes from 0 to 99. They are
    /// not checked here.
    pub fn with_settings(voice: &str, speed: u32, pitch: u32) -> Self {
        Self {
            initialized: Mutex::new(false),
            voice: voice.to_string(),
            speed,
            pitch,
        }
    }

    /// Returns Ok if espeak-ng or espeak can be started, and an error that says how
    /// to install it if not.
    fn check_espeak_available() -> Result<(), TtsError> {
        // Try espeak-ng first: it sounds better, and someone still works on it
        let result = Command::new("espeak-ng").arg("--version").output();

        if result.is_ok() {
            return Ok(());
        }

        // Fall back to the older espeak
        let result = Command::new("espeak").arg("--version").output();

        match result {
            Ok(_) => Ok(()),
            Err(e) => Err(TtsError::InitializationFailed(format!(
                "espeak-ng/espeak not found in PATH: {}. Install with: choco install espeak-ng (Windows), sudo apt install espeak-ng (Linux), or brew install espeak-ng (macOS)",
                e
            ))),
        }
    }

    /// Returns the name of the program to call: "espeak-ng" if it can be started,
    /// otherwise "espeak".
    fn get_espeak_command() -> String {
        if Command::new("espeak-ng").arg("--version").output().is_ok() {
            "espeak-ng".to_string()
        } else {
            "espeak".to_string()
        }
    }
}

impl Default for EspeakTtsBackend {
    /// Returns the same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl TtsBackend for EspeakTtsBackend {
    /// Checks that the program is there. Returns an error if it is not.
    fn initialize(&self) -> Result<(), TtsError> {
        // Check that espeak-ng or espeak is available
        Self::check_espeak_available()?;

        // Mark as initialized
        let mut init = self.initialized.lock().unwrap();
        *init = true;

        Ok(())
    }

    /// Speaks the text and returns when the last word is out.
    ///
    /// An empty text is no error and says nothing. Returns NotInitialized
    /// before `initialize`, or an error if the program can not be started or
    /// fails.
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
        // `output` waits until the program is done and collects what it prints,
        // which is where the error text comes from.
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

    /// Returns true after `initialize` worked.
    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    /// Returns the name of this backend.
    fn name(&self) -> &str {
        "espeak-ng"
    }
}

// END OF FILE
