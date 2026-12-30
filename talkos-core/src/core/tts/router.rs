// ============================================================================
// File: talkos-core/src/core/tts/router.rs
// Module: Voice Router
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Chooses between the voice on this computer (Piper) and the one in the
// cloud (OpenAI), by the settings of the user.
//
//   - Looks like one voice: it implements TtsBackend itself, so the older
//     shell does not have to know which voice speaks.
//   - Privacy goes first: when nothing may go to the cloud, the local voice
//     is used, whatever else is set.
//   - It does not fall silent: if the cloud voice fails, a warning is
//     printed and the local voice says the text.
//   - Settings: they come from VoiceConfig, which reads them from the
//     environment. TALKOS_VOICE_MODE is "local", "cloud" or "auto".
//     TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD=1 forbids the cloud.
// ============================================================================

use super::{TtsBackend, TtsError};
use crate::config::VoiceConfig;
use std::sync::{Arc, Mutex};

// ============================================================================
// Initialization
// ============================================================================

/// The two voices and the settings that choose between them.
///
/// `dyn TtsBackend` stands for any type with that trait, so the router works
/// with every pair of voices. The cloud one is None when there is no key.
pub struct VoiceRouter {
    config: VoiceConfig,
    local_backend: Arc<dyn TtsBackend>,
    cloud_backend: Option<Arc<dyn TtsBackend>>,
    initialized: Mutex<bool>,
}

impl VoiceRouter {
    // ============================================================================
    // Public API: Making a Router
    // ============================================================================

    /// Returns a router with these settings and voices.
    ///
    /// `local_backend` has to be there, because everything else falls back to it.
    /// `cloud_backend` is None if it can not be used. Nothing is started before
    /// `initialize`.
    pub fn new(
        config: VoiceConfig,
        local_backend: Arc<dyn TtsBackend>,
        cloud_backend: Option<Arc<dyn TtsBackend>>,
    ) -> Self {
        Self {
            config,
            local_backend,
            cloud_backend,
            initialized: Mutex::new(false),
        }
    }

    // ============================================================================
    // Internal Helpers
    // ============================================================================

    /// Returns the voice for the next text, or None if the cloud one is wanted and
    /// not there.
    ///
    /// The privacy setting is asked first, then the mode: "local" gives the local
    /// voice, "cloud" the cloud one, and "auto" the cloud one if there is a key
    /// for it.
    fn select_backend(&self) -> Option<Arc<dyn TtsBackend>> {
        // Privacy override: always use local
        if self.config.privacy_never_send_to_cloud {
            return Some(Arc::clone(&self.local_backend));
        }

        // Select based on mode
        if self.config.should_use_cloud() {
            // Mode is Cloud or Auto with cloud available
            if let Some(ref cloud) = self.cloud_backend {
                Some(Arc::clone(cloud))
            } else {
                // Cloud requested but not available
                None
            }
        } else {
            // Mode is Local, or Auto without cloud
            Some(Arc::clone(&self.local_backend))
        }
    }

    /// Speaks with the cloud voice, and with the local one if that fails.
    ///
    /// The reason for a failure is printed. Returns what the local voice returns,
    /// or Ok if the cloud voice did it.
    fn speak_with_fallback(&self, text: &str) -> Result<(), TtsError> {
        if let Some(ref cloud_backend) = self.cloud_backend {
            // Try cloud first
            match cloud_backend.speak(text) {
                Ok(()) => {
                    // Cloud succeeded
                    return Ok(());
                }
                Err(e) => {
                    // Cloud failed - print warning and fall back
                    eprintln!();
                    eprintln!("=== Cloud TTS Error ===");
                    eprintln!("Cloud TTS failed: {}", e);
                    eprintln!("Falling back to local TTS (Piper)...");
                    eprintln!("=======================");
                    eprintln!();

                    // Fall through to local backend below
                }
            }
        }

        // Use local backend (either cloud unavailable or failed)
        self.local_backend.speak(text)
    }
}

// ============================================================================
// Public API: The TtsBackend Trait
// ============================================================================

impl TtsBackend for VoiceRouter {
    /// Starts the local voice, and the cloud one if there is one. Only a local
    /// voice that does not start is an error.
    fn initialize(&self) -> Result<(), TtsError> {
        // Initialize local backend (always required)
        self.local_backend.initialize()?;

        // Initialize cloud backend if available
        if let Some(ref cloud) = self.cloud_backend {
            // Try to initialize cloud, but don't fail if it errors
            // (we can still use local)
            if let Err(e) = cloud.initialize() {
                eprintln!("Warning: Cloud TTS initialization failed: {}", e);
                eprintln!("Will use local TTS only.");
            }
        }

        // Mark router as initialized
        let mut init = self.initialized.lock().unwrap();
        *init = true;

        Ok(())
    }

    /// Speaks the text with the voice that the settings choose, and returns
    /// when it is over.
    ///
    /// An empty text is no error and says nothing. Returns NotInitialized
    /// before `initialize`, or the error of the voice that spoke last.
    fn speak(&self, text: &str) -> Result<(), TtsError> {
        // Ensure router is initialized
        if !self.is_initialized() {
            return Err(TtsError::NotInitialized);
        }

        // Skip empty text
        if text.trim().is_empty() {
            return Ok(());
        }

        // Select backend based on config
        match self.select_backend() {
            Some(backend) => {
                // We have a selected backend - use it
                if self.config.should_use_cloud() && self.cloud_backend.is_some() {
                    // Cloud mode with fallback
                    self.speak_with_fallback(text)
                } else {
                    // Local mode (no fallback needed)
                    backend.speak(text)
                }
            }
            None => {
                // Cloud requested but unavailable
                eprintln!();
                eprintln!("=== Cloud TTS Unavailable ===");
                eprintln!("Cloud TTS requested but not available.");
                eprintln!("Falling back to local TTS (Piper)...");
                eprintln!("==============================");
                eprintln!();

                self.local_backend.speak(text)
            }
        }
    }

    /// Returns true after `initialize` worked.
    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    /// Returns a name that tells whether the cloud voice is used.
    fn name(&self) -> &str {
        // The name says what is tried first, not which voice spoke last
        if self.config.should_use_cloud() && self.cloud_backend.is_some() {
            "VoiceRouter(Cloud->Local)"
        } else {
            "VoiceRouter(Local)"
        }
    }
}

// END OF FILE
