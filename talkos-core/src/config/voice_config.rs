// ============================================================================
// File: talkos-core/src/config/voice_config.rs
// Module: Voice Configuration (where speech is made)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Holds the settings for how TalkOS speaks: on this computer with Piper, in
// the cloud with OpenAI, or in the cloud when that is possible. The shell
// (talkos-shell) loads them once at start and hands them to the voice router
// in core/tts/router.rs, which picks the backend.
//
//   - Source: only environment variables. They are listed at VoiceConfig.
//   - Privacy: one flag forbids the cloud, and it is stronger than the mode.
//   - Default: local, so nothing is sent anywhere unless someone asks for it.
//   - Limit: this file only answers what the settings say. It does not speak
//     and does not check that a key works.
// ============================================================================

use std::env;

// ----------------------------------------------------------------------------
// VoiceMode Enum
// ----------------------------------------------------------------------------
/// Operating mode for voice synthesis (TTS).
///
/// - Local: always Piper on this computer (offline, private, no cost)
/// - Cloud: the OpenAI voice, which needs a network and a key
/// - Auto: the cloud when a key is set and privacy allows it, else local
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceMode {
    #[default]
    Local,
    Cloud,
    Auto,
}

impl VoiceMode {
    /// Parse mode from string (case-insensitive).
    ///
    /// Returns None for any other word, so the caller can use the default.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "local" => Some(VoiceMode::Local),
            "cloud" => Some(VoiceMode::Cloud),
            "auto" => Some(VoiceMode::Auto),
            _ => None,
        }
    }
}

// ----------------------------------------------------------------------------
// VoiceConfig Struct
// ----------------------------------------------------------------------------
/// Complete configuration for TalkOS voice/TTS subsystem.
///
/// Loaded from environment variables:
///   - TALKOS_VOICE_MODE: "local" | "cloud" | "auto" (default: "local")
///   - TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD: "1" or "true" forbids the cloud
///   - OPENAI_API_KEY: OpenAI API key (required for cloud mode)
///   - TALKOS_OPENAI_VOICE: Voice name (default: "cedar")
///   - TALKOS_OPENAI_SPEED: Speech speed 0.25-4.0 (default: "1.0")
///
/// The names of the variables and their defaults are listed above. Values that
/// can not be read count as not set.
#[derive(Debug, Clone)]
pub struct VoiceConfig {
    /// TTS operating mode (local/cloud/auto)
    pub mode: VoiceMode,

    /// Privacy enforcement: if true, NEVER send audio/text to cloud APIs
    /// (overrides mode setting - forces local even if mode=cloud)
    pub privacy_never_send_to_cloud: bool,

    // --- OpenAI Cloud TTS Settings ---
    /// OpenAI API key (required for cloud mode)
    pub openai_api_key: Option<String>,

    /// OpenAI voice selection
    /// Options: see `VOICES` in core/tts/openai_backend.rs
    pub openai_voice: String,

    /// Speech speed multiplier (0.25 to 4.0)
    pub openai_speed: f32,
}

impl VoiceConfig {
    /// Load configuration from environment variables with sensible defaults.
    ///
    /// This is the primary constructor - call this at startup.
    ///
    /// A missing or unreadable variable is no error. The speed is moved into
    /// the range that OpenAI takes.
    pub fn from_env() -> Self {
        // Parse mode
        let mode = env::var("TALKOS_VOICE_MODE")
            .ok()
            .and_then(|s| VoiceMode::parse(&s))
            .unwrap_or_default();

        // Parse privacy flag
        let privacy_never_send_to_cloud = env::var("TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD")
            .ok()
            .map(|s| s == "1" || s.to_lowercase() == "true")
            .unwrap_or(false);

        // OpenAI settings
        let openai_api_key = env::var("OPENAI_API_KEY").ok();

        let openai_voice = env::var("TALKOS_OPENAI_VOICE").unwrap_or_else(|_| "cedar".to_string());

        let openai_speed = env::var("TALKOS_OPENAI_SPEED")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1.0)
            .clamp(0.25, 4.0); // OpenAI API limits

