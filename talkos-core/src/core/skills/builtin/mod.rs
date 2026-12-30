// ============================================================================
// File: talkos-core/src/core/skills/builtin/mod.rs
// Module: Built-in Skills Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lists all files with built-in skills. The shell registers them when it
// starts; weather is also used by the assistant itself.
//
//   - Every skill has its own file here with one type that implements
//     SkillBackend.
//   - This file only names the modules and does nothing itself.
//   - Whoever adds or removes a skill has to change this list.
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

// END OF FILE
