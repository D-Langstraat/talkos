// ============================================================================
// File: talkos-core/src/core/ai_router/arg_extract.rs
// Module: Argument Extraction (by rules)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads the arguments for a skill out of what the user typed, such as the name
// of the app in "open the calculator". InferenceRouter calls it for a plain
// "open ..." and for the skills that embedding.rs has scored.
//
//   - By rules only: no model and no network, so the same text always gives
//     the same result.
//   - What it reads: app names, folders, places, times, units, numbers and
//     yes/no flags, each with its own extractor. A skill without one gets the
//     words that are left over.
//   - Confidence: each result has a number from 0 to 1. The router weighs it
//     together with the score of the skill.
//   - Limit: the rules know English words only.
// ============================================================================

use crate::core::skills::metadata::{SkillLibrary, SkillSpec};
use serde_json::{json, Value};
use std::collections::HashSet;

// ============================================================================
// Public API: The Result
// ============================================================================

/// The arguments that were read for one skill, and how far to trust them.
#[derive(Debug, Clone)]
pub struct ArgExtractionResult {
    /// A JSON object with the arguments. When nothing was found it is empty or
    /// has empty values in it.
    pub args: Value,
    /// From 0.0 (a guess) to 1.0 (sure).
    pub confidence: f32,
}

// ============================================================================
// Internal Helpers: Words and Phrases
// ============================================================================

