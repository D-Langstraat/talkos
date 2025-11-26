// ============================================================================
// File: talkos-core/src/core/skills/builtin/mod.rs
// Module: Built-in Skills Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module groups all built-in TalkOS skills that ship with the Core.
// These are foundational capabilities such as help, echo, open_app, and
// basic system information.
//
// New built-in skills can be added here and exposed to the SkillRegistry.
// ============================================================================

pub mod echo;
pub mod help;
pub mod open_app;
pub mod sys_info;

pub mod system_time;
pub mod system_list_dir;
pub mod system_calc;
pub mod system_memory_dump;
pub mod system_weather;

pub mod math_eval;
pub mod time_now;
pub mod uuid;

// ============================================================================
// END OF FILE
// ============================================================================
