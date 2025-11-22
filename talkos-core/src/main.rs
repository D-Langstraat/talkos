// core daemon
mod core;
mod ipc;
mod engines;
mod config;
mod util;

use crate::core::inference_router::InferenceRouter;
use crate::ipc::bus::IpcBus;

fn main() {
    println!("🚀 TalkOS Core Daemon Starting…");

    // Initialize logging
    util::logging::init();

    // Load configuration
    let router = InferenceRouter::new();

    // Start IPC bus (event loop)
    let mut bus = IpcBus::new();
    bus.start(router);

    println!("🟢 TalkOS Core Daemon Running.");
}
