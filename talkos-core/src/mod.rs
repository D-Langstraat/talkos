// ============================================================================
// File: talkos-core/src/core/mod.rs
// Module: Core Subsystem Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This file declares all submodules inside the TalkOS Core subsystem.
// Rust requires a `mod.rs` file within each module directory to register
// submodules so the compiler knows which `.rs` files belong to this namespace.
//
// TalkOS Core contains the system's internal logic layers:
//
//   • inference_router   — routes user text or speech to skills or inference
//   • policy             — safety / permission engine
//   • tasks              — background async task utilities
//   • types              — shared data structures
//   • memory             — durable memory subsystem (SQLite-backed)
//   • voice_input        — microphone capture layer (frames)
//   • stt                — speech-to-text backend abstraction
//   • speech_pipeline    — ties audio → STT → router into one flow
//
// Keeping all of these declarations in one file improves visibility and
// ensures other crates (Shell, Daemon, Skills Runtime) can import them
// consistently without guessing file paths.
// ============================================================================

// ----------------------------------------------------------------------------
// Inference Router
// ----------------------------------------------------------------------------
// Responsible for interpreting text and routing it to skills, inference
// engines, or fallback flows. Pure logic; no async or side-effects except
// memory logging.
//
pub mod inference_router;

// ----------------------------------------------------------------------------
// Policy Engine
// ----------------------------------------------------------------------------
// Encapsulates safety, permissions, and rule-based policies governing which
// actions the system may take.
//
pub mod policy;

// ----------------------------------------------------------------------------
// Task System
// ----------------------------------------------------------------------------
// Provides utilities for background work and async scheduling used by the
// daemon layer.
//
pub mod tasks;

// ----------------------------------------------------------------------------
// Shared Data Types
// ----------------------------------------------------------------------------
// Contains common structs, enums, and utility types used across Core.
//
pub mod types;

// ----------------------------------------------------------------------------
// Memory Cache
// ----------------------------------------------------------------------------
// SQLite-backed memory engine that stores episodic logs, breadcrumb KV pairs,
// and short-term conversational state.
//
pub mod memory;

// ----------------------------------------------------------------------------
// Voice Input Subsystem
// ----------------------------------------------------------------------------
// Captures microphone input and emits normalized `AudioFrame` slices for STT.
//
pub mod voice_input;

// ----------------------------------------------------------------------------
// Speech-to-Text Subsystem
// ----------------------------------------------------------------------------
// Provides a backend-agnostic STT interface (local, cloud, stub).
//
pub mod stt;

// ----------------------------------------------------------------------------
// Speech Pipeline Coordinator
// ----------------------------------------------------------------------------
// Binds voice input and STT together, transforms finalized transcripts into
// routeable text, and hands them off to the InferenceRouter.
//
pub mod speech_pipeline;

// ============================================================================
// END OF FILE
// ============================================================================
