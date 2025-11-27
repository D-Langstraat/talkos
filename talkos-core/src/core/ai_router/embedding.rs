// ============================================================================
// File: talkos-core/src/core/ai_router/embedding.rs
// Module: Semantic Embedding Router (Metadata-Driven)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module provides lightweight semantic scoring for all built-in skills
// using ONLY the static metadata catalog defined in:
//
//     core/skills/metadata.rs
//
// It performs:
//   • deterministic tokenization
//   • semantic bag-of-words scoring
//   • ranking of skills by similarity
//
// This is NOT a real embedding system. It is a predictable, stable,
// dependency-free semantic engine that runs locally inside TalkOS.
// ============================================================================

use std::collections::HashMap;

use crate::core::skills::metadata::{SkillLibrary, SkillSpec};

// ============================================================================
// Tokenize user text → Vec<String>
// ----------------------------------------------------------------------------
// Lowercase, split on non-alphanumeric boundaries, remove empty strings.
// ============================================================================
fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

// ============================================================================
// Build a token bag for a skill
// ----------------------------------------------------------------------------
// Token sources:
//   • description
//   • sample phrases
//
// This creates each skill's “semantic fingerprint.”
// ============================================================================
fn skill_tokens(spec: &SkillSpec) -> Vec<String> {
    let mut tokens = Vec::new();

    // Description
    tokens.extend(tokenize(spec.description));

    // Sample phrases
    for phrase in spec.sample_phrases {
        tokens.extend(tokenize(phrase));
    }

    tokens
}

// ============================================================================
// Similarity Score
// ----------------------------------------------------------------------------
// score = (# matched tokens) / (# total skill tokens)
//
// Simple but effective. Predictable. Stable. Local-only.
// ============================================================================
fn compute_score(user_tokens: &[String], skill_tokens: &[String]) -> f32 {
    if skill_tokens.is_empty() {
        return 0.0;
    }

    let mut hits = 0;

    for kw in skill_tokens {
        if user_tokens.iter().any(|t| t == kw) {
            hits += 1;
        }
    }

    hits as f32 / skill_tokens.len() as f32
}

// ============================================================================
// Semantic Match Engine
// ----------------------------------------------------------------------------
// Given user text, compute similarity scores for ALL skills.
//
// Returns:
//   Vec<(skill_id, score)> sorted descending.
// ============================================================================
pub fn match_skills(text: &str) -> Vec<(String, f32)> {
    let user_tokens = tokenize(text);

    let library = SkillLibrary::builtin();

    let mut scored: Vec<(String, f32)> = library
        .specs
        .iter()
        .map(|spec| {
            let bag = skill_tokens(spec);
            let score = compute_score(&user_tokens, &bag);
            (spec.id.to_string(), score)
        })
        .collect();

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    scored
}

// ============================================================================
// Debug Helper
// ----------------------------------------------------------------------------
// Returns:
//   HashMap<skill_id, score>
//
// Useful for adding a "system.semantic_debug" skill later.
// ============================================================================
pub fn debug_scores(text: &str) -> HashMap<String, f32> {
    match_skills(text).into_iter().collect()
}

// ============================================================================
// END OF FILE
// ============================================================================
