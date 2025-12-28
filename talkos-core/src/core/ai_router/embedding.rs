// ============================================================================
// File: talkos-core/src/core/ai_router/embedding.rs
// Module: Semantic Embedding Router (v2.2 - TF-IDF Local Semantics)
// ----------------------------------------------------------------------------
// PURPOSE
// ----------------------------------------------------------------------------
// This module implements a lightweight, local semantic router that helps the
// inference engine estimate which skill best matches a user's input. It uses:
//   - Tokenization
//   - Stopword filtering
//   - TF-IDF style scoring
//   - Schema-based semantic boosting
//
// The resulting system provides fast, deterministic, offline-friendly semantic
// ranking that supplements the larger inference router.
// ============================================================================

use std::collections::{HashMap, HashSet};
use crate::core::skills::metadata::{SkillLibrary, SkillSpec};

// ----------------------------------------------------------------------------
// Stopwords
// ----------------------------------------------------------------------------

fn stopwords() -> HashSet<&'static str> {
    [
        "the","a","an","of","to","and","or",
        "is","are","was","were","be",
        "on","in","at","for","with",
        "that","this","it",
        "do","does","did",
        "me","my","your","you","we","us",
        "what","how","can","could","would","should",
        "please","show","tell",
    ]
    .iter()
    .copied()
    .collect()
}

// ----------------------------------------------------------------------------
// Tokenizer
// ----------------------------------------------------------------------------

fn tokenize(text: &str) -> Vec<String> {
    let stops = stopwords();

    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter(|w| !stops.contains(&**w))
        .map(|w| w.to_string())
        .collect()
}

// ----------------------------------------------------------------------------
// Document Frequencies
// ----------------------------------------------------------------------------

fn build_doc_frequencies(library: &SkillLibrary) -> HashMap<String, u32> {
    let mut df = HashMap::new();

    for spec in &library.specs {
        let mut seen = HashSet::new();

        for tok in tokenize(spec.description) {
            seen.insert(tok);
        }

        for phrase in spec.sample_phrases {
            for tok in tokenize(phrase) {
                seen.insert(tok);
            }
        }

        for tok in seen {
            *df.entry(tok).or_insert(0) += 1;
        }
    }

    df
}

// ----------------------------------------------------------------------------
// Skill Token Bag (TF-IDF)
// ----------------------------------------------------------------------------

fn skill_tokens_with_idf(
    spec: &SkillSpec,
    df: &HashMap<String, u32>,
    doc_count: u32,
) -> HashMap<String, f32> {
    let mut bag = HashMap::new();

    let mut push_tokens = |tokens: Vec<String>| {
        for tok in tokens {
            if tok.len() <= 1 {
                continue;
            }

            let base = 1.0 + (tok.len() as f32 / 10.0);

            let df_t = *df.get(&tok).unwrap_or(&1);
            let ratio = doc_count as f32 / df_t as f32;
            let idf = ratio.ln().max(0.0);

            let weight = base * (1.0 + idf);

            bag.entry(tok).or_insert(weight);
        }
    };

    push_tokens(tokenize(spec.description));

    for phrase in spec.sample_phrases {
        push_tokens(tokenize(phrase));
    }

    bag
}

// ----------------------------------------------------------------------------
// Scoring
// ----------------------------------------------------------------------------

fn compute_score(user_tokens: &[String], skill_bag: &HashMap<String, f32>) -> f32 {
    if skill_bag.is_empty() {
        return 0.0;
    }

    let mut score = 0.0;
    let mut max_score = 0.0;

    for (tok, weight) in skill_bag {
        max_score += *weight;
        if user_tokens.iter().any(|t| t == tok) {
            score += *weight;
        }
    }

    if max_score == 0.0 {
        0.0
    } else {
        (score / max_score).clamp(0.0, 1.0)
    }
}

// ----------------------------------------------------------------------------
// Schema Relevance Boost
// ----------------------------------------------------------------------------
// A simple heuristic that increases score if the user input includes tokens
// that strongly match the skill's terminology. This helps differentiate skills
// with similar TF-IDF scores.
// ----------------------------------------------------------------------------

fn schema_relevance_boost(user_tokens: &[String], skill_bag: &HashMap<String, f32>) -> f32 {
    let mut boost: f32 = 0.0;

    for ut in user_tokens {
        if ut.len() >= 6 && skill_bag.contains_key(ut) {
            boost += 0.05;
        }
    }

    boost.clamp(0.0, 0.15)
}

// ----------------------------------------------------------------------------
// Public API
// ----------------------------------------------------------------------------

pub fn match_skills(text: &str) -> Vec<(String, f32)> {
    let user_tokens = tokenize(text);
    let library = SkillLibrary::builtin();
    let doc_count = library.specs.len() as u32;

    let df = build_doc_frequencies(&library);

    let mut scored = Vec::new();

    for spec in &library.specs {
        let bag = skill_tokens_with_idf(spec, &df, doc_count);
        let base = compute_score(&user_tokens, &bag);
        let boost = schema_relevance_boost(&user_tokens, &bag);

        scored.push((spec.id.to_string(), (base + boost).clamp(0.0, 1.0)));
    }

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
}

pub fn debug_scores(text: &str) -> HashMap<String, f32> {
    match_skills(text).into_iter().collect()
}

// ============================================================================
// END OF FILE
// ============================================================================
