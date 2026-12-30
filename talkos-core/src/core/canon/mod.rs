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
//   - There are no other layers. What the user tells Paco is not canon.
//
// Key Components:
//   - matcher.rs              - Text normalization and alias matching
//   - os_canon.rs             - OS-level canonical truths
//   - character_canon.rs      - Character-specific canonical facts
//   - character_canon_paco.rs - The facts of Paco
//   - live.rs                 - Fills in what depends on this computer
//   - resolver.rs             - Canon resolution engine
//
// Design Principles:
//   - Deterministic (same question = same answer)
//   - Hierarchical (lower authority never overrides higher)
//   - Version-controlled (the facts are in the language files, not in SQL)
//
// Usage:
//   The assistant has a CanonResolver of its own, and so has the
//   InferenceRouter of talkos-shell. If a question has a canonical answer,
//   that answer is given without asking a language model.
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

// END OF FILE
