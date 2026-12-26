// ============================================================================
// File: talkos-core/src/core/tts/router.rs
// Module: Voice Router (TTS Backend Selection + Fallback)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Smart TTS router that selects between Local (Piper) and Cloud (OpenAI)
// backends based on configuration, availability, and privacy settings.
//
// Key Features:
//   - Automatic backend selection (Local/Cloud/Auto modes)
//   - Privacy enforcement (never-send-to-cloud override)
//   - Graceful fallback (Cloud error -> Local + user notice)
//   - Transparent interface (implements TtsBackend trait)
//
// Architecture:
//   VoiceRouter wraps both backends and delegates speak() calls to the
//   appropriate one based on VoiceConfig settings and runtime conditions.
//
// Usage:
//   let router = VoiceRouter::new(config, local_backend, cloud_backend);
//   router.initialize()?;
//   router.speak("Hello!")?;  // Automatically routes to correct backend
// ============================================================================

use super::{TtsBackend, TtsError};
use crate::config::VoiceConfig;
use std::sync::{Arc, Mutex};

// ----------------------------------------------------------------------------
// VoiceRouter
// ----------------------------------------------------------------------------
/// Smart TTS router that selects between local and cloud backends.
///
/// The router maintains two backends (local and cloud) and selects between
/// them based on VoiceConfig settings. It handles:
///   - Mode selection (local/cloud/auto)
///   - Privacy enforcement (never-send-to-cloud)
///   - Graceful fallback (cloud failure -> local)
///   - Transparent operation (looks like a single TtsBackend)
///
/// Fallback behavior:
///   - Cloud error -> automatically uses Local
///   - Prints warning to stderr so user knows what happened
///   - Does NOT crash or fail the speak() call
pub struct VoiceRouter {
    config: VoiceConfig,
    local_backend: Arc<dyn TtsBackend>,
    cloud_backend: Option<Arc<dyn TtsBackend>>,
    initialized: Mutex<bool>,
}

impl VoiceRouter {
    /// Create a new voice router with config and backends.
    ///
    /// Args:
    ///   config - VoiceConfig loaded from environment
    ///   local_backend - Local TTS (Piper), always available
    ///   cloud_backend - Cloud TTS (OpenAI), optional if API key missing
    ///
    /// Example:
    /// ```ignore
    /// let config = VoiceConfig::from_env();
    /// let local = Arc::new(PiperTtsBackend::new(...));
    /// let cloud = if config.is_cloud_available() {
    ///     Some(Arc::new(OpenAiTtsBackend::new(...)) as Arc<dyn TtsBackend>)
    /// } else {
    ///     None
    /// };
    /// let router = VoiceRouter::new(config, local, cloud);
    /// ```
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

    /// Get the backend to use for this request based on config.
    ///
    /// Decision logic:
    ///   1. Check privacy setting -> always Local if never-send-to-cloud
    ///   2. Check mode setting:
    ///      - Local -> always Local
    ///      - Cloud -> Cloud (returns None if unavailable)
    ///      - Auto -> Cloud if available, else Local
    ///
    /// Returns:
    ///   Some(backend) - Use this backend
    ///   None - Cloud requested but unavailable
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

    /// Attempt to speak using cloud, fall back to local on error.
    ///
    /// This method implements the fallback strategy:
    ///   1. Try cloud backend
    ///   2. If error, print warning to stderr
    ///   3. Fall back to local backend
    ///   4. Return local result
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

impl TtsBackend for VoiceRouter {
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

    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    fn name(&self) -> &str {
        // Return name based on what we're actually using
        if self.config.should_use_cloud() && self.cloud_backend.is_some() {
            "VoiceRouter(Cloud->Local)"
        } else {
            "VoiceRouter(Local)"
        }
    }
}

// ============================================================================
// USAGE EXAMPLES
// ============================================================================
//
// Basic setup (Auto mode):
// ```
// use talkos_core::config::VoiceConfig;
// use talkos_core::core::tts::{PiperTtsBackend, OpenAiTtsBackend, VoiceRouter};
//
// let config = VoiceConfig::from_env();
//
// // Local backend (always available)
// let piper = Arc::new(PiperTtsBackend::new(
//     "models/piper/piper",  // or "models/piper/piper.exe" on Windows
//     "models/piper/en_US-lessac-low.onnx"
// ));
//
// // Cloud backend (conditional)
// let openai = if let Some(api_key) = &config.openai_api_key {
//     Some(Arc::new(OpenAiTtsBackend::new(
//         api_key.clone(),
//         config.openai_model.clone(),
//         config.openai_voice.clone(),
//         config.openai_speed,
//     )) as Arc<dyn TtsBackend>)
// } else {
//     None
// };
//
// // Router (smart selection)
// let tts = VoiceRouter::new(config, piper, openai);
// tts.initialize()?;
//
// // Use it like any TTS backend
// tts.speak("Hello!")?;  // Routes to cloud or local based on config
// ```
//
// Force local mode:
// ```
// // Set env: TALKOS_VOICE_MODE=local
// let config = VoiceConfig::from_env();
// let router = VoiceRouter::new(config, local, cloud);
// router.speak("This uses Piper")?;
// ```
//
// Force cloud mode:
// ```
// // Set env: TALKOS_VOICE_MODE=cloud
// // Set env: OPENAI_API_KEY=sk-...
// let config = VoiceConfig::from_env();
// let router = VoiceRouter::new(config, local, cloud);
// router.speak("This uses OpenAI")?;
// ```
//
// Auto mode with fallback:
// ```
// // Set env: TALKOS_VOICE_MODE=auto
// // Set env: OPENAI_API_KEY=sk-...
// let config = VoiceConfig::from_env();
// let router = VoiceRouter::new(config, local, cloud);
//
// // If cloud is available and working: uses OpenAI
// // If cloud errors: automatically falls back to Piper
// router.speak("Automatic selection")?;
// ```
//
// Privacy mode:
// ```
// // Set env: TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD=1
// let config = VoiceConfig::from_env();
// let router = VoiceRouter::new(config, local, cloud);
// router.speak("Always uses Piper, never cloud")?;
// ```
//
// ============================================================================
// END OF FILE
// ============================================================================
