// ============================================================================
// File: talkos-core/src/config/mod.rs
// Module: Configuration System
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module owns TalkOS Core configuration loading:
//   - defaults
//   - user config
//   - system config
//   - env overrides
//
// Currently implements:
//   - voice_config - Voice/TTS mode selection and provider settings
//
// Future additions:
//   - core_config - Routing, memory, policy settings
//   - network_config - API endpoints, timeouts, retries
//   - ui_config - Shell, display, accessibility settings
// ============================================================================

pub mod voice_config;

// Re-export for convenience
// VoiceMode is currently unused
pub use voice_config::VoiceConfig;

// ============================================================================
// END OF FILE
// ============================================================================
