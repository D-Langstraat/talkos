// ============================================================================
// File: talkos-core/src/core/ai_router/embedding.rs
// Module: Skill Scoring (by words)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Guesses which skill a sentence is about, by comparing its words with the
// description and the sample phrases of each built-in skill. InferenceRouter
// uses the scores when none of its fixed rules fits.
//
//   - Method: TF-IDF style weights. A word that only few skills use counts
//     more than one that many use, and a long word more than a short one.
//     Words like "the" and "please" count nothing.
//   - No model: despite the file name there are no embeddings here. It runs
//     offline, and the same text always gives the same scores.
//   - Limit: only equal words match. A synonym or a misspelling scores nothing.
// ============================================================================

use crate::core::skills::metadata::{SkillLibrary, SkillSpec};
use std::collections::{HashMap, HashSet};

// ----------------------------------------------------------------------------
// Stopwords
// ----------------------------------------------------------------------------

/// Returns the common English words that say nothing about a skill.
fn stopwords() -> HashSet<&'static str> {
    [
        "the", "a", "an", "of", "to", "and", "or", "is", "are", "was", "were", "be", "on", "in",
        "at", "for", "with", "that", "this", "it", "do", "does", "did", "me", "my", "your", "you",
        "we", "us", "what", "how", "can", "could", "would", "should", "please", "show", "tell",
    ]
    .iter()
    .copied()
    .collect()
}

// ----------------------------------------------------------------------------
// Tokenizer
// ----------------------------------------------------------------------------

/// Returns the words of `text` in lower case, without punctuation and without
/// the stopwords.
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

/// Counts for each word how many skills use it, in the description or a sample
/// phrase.
fn build_doc_frequencies(library: &SkillLibrary) -> HashMap<String, u32> {
    let mut df = HashMap::new();

    for spec in &library.specs {
        // A set, so that a skill counts once however often it uses the word.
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

/// Returns the words of one skill with their weights.
///
/// `df` tells how many skills use each word, and `doc_count` how many skills
/// there are. The rarer a word is among the skills, the higher its weight.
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

            // Longer words get a bit more weight, 0.1 for each byte.
            let base = 1.0 + (tok.len() as f32 / 10.0);

            let df_t = *df.get(&tok).unwrap_or(&1);
            let ratio = doc_count as f32 / df_t as f32;
            // The logarithm keeps a rare word from outweighing everything else.
            // A word that every skill uses ends at 0 here and keeps only its
            // base weight.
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

/// Returns how much of the weight of a skill is covered by the words of the
/// user, from 0.0 (nothing) to 1.0 (all of it).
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
// Boost for Long Words
// ----------------------------------------------------------------------------

/// Returns a small extra score: 0.05 for each word of six letters or more that
/// the skill uses too, up to 0.15.
///
/// A long shared word is a strong sign. This helps to tell skills with similar
/// scores apart.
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

/// Scores all built-in skills for `text` and returns their ids with a score
/// from 0.0 to 1.0, the best one first.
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

/// Returns the same scores as match_skills as a map, for looking at them while
/// debugging.
pub fn debug_scores(text: &str) -> HashMap<String, f32> {
    match_skills(text).into_iter().collect()
}

// END OF FILE
