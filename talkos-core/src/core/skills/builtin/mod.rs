// ============================================================================
// File: talkos-core/src/core/skills/builtin/mod.rs
// Module: Built-in Skills Root (v3.2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Central index for all built-in TalkOS skills.
//
// Rules:
//   1. Each skill lives in its own file in this directory.
//   2. Each file defines a SkillBackend implementation.
//   3. This module ONLY exposes submodules; it performs no logic.
//   4. When adding or removing a built-in skill, update this file.
//
// This version reflects the current TalkOS layout:
//   - help.rs lists all available skills
//   - math_eval.rs has been removed (merged into system_calc.rs)
//   - time_now.rs has been removed
// ============================================================================

// Core debugging and utility skills
pub mod echo;
pub mod open_app;
pub mod sys_info;

// System capability skills
pub mod help;
pub mod system_calc;
pub mod system_list_dir;
pub mod system_memory_dump;
pub mod system_time;
pub mod system_weather;

// User-oriented or extended builtin skills
pub mod uuid;

// ============================================================================
// END OF FILE
// ============================================================================