        Self {
            mode,
            privacy_never_send_to_cloud,
            openai_api_key,
            openai_voice,
            openai_speed,
        }
    }

    /// Create config with explicit values (for testing).
    ///
    /// Voice and speed get their defaults.
    #[allow(dead_code)]
    pub fn new(
        mode: VoiceMode,
        privacy_never_send_to_cloud: bool,
        openai_api_key: Option<String>,
    ) -> Self {
        Self {
            mode,
            privacy_never_send_to_cloud,
            openai_api_key,
            openai_voice: "cedar".to_string(),
            openai_speed: 1.0,
        }
    }

    /// Check if cloud TTS is available (API key present + privacy allows).
    ///
    /// Returns true if:
    ///   - OpenAI API key is configured
    ///   - Privacy setting allows cloud usage
    pub fn is_cloud_available(&self) -> bool {
        self.openai_api_key.is_some() && !self.privacy_never_send_to_cloud
    }

    /// Determine the effective TTS backend to use based on config + readiness.
    ///
    /// Logic:
    /// - If privacy_never_send_to_cloud: always local
    /// - If mode=Local: always local
    /// - If mode=Cloud: always cloud, even without a key. The caller has to
    ///   handle that; the voice router then speaks with Piper.
    /// - If mode=Auto: cloud if available, else local
    ///
    /// Returns true for cloud and false for local.
    pub fn should_use_cloud(&self) -> bool {
        // Privacy override: never use cloud
        if self.privacy_never_send_to_cloud {
            return false;
        }

        match self.mode {
            VoiceMode::Local => false,
            VoiceMode::Cloud => true, // Caller must handle error if unavailable
            VoiceMode::Auto => self.is_cloud_available(),
        }
    }

    /// Validate configuration and return warnings/errors.
    ///
    /// Returns a list of validation messages (warnings or errors).
    ///
    /// The list is empty when nothing is wrong. Nothing is changed here.
    pub fn validate(&self) -> Vec<String> {
        let mut messages = Vec::new();

        // Check for cloud mode without API key
        if matches!(self.mode, VoiceMode::Cloud) && self.openai_api_key.is_none() {
            messages.push(
                "WARN: TALKOS_VOICE_MODE=cloud but OPENAI_API_KEY not set. \
                 Cloud TTS will fail. Set API key or use mode=local/auto."
                    .to_string(),
            );
        }

        // Check for privacy conflict
        if self.privacy_never_send_to_cloud && matches!(self.mode, VoiceMode::Cloud) {
            messages.push(
                "WARN: TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD=1 but TALKOS_VOICE_MODE=cloud. \
                 Privacy setting will override - using local TTS only."
                    .to_string(),
            );
        }

        // Check speed range
        if self.openai_speed < 0.25 || self.openai_speed > 4.0 {
            messages.push(format!(
                "WARN: TALKOS_OPENAI_SPEED={} is outside valid range [0.25, 4.0]. \
                 Will be clamped.",
                self.openai_speed
            ));
        }

        messages
    }

    /// Prints one line that names the backend in use, for the start of a program.
    pub fn print_summary(&self) {
        println!(
            "Effective backend: {}",
            if self.should_use_cloud() {
                "Cloud (OpenAI)"
            } else {
                "Local (Piper)"
            }
        );

        if self.is_cloud_available() {
            // println!("Model/Voice:          {}", self.openai_voice);
        }
    }
}

impl Default for VoiceConfig {
    /// Returns the safe setup: local speech, no key, and the cloud not
    /// forbidden.
    fn default() -> Self {
        Self::new(VoiceMode::Local, false, None)
    }
}

// ============================================================================
// USAGE EXAMPLES
// ============================================================================
//
// Load from environment:
// ```
// let config = VoiceConfig::from_env();
// config.print_summary();
//
// if config.should_use_cloud() {
//     // Use OpenAI TTS
// } else {
//     // Use Piper TTS
// }
// ```
//
// Test different modes:
// ```
// // Force local
// std::env::set_var("TALKOS_VOICE_MODE", "local");
// let config = VoiceConfig::from_env();
// assert_eq!(config.mode, VoiceMode::Local);
//
// // Try cloud with API key
// std::env::set_var("TALKOS_VOICE_MODE", "cloud");
// std::env::set_var("OPENAI_API_KEY", "sk-...");
// let config = VoiceConfig::from_env();
// assert!(config.should_use_cloud());
// ```
//

// END OF FILE
