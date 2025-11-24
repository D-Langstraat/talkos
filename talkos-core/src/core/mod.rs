//
// core/mod.rs
// --------------
// This file declares all submodules that make up the TalkOS core subsystem.
//
// In Rust, every folder used as a module must have a `mod.rs` file.
// This file tells Rust which `.rs` files inside this folder should be
// treated as part of the `core` module.
//
// This keeps the codebase organized and ensures other modules
// (like IPC or Shell) can access core functionality.
//

// The inference router is responsible for deciding how TalkOS processes input.
// Later it will choose between local inference, cloud inference, or skills.
pub mod inference_router;

// The policy engine will enforce safety rules, user preferences,
// and permission boundaries. This is where "allowed actions" will live.
pub mod policy;

// The task module will handle background tasks, async operations,
// and scheduling work for the daemon.
pub mod tasks;

// Shared data types used across the core subsystem.
// Useful for keeping the code organized as TalkOS grows.
pub mod types;

// The memory module will act as TalkOS' "short-term memory" or cache.
// It may track recent queries, user context, etc.
pub mod memory;
