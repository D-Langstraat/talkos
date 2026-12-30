// ============================================================================
// File: talkos-core/src/core/skills/mod.rs
// Module: Skill System Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A skill is one thing that TalkOS can do when it is asked by name, like
// telling the time. This folder holds the skills and what they have in common.
//
//   skill.rs     - what every skill has to implement, and the form of a result
//   registry.rs  - finds a skill by its name and runs it
//   metadata.rs  - describes the skills for the AI router
//   builtin/     - the skills that come with TalkOS
//
// A new skill implements SkillBackend and is registered in the SkillRegistry.
//
// library.rs is an older version of metadata.rs. It is not named below, so it
// is not part of the build.
// ============================================================================

pub mod builtin;
pub mod metadata;
pub mod registry;
pub mod skill;

// END OF FILE