/// Returns the words of `text` in lower case. Everything that is no letter or
/// digit separates words and is dropped.
fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Returns the words of `text` as they were typed, with capitals and
/// punctuation, split at spaces only.
fn split_words_preserve(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

/// Takes a leading phrase such as "open the" off `user_text` and returns what
/// follows, in its original spelling.
///
/// `patterns` holds the phrases in lower case. The longest one that fits wins,
/// so "open the" goes before "open". Returns None when no phrase fits or
/// nothing is left after it.
fn strip_leading_phrase(user_text: &str, patterns: &[&str]) -> Option<String> {
    let original_words = split_words_preserve(user_text);
    if original_words.is_empty() {
        return None;
    }

    let lower_words: Vec<String> = original_words.iter().map(|w| w.to_lowercase()).collect();

    let mut best_drop: Option<usize> = None;

    for pat in patterns {
        let pat_words: Vec<&str> = pat.split_whitespace().filter(|w| !w.is_empty()).collect();
        if pat_words.is_empty() || pat_words.len() > lower_words.len() {
            continue;
        }

        let mut matches = true;
        for (i, pw) in pat_words.iter().enumerate() {
            if lower_words[i] != *pw {
                matches = false;
                break;
            }
        }

        if matches {
            let drop = pat_words.len();
            match best_drop {
                None => best_drop = Some(drop),
                Some(existing) => {
                    if drop > existing {
                        best_drop = Some(drop);
                    }
                }
            }
        }
    }

    let drop_count = best_drop?;
    if drop_count >= original_words.len() {
        return None;
    }

    let remaining = original_words[drop_count..].join(" ");
    let trimmed = remaining.trim().trim_matches(|c| c == '?' || c == '.');

    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

// STUB: splitting at a word, for "compare X with Y" or "split A into B". No
// skill needs it yet, so it stays commented out: unused code would be an
// error under RUSTFLAGS="-D warnings".
//
// fn extract_two_phrases_split_on(
//     user_text: &str,
//     split_word: &str,
// ) -> Option<(String, String)> {
//     let lower = user_text.to_lowercase();
//     let needle = format!(" {} ", split_word);
//
//     if let Some(idx) = lower.find(&needle) {
//         let left = user_text[..idx].trim();
//         let right = user_text[idx + needle.len()..].trim();
//
//         if !left.is_empty() && !right.is_empty() {
//             return Some((left.to_string(), right.to_string()));
//         }
//     }
//
//     None
// }

// ============================================================================
// Internal Helpers: Free Text and Numbers
// ============================================================================

/// Returns every word that the sample phrases of a skill use, in lower case.
fn sample_token_set(spec: &SkillSpec) -> HashSet<String> {
    let mut set = HashSet::new();

    for phrase in spec.sample_phrases {
        for tok in tokenize(phrase) {
            set.insert(tok);
        }
    }
    set
}

/// Returns the words of `user_text` that no sample phrase of the skill has,
/// joined by spaces, or None when there are none.
///
/// The words of the samples ("open", "weather") are about the request itself,
/// so what is left is most likely the argument.
fn extract_free_text_generic(user_text: &str, spec: &SkillSpec) -> Option<String> {
    let text_tokens = tokenize(user_text);
    let sample_tokens = sample_token_set(spec);

    let extracted: Vec<String> = text_tokens
        .into_iter()
        .filter(|t| !sample_tokens.contains(t))
        .collect();

    if extracted.is_empty() {
        None
    } else {
        Some(extracted.join(" "))
    }
}

/// Returns the numbers among the words of `text`, in order.
fn extract_numbers(text: &str) -> Vec<f64> {
    let mut result = Vec::new();

    for tok in tokenize(text) {
        let trimmed = tok.trim_end_matches('%');
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = trimmed.parse::<f64>() {
            result.push(v);
        }
    }

    result
}

// ============================================================================
// Internal Helpers: Weather
// ============================================================================

/// Returns the time that a weather question names ("now", "today", "tonight",
/// "tomorrow" or "this_week"), or None.
fn detect_time_hint(user_text: &str) -> Option<String> {
    let lower = user_text.to_lowercase();

    if lower.contains("right now") || lower.contains("currently") {
        return Some("now".to_string());
    }
    if lower.contains("today") {
        return Some("today".to_string());
    }
    if lower.contains("tonight") {
        return Some("tonight".to_string());
    }
    if lower.contains("tomorrow") {
        return Some("tomorrow".to_string());
    }
    if lower.contains("this week") || lower.contains("over the week") {
        return Some("this_week".to_string());
    }

    None
}

/// Returns "f" or "c" when the text names a temperature unit, else None. A
/// common misspelling of Fahrenheit counts too.
fn detect_temperature_unit(user_text: &str) -> Option<String> {
    let lower = user_text.to_lowercase();

    if lower.contains("fahrenheit") || lower.contains("farenheit") || lower.contains(" f ") {
        return Some("f".to_string());
    }
    if lower.contains("celsius") || lower.contains("centigrade") || lower.contains(" c ") {
        return Some("c".to_string());
    }

    None
}

/// Returns what stands behind the first " in ", or else " at ", or else " for
/// ", without a closing question mark or period. None when there is nothing.
fn extract_location_segment(user_text: &str) -> Option<String> {
    // Places found in here are used on the text itself, so it has to keep its
    // length. Turkish letters get longer in lower case.
    let lower = user_text.to_ascii_lowercase();

    for conn in [" in ", " at ", " for "].iter() {
        if let Some(i) = lower.find(conn) {
            let start = i + conn.len();
            let tail = user_text[start..]
                .trim()
                .trim_matches(|c| c == '?' || c == '.');
            if !tail.is_empty() {
                return Some(tail.to_string());
            }
        }
    }

    None
}

// ============================================================================
// Internal Helpers: Confidence
// ============================================================================

/// Works out a confidence between 0 and 1: `base`, plus 0.25 for each argument
/// that was found, plus 0.15 when a clear phrase led to it.
fn compute_confidence(base: f32, arg_count: usize, strong_pattern: bool) -> f32 {
    let mut score = base + (arg_count as f32) * 0.25;
    if strong_pattern {
        score += 0.15;
    }
    score.clamp(0.0, 1.0)
}

// ============================================================================
// Internal Helpers: Extractors
// ============================================================================

/// Reads the app and the mode for system.open_app.
///
/// Returns the JSON object with "app" and "mode" ("normal" or "admin"), and the
/// confidence. The app is what follows "open", "launch" and so on. Without such
/// a start it is what the sample phrases do not explain.
fn extract_open_app_args(user_text: &str, spec: &SkillSpec) -> (Value, f32) {
    let patterns = [
        "open",
        "open the",
        "launch",
        "launch the",
        "start",
        "start the",
        "run",
        "run the",
    ];

    let mut app_name = String::new();
    let mut mode = String::from("normal");
    let mut used_stripper = false;

    if let Some(rest) = strip_leading_phrase(user_text, &patterns) {
        if !rest.is_empty() {
            app_name = rest;
            used_stripper = true;
        }
    }

    if app_name.is_empty() {
        if let Some(val) = extract_free_text_generic(user_text, spec) {
            if !val.is_empty() {
                app_name = val;
            }
        }
    }

    let lower = user_text.to_lowercase();
    if lower.contains("as admin") || lower.contains("as administrator") {
        mode = String::from("admin");
    }

    let mut arg_count = 0;
    if !app_name.is_empty() {
        arg_count += 1;
    }
    if mode != "normal" {
        arg_count += 1;
    }

    let confidence = if arg_count == 0 {
        0.1
    } else {
        compute_confidence(0.2, arg_count, used_stripper)
    };

    (
        json!({
            "app": app_name,
            "mode": mode
        }),
        confidence,
    )
}

// ----------------------------------------------------------------------------
// system.list_dir
// ----------------------------------------------------------------------------

/// Reads the folder and the flags for system.list_dir.
///
/// Returns the JSON object with "path", "include_hidden" and "recursive", and
/// the confidence. The three folders everybody has are known by name. Any other
/// path is taken as it was typed, without a closing "folder" or "directory".
fn extract_list_dir_args(user_text: &str) -> (Value, f32) {
    let lower = user_text.to_lowercase();

    let mut path = String::new();

    if lower.contains("download") {
        path = "downloads".into();
    } else if lower.contains("document") {
        path = "documents".into();
    } else if lower.contains("desktop") {
        path = "desktop".into();
    }

    if path.is_empty() {
        let patterns = ["show", "show me", "show my", "list", "list the", "open"];
        if let Some(mut rest) = strip_leading_phrase(user_text, &patterns) {
            let low = rest.to_lowercase();

            for suf in ["folder", "directory", "dir"].iter() {
                if low.ends_with(suf) {
                    let cut = rest.len().saturating_sub(suf.len());
                    rest = rest[..cut].trim().to_string();
                    break;
                }
            }

            let low2 = rest.to_lowercase();
            if low2 == "downloads" {
                path = "downloads".into();
            } else if low2 == "documents" {
                path = "documents".into();
            } else if low2 == "desktop" {
                path = "desktop".into();
            } else if !rest.is_empty() {
                path = rest;
            }
        }
    }

    let include_hidden =
        lower.contains("hidden") || lower.contains("dotfiles") || lower.contains("all files");

    let recursive = lower.contains("recursively") || lower.contains("subfolders");

    let mut arg_count = 0;
    if !path.is_empty() {
        arg_count += 1;
    }
    if include_hidden {
        arg_count += 1;
    }
    if recursive {
        arg_count += 1;
    }

    let confidence = if arg_count == 0 {
        0.1
    } else {
        compute_confidence(0.2, arg_count, true)
    };

    (
        json!({
            "path": path,
            "include_hidden": include_hidden,
            "recursive": recursive
        }),
        confidence,
    )
}

// ----------------------------------------------------------------------------
// user.weather
// ----------------------------------------------------------------------------

/// Reads the place, the time and the unit for user.weather.
///
/// Returns the JSON object and the confidence. Without a place the object is
/// empty and the confidence 0. A time or unit that nobody named is null.
fn extract_weather_args(user_text: &str, spec: &SkillSpec) -> (Value, f32) {
    let mut location = String::new();

    if let Some(loc) = extract_location_segment(user_text) {
        location = loc;
    } else if let Some(q) = extract_free_text_generic(user_text, spec) {
        if !q.is_empty() {
            location = q;
        }
    }

    if location.is_empty() {
        return (json!({}), 0.0);
    }

    let when = detect_time_hint(user_text);
    let unit = detect_temperature_unit(user_text);

    let mut arg_count = 1;
    if when.is_some() {
        arg_count += 1;
    }
    if unit.is_some() {
        arg_count += 1;
    }

    let confidence = compute_confidence(0.25, arg_count, true);

    (
        json!({
            "location": location,
            "when": when,
            "unit": unit
        }),
        confidence,
    )
}

// ----------------------------------------------------------------------------
// user.calc
// ----------------------------------------------------------------------------

/// Reads the expression for user.calc, and the numbers in it.
///
/// Returns the JSON object with "expr" and "numbers", and the confidence.
/// Nothing is calculated here.
fn extract_calc_args(user_text: &str, spec: &SkillSpec) -> (Value, f32) {
    let patterns = [
        "calculate",
        "calculate the",
        "calc",
        "solve",
        "solve for",
        "what is",
        "whats",
        "evaluate",
        "evaluate the",
    ];

    let mut expr = String::new();
    let mut used_stripper = false;

    if let Some(e) = strip_leading_phrase(user_text, &patterns) {
        if !e.is_empty() {
            expr = e;
            used_stripper = true;
        }
    }

    if expr.is_empty() {
        if let Some(e) = extract_free_text_generic(user_text, spec) {
            if !e.is_empty() {
                expr = e;
            }
        }
    }

    let numbers = extract_numbers(&expr);

    let mut arg_count = 0;
    if !expr.is_empty() {
        arg_count += 1;
    }
    if !numbers.is_empty() {
        arg_count += 1;
    }

    let confidence = if arg_count == 0 {
        0.1
    } else {
        compute_confidence(0.25, arg_count, used_stripper)
    };

    (
        json!({
            "expr": expr,
            "numbers": numbers
        }),
        confidence,
    )
}

// ----------------------------------------------------------------------------
// Zero-Arg Utility
// ----------------------------------------------------------------------------

/// Returns no arguments with a high confidence, for skills that take none.
fn extract_zero_arg_system() -> (Value, f32) {
    (json!({}), 0.9)
}

// ----------------------------------------------------------------------------
// Generic Fallback
// ----------------------------------------------------------------------------

/// Returns the left-over words for a skill that has no extractor of its own.
/// The confidence grows with the number of words, up to 0.5, because nobody
/// checked what they mean.
fn extract_generic(skill_id: &str, user_text: &str, spec: &SkillSpec) -> (Value, f32) {
    if let Some(free) = extract_free_text_generic(user_text, spec) {
        if !free.is_empty() {
            let token_count = tokenize(&free).len();
            let conf = (token_count as f32 * 0.1).min(0.5);
            return (json!({ "text": free, "skill": skill_id }), conf);
        }
    }

    (json!({}), 0.0)
}

// ============================================================================
// Public API
// ============================================================================

/// Reads the arguments for the skill `skill_id` out of `user_text`.
///
/// A skill that the built-in library does not know gives empty arguments with a
/// confidence of 0.
pub fn extract_args(skill_id: &str, user_text: &str) -> ArgExtractionResult {
    let lib = SkillLibrary::builtin();
    let spec = match lib.specs.iter().find(|s| s.id == skill_id) {
        Some(s) => s,
        None => {
            return ArgExtractionResult {
                args: json!({}),
                confidence: 0.0,
            };
        }
    };

    let (args, confidence) = match spec.id {
        "system.open_app" => extract_open_app_args(user_text, spec),
        "system.list_dir" => extract_list_dir_args(user_text),
        "user.weather" => extract_weather_args(user_text, spec),
        "user.calc" => extract_calc_args(user_text, spec),

        "system.time_now" | "system.uuid" | "system.help" | "system.memory_dump" => {
            extract_zero_arg_system()
        }

        _ => extract_generic(spec.id, user_text, spec),
    };

    ArgExtractionResult { args, confidence }
}

// END OF FILE
