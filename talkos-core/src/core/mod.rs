// ============================================================================
// File: talkos-core/src/core/mod.rs
// Module: Core Subsystem Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This file declares all submodules that make up the TalkOS Core subsystem.
//
// Rust requires each directory-based module to include a `mod.rs` file,
// which acts as the namespace root. Keeping every core module listed here
// ensures clarity, prevents missing submodules, and allows other subsystems
// (Shell, IPC Bus, Skills Runtime, etc.) to import Core functionality
// cleanly and consistently.
// ============================================================================

// ----------------------------------------------------------------------------
// Inference Router
// ----------------------------------------------------------------------------
// Interprets incoming user text or speech and generates a routing decision.
// The decision may trigger:
//   - skill execution
//   - inference engine calls
//   - fallback responses
//   - safety / policy checks
pub mod inference_router;

/// Which version this is, written like Ubuntu does. A part that comes before
/// the whole of it, "0.5.26~web1", is older than "0.5.26".
pub fn this_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| env!("CARGO_PKG_VERSION").replacen('-', "~", 1))
}

// ----------------------------------------------------------------------------
// Policy Engine
// ----------------------------------------------------------------------------
// Centralizes permission rules, safety constraints, and user-defined limits.
// This layer executes before routing decisions propagate to skills.
pub mod policy;

// ----------------------------------------------------------------------------
// Task System
// ----------------------------------------------------------------------------
// Manages internal background work such as:
//   - cleanup routines
//   - periodic maintenance
//   - async job runners (future)
// A stub implementation exists today and will expand over time.
pub mod tasks;

// ----------------------------------------------------------------------------
// Shared Data Types
// ----------------------------------------------------------------------------
// Defines simple structs and enums used across Core (e.g., request/response
// types, inference metadata, router output).
pub mod timers;
pub mod todos;
pub mod types;
pub mod undo;

// ----------------------------------------------------------------------------
// Memory Cache
// ----------------------------------------------------------------------------
// Provides durable KV memory and episodic event logging with timestamped
// records stored in a local SQLite database. Used heavily by routing,
// conversation tracking, and system skills.
pub mod chat_name;
pub mod chat_pictures;
pub mod keep;
pub mod keys;
pub mod lang;
pub mod manual;
pub mod memory;
pub mod numbers;

// ----------------------------------------------------------------------------
// Skills Subsystem
// ----------------------------------------------------------------------------
// Defines:
//   - SkillBackend trait
//   - SkillResult and SkillRegistry
//   - All built-in TalkOS system skills
//
// Skills represent actionable capabilities triggered by the router or shell.
pub mod skills;

// ----------------------------------------------------------------------------
// Voice Input Subsystem
// ----------------------------------------------------------------------------
// Captures microphone audio and emits normalized AudioFrame slices.
// A stub backend exists for development; real audio capture is planned.
pub mod voice_input;

// ----------------------------------------------------------------------------
// Speech-to-Text Backend
// ----------------------------------------------------------------------------
// Consumes AudioFrame data and produces Partial or Final STT results.
// A stub backend is included and ready for integration with real models.
pub mod stt;

// ----------------------------------------------------------------------------
// Text-to-Speech Backend
// ----------------------------------------------------------------------------
// Synthesizes spoken audio from text strings.
// Provides TtsBackend trait and EspeakTtsBackend implementation.
// Used for voice responses from skills and LLM results.
pub mod tts;

// ----------------------------------------------------------------------------
// Speech Pipeline Coordinator
// ----------------------------------------------------------------------------
// Coordinates the flow between:
//   - Voice input backend
//   - STT backend
//
// Produces streaming text that can be fed directly into the router.
pub mod speech_pipeline;

// ----------------------------------------------------------------------------
// AI Router
// ----------------------------------------------------------------------------
// Provides the architecture for inference-native routing - an emerging part
// of TalkOS that integrates semantic understanding directly into the Core.
//
// This module introduces:
//   - AiRouterBackend trait (plug-in interface)
//   - RuleOnly backend (safe baseline)
//   - LlmRouterStub (placeholder for future LLM integration)
//   - AiRouterConfig + backend selection helpers
//
// The AI Router does NOT override existing routing behavior yet.
// It is scaffolding for upcoming Option D development.
pub mod ai_router;

// ----------------------------------------------------------------------------
// Character System
// ----------------------------------------------------------------------------
// Defines character personalities that control LLM tone and behavior while
// maintaining core safety and capability guarantees. Characters are Rust
// modules that provide layered system prompts.
pub mod characters;

// ----------------------------------------------------------------------------
// Canon System
// ----------------------------------------------------------------------------
// Provides deterministic, authoritative answers to identity and character
// questions through a hierarchical canon system:
//   - OS Canon (Layer 1) - Universal truths about TalkOS
//   - Character Canon (Layer 2) - Character-specific facts
//
// Canon questions are resolved BEFORE routing to skills or LLM, ensuring
// consistent, non-hallucinated responses to foundational questions.
pub mod canon;

// ----------------------------------------------------------------------------
// Prompt Builder
// ----------------------------------------------------------------------------
// Assembles layered system prompts from kernel rules, product behavior,
// character personality, and user customizations.
pub mod prompt_builder;

// ----------------------------------------------------------------------------
// Semantic Search
// ----------------------------------------------------------------------------
// Provides semantic search capabilities for the TalkOS codebase, including:
//   - File walking with inclusion/exclusion rules (ST-0003)
//   - Code chunking and embedding generation (future)
//   - Vector similarity search (future)
pub mod semantic_search;

// ----------------------------------------------------------------------------
// Filesystem Utilities
// ----------------------------------------------------------------------------
// Provides filesystem-related utilities for TalkOS Core, including:
//   - Repository root discovery and path resolution
//   - Safe path joining with security checks
pub mod fs;

// ----------------------------------------------------------------------------
// Capture Infrastructure
// ----------------------------------------------------------------------------
// Provides infrastructure for capturing runtime logs, build logs, and shell
// history to disk under `.talkos/` directories (ST-0801.5).
pub mod capture;

// ============================================================================
// END OF FILE
// ============================================================================

/// Where TalkOS keeps its files.
pub mod paths;

/// Pages of an encyclopedia on the internet.
pub mod encyclopedia;
pub mod encyclopedia_page;
pub mod picture_site;

/// What the files that run this computer looked like.
pub mod boxes;
pub mod busy;
pub mod calc;
pub mod day_by_day;
/// User settings.
pub mod settings;
pub mod settings_file;
pub mod stores;
pub mod system_record;

/// Running commands: safety checks, plans, the runner and its journal.
pub mod exec;

/// The desktop: applications, switches and power.
pub mod desktop;

/// Text helpers.
pub mod terminal;
pub mod text;
pub mod theme;

/// Finding files by name and by what is in them.
pub mod files;
pub mod frustrations;

/// What a model got to read for each line, for whoever wants to see it.
pub mod what_he_read;

/// The assistant itself.
pub mod assistant;

/// What this person's words stand for.
pub mod ways;

pub mod web_page;
pub mod web_search;
