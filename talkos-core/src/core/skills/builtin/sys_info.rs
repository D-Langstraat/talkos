// ============================================================================
// File: talkos-core/src/core/skills/builtin/sys_info.rs
// Module: Built-in Skill - system.info (v4 - TTS ENABLED)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns basic system information. This is a deterministic, safe,
// dependency-free stub intended to provide a unified format for real
// hardware and OS introspection in later TalkOS releases.
//
// Future expansion will include:
//   * kernel version
//   * memory usage
//   * CPU model / core count
//   * platform (Linux, Windows, Mac)
//   * uptime
//
// TTS Support:
//   * Provides speech-friendly system information
//   * Example: "TalkOS version 0.2.0, development edition"
//
// This placeholder keeps the JSON schema stable while allowing the
// implementation to evolve over time.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// SysInfoSkill
// ----------------------------------------------------------------------------

pub struct SysInfoSkill;

impl SkillBackend for SysInfoSkill {
    fn id(&self) -> &'static str {
        "system.info"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // Stub values. All fields are intentionally static for now.
        // They will be replaced by real OS detection in later versions.
        let data = json!({
            "talkos": {
                "edition": "dev",
                "version": env!("CARGO_PKG_VERSION"),
                "status": "alpha"
            },
            "platform": {
                "os_family": "unknown_stub",
                "kernel": "unknown_stub",
                "cpu_arch": "unknown_stub"
            },
            "notes": "system.info is running in stub mode; real introspection coming later"
        });

        // Speech-friendly summary
        let speech_text = concat!(
            "TalkOS version ",
            env!("CARGO_PKG_VERSION"),
            ", development edition, alpha status"
        )
        .to_string();

        SkillResult::ok_with_speech("System information (stub)", data, speech_text)
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
