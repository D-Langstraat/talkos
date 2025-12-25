// ============================================================================
// File: talkos-core/src/config/voice_config.rs
// Module: Voice Configuration (TTS Mode Selection)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Centralized configuration for TalkOS voice/TTS subsystem.
// Supports:
//   - Mode selection: Local (Piper) vs Cloud (OpenAI) vs Auto (smart fallback)
//   - Privacy controls: never-send-to-cloud enforcement
//   - Provider settings: OpenAI API credentials and voice parameters
//
// Configuration is loaded from environment variables at runtime.
// ============================================================================

use std::env;

// ----------------------------------------------------------------------------
// VoiceMode Enum
// ----------------------------------------------------------------------------
/// Operating mode for voice synthesis (TTS).
///
/// - Local: Always use local Piper TTS (offline, private, no cost)
/// - Cloud: Always use cloud TTS API (low latency, high quality, requires network)
/// - Auto: Use cloud when available, fallback to local on error/offline
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMode {
    Local,
    Cloud,
    Auto,
}

impl VoiceMode {
    /// Parse mode from string (case-insensitive).
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "local" => Some(VoiceMode::Local),
            "cloud" => Some(VoiceMode::Cloud),
            "auto" => Some(VoiceMode::Auto),
            _ => None,
        }
    }
}

impl Default for VoiceMode {
    fn default() -> Self {
        VoiceMode::Local  // Privacy-first default
    }
}

// ----------------------------------------------------------------------------
// VoiceConfig Struct
// ----------------------------------------------------------------------------
/// Complete configuration for TalkOS voice/TTS subsystem.
///
/// Loaded from environment variables:
///   - TALKOS_VOICE_MODE: "local" | "cloud" | "auto" (default: "local")
///   - TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD: "1" | "0" (default: "0")
///   - OPENAI_API_KEY: OpenAI API key (required for cloud mode)
///   - TALKOS_OPENAI_MODEL: TTS model (default: "tts-1")
///   - TALKOS_OPENAI_VOICE: Voice name (default: "alloy")
///   - TALKOS_OPENAI_SPEED: Speech speed 0.25-4.0 (default: "1.0")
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

    /// OpenAI TTS model to use ("tts-1" or "tts-1-hd")
    pub openai_model: String,

    /// OpenAI voice selection
    /// Options: "alloy", "echo", "fable", "onyx", "nova", "shimmer"
    pub openai_voice: String,

    /// Speech speed multiplier (0.25 to 4.0)
    pub openai_speed: f32,
}

impl VoiceConfig {
    /// Load configuration from environment variables with sensible defaults.
    ///
    /// This is the primary constructor - call this at startup.
    pub fn from_env() -> Self {
        // Parse mode
        let mode = env::var("TALKOS_VOICE_MODE")
            .ok()
            .and_then(|s| VoiceMode::from_str(&s))
            .unwrap_or_default();

        // Parse privacy flag
        let privacy_never_send_to_cloud = env::var("TALKOS_PRIVACY_NEVER_SEND_TO_CLOUD")
            .ok()
            .map(|s| s == "1" || s.to_lowercase() == "true")
            .unwrap_or(false);

        // OpenAI settings
        let openai_api_key = env::var("OPENAI_API_KEY").ok();

        let openai_model = env::var("TALKOS_OPENAI_MODEL")
            .unwrap_or_else(|_| "tts-1".to_string());

        let openai_voice = env::var("TALKOS_OPENAI_VOICE")
            .unwrap_or_else(|_| "alloy".to_string());

        let openai_speed = env::var("TALKOS_OPENAI_SPEED")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1.0)
            .clamp(0.25, 4.0);  // OpenAI API limits

        Self {
            mode,
            privacy_never_send_to_cloud,
            openai_api_key,
            openai_model,
            openai_voice,
            openai_speed,
        }
    }

    /// Create config with explicit values (for testing).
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
            openai_model: "tts-1".to_string(),
            openai_voice: "alloy".to_string(),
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
    ///   - If privacy_never_send_to_cloud: always Local
    ///   - If mode=Local: always Local
    ///   - If mode=Cloud: Cloud (will error if not available)
    ///   - If mode=Auto: Cloud if available, else Local
    ///
    /// Returns: true for Cloud, false for Local
    pub fn should_use_cloud(&self) -> bool {
        // Privacy override: never use cloud
        if self.privacy_never_send_to_cloud {
            return false;
        }

        match self.mode {
            VoiceMode::Local => false,
            VoiceMode::Cloud => true,  // Caller must handle error if unavailable
            VoiceMode::Auto => self.is_cloud_available(),
        }
    }

    /// Validate configuration and return warnings/errors.
    ///
    /// Returns a list of validation messages (warnings or errors).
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

    /// Print current configuration (for debugging/startup logs).
    pub fn print_summary(&self) {
        println!("=== Voice/TTS Configuration ===");
        println!("Mode:                 {:?}", self.mode);
        println!("Privacy (never cloud): {}", self.privacy_never_send_to_cloud);
        println!("Cloud available:      {}", self.is_cloud_available());
        println!("Effective backend:    {}",
            if self.should_use_cloud() { "Cloud (OpenAI)" } else { "Local (Piper)" }
        );

        if self.is_cloud_available() {
            println!("OpenAI model:         {}", self.openai_model);
            println!("OpenAI voice:         {}", self.openai_voice);
            println!("OpenAI speed:         {}", self.openai_speed);
        }

        println!("================================");
    }
}

impl Default for VoiceConfig {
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
// ============================================================================
// END OF FILE
// ============================================================================
