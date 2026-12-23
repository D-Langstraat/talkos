// ============================================================================
// File: talkos-core/src/main.rs
// Module: TalkOS Core Daemon Entrypoint
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This binary launches the TalkOS Core subsystem. It initializes:
//   - logging
//   - persistent SQLite-backed memory
//   - the global SkillRegistry
//   - the InferenceRouter
//   - the IPC bus (v0.x, in-process transport)
// ----------------------------------------------------------------------------
// Notes
// -----
// The core daemon runs indefinitely and processes requests from the shell.
// All skills registered below must match the identifiers expected by the
// inference router and the shell's outbound messages.
// ============================================================================

mod config;
mod core;
mod engines;
mod interprocess_communication;
mod util;

use std::sync::Arc;

use crate::core::inference_router::InferenceRouter;
use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;

// ----------------------------------------------------------------------------
// Built-in Skills
// ----------------------------------------------------------------------------
// Each skill uses a consistent interface (SkillBackend) and provides:
//   - an id()
//   - optional init() logic
//   - execute() returning SkillResult
//
// These skills define the current feature surface for TalkOS Core.
//
// NOTE: HelpSkill and TimeNowSkill were intentionally removed from the codebase.
// ----------------------------------------------------------------------------

use crate::core::skills::builtin::echo::EchoSkill;
use crate::core::skills::builtin::help::HelpSkill;
use crate::core::skills::builtin::open_app::OpenAppSkill;
use crate::core::skills::builtin::sys_info::SysInfoSkill;
use crate::core::skills::builtin::system_calc::CalcSkill;
use crate::core::skills::builtin::system_list_dir::ListDirSkill;
use crate::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use crate::core::skills::builtin::system_time::SystemTimeSkill;
use crate::core::skills::builtin::system_weather::WeatherSkill;
use crate::core::skills::builtin::uuid::UuidSkill;

use crate::interprocess_communication::bus::IpcBus;

// ============================================================================
// CORE DAEMON ENTRYPOINT
// ============================================================================
fn main() {
    println!("TalkOS Core Daemon Starting...");

    // Initialize logging subsystem
    util::logging::init();

    // Create and load persistent memory (SQLite-backed)
    let memory = MemoryCache::new().expect("Failed to initialize TalkOS Memory");

    // ------------------------------------------------------------------------
    // Build SkillRegistry
    // ------------------------------------------------------------------------
    // The registry holds all skills available to the inference router.
    // Each skill is stored behind Arc for shared access across threads.
    // ------------------------------------------------------------------------
    let mut registry = SkillRegistry::new();

    registry.register("echo", Arc::new(EchoSkill));
    registry.register("open_app", Arc::new(OpenAppSkill));
    registry.register("sys_info", Arc::new(SysInfoSkill));
    registry.register("system_time", Arc::new(SystemTimeSkill));
    registry.register("list_dir", Arc::new(ListDirSkill));
    registry.register("calc", Arc::new(CalcSkill));
    registry.register(
        "memory_dump",
        Arc::new(MemoryDumpSkill {
            memory: memory.clone(),
        }),
    );
    registry.register("weather", Arc::new(WeatherSkill));
    registry.register("uuid", Arc::new(UuidSkill));
    registry.register("help", Arc::new(HelpSkill));

    // Promote registry to shared reference
    let registry = Arc::new(registry);

    // ------------------------------------------------------------------------
    // Inference Router
    // ------------------------------------------------------------------------
    // Responsible for:
    //   - skill selection
    //   - argument extraction
    //   - hybrid routing (exact + semantic)
    // ------------------------------------------------------------------------
    let router = InferenceRouter::new(memory, Arc::clone(&registry));

    // ------------------------------------------------------------------------
    // IPC Bus Startup
    // ------------------------------------------------------------------------
    // The bus accepts messages from the shell and forwards them
    // to the inference router. This will evolve as TalkOS introduces
    // process separation and network-capable IPC versions.
    // ------------------------------------------------------------------------
    let mut bus = IpcBus::new();
    bus.start(&router);

    println!("TalkOS Core Daemon Running.");
}

// ============================================================================
// END OF FILE
// ============================================================================
