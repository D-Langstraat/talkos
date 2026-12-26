// ============================================================================
// File: talkos-core/src/core/skills/mod.rs
// Module: Skill System Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The skills module defines the capability layer for TalkOS.
//
// Components:
//   skill.rs      - SkillBackend trait (required interface)
//   registry.rs   - SkillRegistry (skill lookup + dispatch)
//   builtin/      - Built-in system skills provided by TalkOS
//
// New skills can be added by implementing SkillBackend and registering
// them inside the SkillRegistry.
// ============================================================================

pub mod builtin;
pub mod metadata;
pub mod registry;
pub mod skill;

// ============================================================================
// END OF FILE
// ============================================================================
