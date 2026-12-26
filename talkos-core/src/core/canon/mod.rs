// ============================================================================
// File: talkos-core/src/core/canon/mod.rs
// Module: Canon System Root
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the canon system for TalkOS, which provides
// deterministic, authoritative answers to identity and character questions.
//
// Architecture:
//   - OS Canon (Layer 1) - Universal truths about TalkOS
//   - Character Canon (Layer 2) - Character-specific facts
//   - Future: User corrections, pinned memory, etc. (Layers 3-6)
//
// Key Components:
//   - matcher.rs          - Text normalization and alias matching
//   - os_canon.rs         - OS-level canonical truths
//   - character_canon.rs  - Character-specific canonical facts
//   - resolver.rs         - Canon resolution engine
//
// Design Principles:
//   - Deterministic (same question = same answer)
//   - Hierarchical (lower authority never overrides higher)
//   - Version-controlled (Rust source, not SQL)
//   - Character-as-code (characters define their own canon)
//
// Usage:
//   The CanonResolver is created once in InferenceRouter and used
//   before all other routing logic. If a question has a canonical
//   answer, it returns immediately without skill matching or LLM calls.
//
// Example:
//   User: "Who invented TalkOS?"
//   Canon: "TalkOS was invented by Doug Langstraat."
//   -> Never hits LLM, always consistent
// ============================================================================

// Re-export submodules
pub mod character_canon;
pub mod character_canon_paco;
pub mod live;
pub mod matcher;
pub mod os_canon;
pub mod resolver;

#[cfg(test)]
mod test_paco_canon_validation;

// Re-export main types for convenience
pub use character_canon::CharacterCanon;
pub use matcher::{normalize, AliasMatcher};
pub use os_canon::OsCanon;
pub use resolver::CanonResolver;

// ============================================================================
// END OF FILE
// ============================================================================
