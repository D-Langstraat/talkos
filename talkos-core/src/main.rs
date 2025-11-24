// ---------------------------------------------
// TalkOS Core Daemon
// Entry point for the inference-native backend.
// ---------------------------------------------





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

    // Initialize logging subsystem (stdout + env-based levels)
    util::logging::init();

    // Create shared in-RAM memory (v0.1)
    // The same memory handle will be used by the router and,
    // in future versions, by other subsystems like tasks or policy.
    let memory = MemoryCache::new();

    // Create the inference router with connected memory.
    // The router will store conversational breadcrumbs
    // and contextual signals into this memory cache.
    let router = InferenceRouter::new(memory);

    // Start IPC bus event loop.
    // In early versions this is a simulated loop; later this will be
    // async and accept real messages from talkos-shell and skills runtime.
    let mut bus = IpcBus::new();
    bus.start(router);

    println!("🟢 TalkOS Core Daemon Running.");
}
