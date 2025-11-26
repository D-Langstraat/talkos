// ============================================================================
// File: talkos-core/src/main.rs
// Module: TalkOS Core Daemon Entrypoint
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This binary starts the TalkOS Core subsystem. It initializes:
//   - logging
//   - persistent memory (SQLite)
//   - the global SkillRegistry
//   - the InferenceRouter
//   - the IPC bus (v0.x in-process)
// ============================================================================

mod core;
mod interprocess_communication;
mod engines;
mod config;
mod util;

use std::sync::Arc;

use crate::core::memory::MemoryCache;
use crate::core::inference_router::InferenceRouter;
use crate::core::skills::registry::SkillRegistry;

// Built-in skills
use crate::core::skills::builtin::echo::EchoSkill;
use crate::core::skills::builtin::help::HelpSkill;
use crate::core::skills::builtin::open_app::OpenAppSkill;
use crate::core::skills::builtin::sys_info::SysInfoSkill;
use crate::core::skills::builtin::system_time::SystemTimeSkill;
use crate::core::skills::builtin::system_list_dir::ListDirSkill;
use crate::core::skills::builtin::system_calc::CalcSkill;
use crate::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use crate::core::skills::builtin::system_weather::WeatherSkill;
use crate::core::skills::builtin::math_eval::MathEvalSkill;
use crate::core::skills::builtin::time_now::TimeNowSkill;
use crate::core::skills::builtin::uuid::UuidSkill;

use crate::interprocess_communication::bus::IpcBus;

// ============================================================================
// CORE DAEMON ENTRYPOINT
// ============================================================================
fn main() {
    println!("TalkOS Core Daemon Starting...");

    // Initialize logging
    util::logging::init();

    // Persistent SQLite-backed memory
    let memory = MemoryCache::new()
        .expect("Failed to initialize TalkOS Memory");

    // ------------------------------------------------------------------------
    // Build and populate SkillRegistry
    // ------------------------------------------------------------------------
    let mut registry = SkillRegistry::new();

    registry.register(Box::new(EchoSkill));
    registry.register(Box::new(HelpSkill));
    registry.register(Box::new(OpenAppSkill));
    registry.register(Box::new(SysInfoSkill));
    registry.register(Box::new(SystemTimeSkill));
    registry.register(Box::new(ListDirSkill));
    registry.register(Box::new(CalcSkill));
    registry.register(Box::new(MemoryDumpSkill { memory: memory.clone() }));
    registry.register(Box::new(WeatherSkill));
    registry.register(Box::new(MathEvalSkill));
    registry.register(Box::new(TimeNowSkill));
    registry.register(Box::new(UuidSkill));

    let registry = Arc::new(registry);

    // ------------------------------------------------------------------------
    // Create inference router (memory + shared skill registry)
    // ------------------------------------------------------------------------
    let router = InferenceRouter::new(memory, Arc::clone(&registry));

    // ------------------------------------------------------------------------
    // Start IPC bus
    // ------------------------------------------------------------------------
    let mut bus = IpcBus::new();
    bus.start(&router);

    println!("TalkOS Core Daemon Running.");
}

// ============================================================================
// END OF FILE
// ============================================================================
