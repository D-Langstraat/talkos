// ============================================================================
// File: talkos-core/src/core/mod.rs
// Module: Core Subsystem Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This file declares all submodules that make up the TalkOS Core subsystem.
// Rust requires each module directory to contain a `mod.rs` file, which lists
// the individual `.rs` files that belong to this namespace.
//
// Keeping all core modules declared in one place ensures clarity, prevents
// forgotten files, and allows other parts of the system such as IPC, Shell,
// and the Skills Runtime to import core functionality cleanly.
// ============================================================================

// ----------------------------------------------------------------------------
// Inference Router
// ----------------------------------------------------------------------------
// Responsible for interpreting user text or speech and routing it to the
// correct subsystem (skills, inference engines, or fallback logic).
pub mod inference_router;

// ----------------------------------------------------------------------------
// Policy Engine
// ----------------------------------------------------------------------------
// Centralizes permission rules, safety checks, and user-defined constraints.
pub mod policy;

// ----------------------------------------------------------------------------
// Task System
// ----------------------------------------------------------------------------
// Supports background tasks, internal scheduling, and async operations that the
// daemon will perform behind the scenes.
pub mod tasks;

// ----------------------------------------------------------------------------
// Shared Data Types
// ----------------------------------------------------------------------------
// Basic data structures used across Core modules.
pub mod types;

// ----------------------------------------------------------------------------
// Memory Cache
// ----------------------------------------------------------------------------
// Provides TalkOS with a lightweight short-term memory layer used during
// inference, conversation, and skill routing.
pub mod memory;

// ----------------------------------------------------------------------------
// Skills Subsystem
// ----------------------------------------------------------------------------
// Defines the SkillBackend trait, the SkillRegistry, and built-in TalkOS
// system skills. Skills are actionable capabilities triggered by the router.
pub mod skills;

// ----------------------------------------------------------------------------
// Voice Input Subsystem
// ----------------------------------------------------------------------------
// Captures microphone audio and emits normalized AudioFrame slices.
pub mod voice_input;

// ----------------------------------------------------------------------------
// Speech-to-Text Backend
// ----------------------------------------------------------------------------
// Converts AudioFrame data into Partial and Final STT results.
pub mod stt;

// ----------------------------------------------------------------------------
// Speech Pipeline Coordinator
// ----------------------------------------------------------------------------
// Bridges voice input and STT backends into a unified streaming pipeline.
pub mod speech_pipeline;

// ============================================================================
// END OF FILE
// ============================================================================
