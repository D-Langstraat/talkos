// ============================================================================
// TalkOS Core Library Entry Point (lib.rs)
// ============================================================================
//
// This file defines the *public surface* of the TalkOS Core crate. When other
// crates - such as talkos-shell or the future skills runtime - import
// `talkos_core`, THIS is the file that determines what is visible.
//
// The TalkOS Core is made up of several logical subsystems:
//
//   1. core/                        -> Inference + memory + policy
//   2. interprocess_communication/  -> Message passing between processes
//   3. engines/                     -> Local or cloud inference backends
//   4. config/                      -> System-wide configuration loading
//   5. util/                        -> Shared helpers (logging, parsing, etc.)
//
// This `lib.rs` simply "re-exports" each major subsystem so the crate forms
// a clean, well-organized public API.
//
// Example for other crates:
//
//     use talkos_core::core::inference_router::InferenceRouter;
//     use talkos_core::interprocess_communication::messages::IpcMessage;
//
// All of this becomes possible because of the modules declared below.
// ============================================================================

// -----------------------------------------------------------------------------
// 1. CORE SUBSYSTEM
// -----------------------------------------------------------------------------
// This directory holds the HEART of TalkOS Core. These modules run the
// inference router, handle conversational memory, define routing policies,
// and define task structures.
//
// In the long run this becomes the brain stem of TalkOS Core.
// -----------------------------------------------------------------------------
pub mod core;
// Inside that folder you will find files like:
//   - inference_router.rs   - routes user messages to skills or inference
//   - memory.rs             - in-RAM short-term memory cache
//   - policy.rs             - early safety / routing rules
//   - tasks.rs              - background task scheduler (future)
//   - typres.rs             - shared types for the core subsystem

// -----------------------------------------------------------------------------
// 2. INTERPROCESS COMMUNICATION (IPC)
// -----------------------------------------------------------------------------
// This subsystem handles message passing between TalkOS Core and other areas
//
// This subsystem defines:
//   - bus.rs      - how messages move through the system
//   - messages.rs - strongly-typed message shapes
//   - codec.rs    - serialization / deserialization layer
//
// TALKOS-SHELL and the future Python skills runtime BOTH communicate
// with the Core through these types.
// -----------------------------------------------------------------------------
pub mod interprocess_communication;

// -----------------------------------------------------------------------------
// 3. INFERENCE ENGINES
// -----------------------------------------------------------------------------
// This folder will hold implementations for local and cloud inference engines.
//
// For example:
//   - engine_local.rs  - runs lightweight LLMs on-device
//   - engine_cloud.rs  - forwards prompts to TalkOS Cloud (future)
//   - engine_auto.rs   - chooses best engine based on policy
//
// v0.1 may keep this empty or lightly stubbed.
// -----------------------------------------------------------------------------
pub mod engines;

// -----------------------------------------------------------------------------
// 4. CONFIGURATION SYSTEM
// -----------------------------------------------------------------------------
// Everything related to loading configuration values for the Core goes here:
//   - reading TOML/YAML files
//   - loading defaults
//   - environment variable overrides
//
// Eventually, TalkOS will have a real configuration hierarchy across:
//   - system-wide config
//   - user-level config
//   - per-session overrides
// -----------------------------------------------------------------------------
pub mod config;

// -----------------------------------------------------------------------------
// 5. UTILITIES (HELPER FUNCTIONS)
// -----------------------------------------------------------------------------
// Shared helpers used across other parts of TalkOS Core.
//
// Examples:
//   - logging.rs     - timestamped log output (already in use)
//   - time.rs        - helpers for timestamps and intervals
//   - idgen.rs       - request/session ID generators (future)
//   - errors.rs      - unified Core error system (future)
//
// These are leaf modules - no business logic, only helpers.
// -----------------------------------------------------------------------------
pub mod util;

// ============================================================================
// PUBLIC API RE-EXPORTS
// ============================================================================
// Re-export commonly used types and functions for convenience.

// Repository root path resolution (ST-0595)
pub use core::fs::repo_root::{repo_root, resolve_repo_path, RepoPathError};

// ============================================================================
// END OF TALKOS CORE LIBRARY ENTRY
// ============================================================================
//
// With these modules exported, the Core crate exposes a stable, organized,
// beginner-friendly API surface that grows cleanly as TalkOS becomes a fully
// inference-native operating system.
//
// Any crate that depends on talkos-core can now write:
//
//     use talkos_core::core::inference_router::InferenceRouter;
//     use talkos_core::{resolve_repo_path, RepoPathError};
//
// ============================================================================

/// Helpers for tests, here and in other crates.
#[cfg(any(test, feature = "testing"))]
pub mod testing;
