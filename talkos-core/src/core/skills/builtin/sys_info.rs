// ============================================================================
// File: talkos-core/src/core/skills/builtin/sys_info.rs
// Module: Built-in Skill: System Info (STUB)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells which version of TalkOS is running. Everything else is a STUB: the
// system, the kernel and the processor are fixed texts that say so, and nothing
// is read from the computer.
//
//   - The fields are there already so that their names stay the same when they
//     get real values.
//   - Spoken is only the version, for example "TalkOS version 0.2.0,
//     development edition, alpha status".
//
// TODO: read the real system, kernel version and processor. Memory, number of
// cores and uptime have no fields yet.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

/// The skill that tells the version. It holds no data.
pub struct SysInfoSkill;

impl SkillBackend for SysInfoSkill {
    /// Returns the fixed name of this skill. The shell registers it as
    /// "sys_info".
    fn id(&self) -> &'static str {
        "system.info"
    }

    /// Returns the version, with STUB values for the platform. The arguments
    /// are not used.
    fn execute(&self, _args: Value) -> SkillResult {
        // STUB: only the version is real, taken from Cargo.toml when this is
        // compiled. All "unknown_stub" values are fixed.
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

// END OF FILE
