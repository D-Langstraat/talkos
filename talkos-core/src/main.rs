// -------------------------------------------------------------
// File: talkos-core/src/main.rs
// -------------------------------------------------------------
// TalkOS Core Daemon
// Entry point for the inference-native backend.
// -------------------------------------------------------------
//
// This executable bootstraps:
//   • logging
//   • persistent memory engine (SQLite-backed)
//   • inference router
//   • IPC bus simulation (v0.x)
// -------------------------------------------------------------

mod core;
mod interprocess_communication;
mod engines;
mod config;
mod util;

use crate::core::inference_router::InferenceRouter;
use crate::core::memory::MemoryCache;
use crate::interprocess_communication::bus::IpcBus;

fn main() {
    println!("🚀 TalkOS Core Daemon Starting…");

    // Initialize logging subsystem
    util::logging::init();

    // Persistent SQLite-backed memory engine
    let memory = MemoryCache::new().expect("Failed to initialize TalkOS Memory");

    // Create inference router with connected memory
    let router = InferenceRouter::new(memory);

    // Start IPC bus (requires &router, not router)
    let mut bus = IpcBus::new();
    bus.start(&router);

    println!("🟢 TalkOS Core Daemon Running.");
}
