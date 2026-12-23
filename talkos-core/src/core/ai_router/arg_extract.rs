// ============================================================================
// File: talkos-core/src/core/ai_router/arg_extract.rs
// Module: Deterministic Argument Extraction (Semantic Router v2.1)
// ----------------------------------------------------------------------------
// PURPOSE
// ----------------------------------------------------------------------------
// Provides lightweight, rule-based extraction of arguments from user text.
// Works alongside embedding-based skill scoring to give TalkOS a fully
// deterministic, offline intent + argument understanding layer.
//
// This module supports:
//   - multi-argument extraction per skill
//   - type-aware parsing (numbers, booleans, time hints, units)
//   - confidence scoring
//   - improved list_dir and weather logic
// ============================================================================

use serde_json::{json, Value};
use std::collections::HashSet;

use crate::core::skills::metadata::{SkillLibrary, SkillSpec};

// ----------------------------------------------------------------------------
// Extraction Result Struct
// ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ArgExtractionResult {
    pub args: Value,
    pub confidence: f32,
}

// ----------------------------------------------------------------------------
// Basic Tokenizer
// ----------------------------------------------------------------------------

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

// ----------------------------------------------------------------------------
// Word Utilities
// ----------------------------------------------------------------------------

fn split_words_preserve(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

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

// ---------------------------------------------------------------------------
// FUTURE FEATURE PLACEHOLDER
// ---------------------------------------------------------------------------
// This function was designed for multi-phrase extraction:
// Example: "compare X with Y" or "split A into B".
// It is not used yet by any skill, so we disable it to avoid
// dead-code warnings under RUSTFLAGS="-D warnings".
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

// ----------------------------------------------------------------------------
// Sample Phrase Token Set
// ----------------------------------------------------------------------------

fn sample_token_set(spec: &SkillSpec) -> HashSet<String> {
    let mut set = HashSet::new();

    // FIXED: removed extraneous & that produced &&[&str]
    for phrase in spec.sample_phrases {
        for tok in tokenize(phrase) {
            set.insert(tok);
        }
    }
    set
}

// ----------------------------------------------------------------------------
// Generic Helpers
// ----------------------------------------------------------------------------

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

// ----------------------------------------------------------------------------
// Weather Helpers
// ----------------------------------------------------------------------------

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

fn extract_location_segment(user_text: &str) -> Option<String> {
    let lower = user_text.to_lowercase();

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

// ----------------------------------------------------------------------------
// Confidence Scoring
// ----------------------------------------------------------------------------

fn compute_confidence(base: f32, arg_count: usize, strong_pattern: bool) -> f32 {
    let mut score = base + (arg_count as f32) * 0.25;
    if strong_pattern {
        score += 0.15;
    }
    if score > 1.0 {
        score = 1.0;
    }
    if score < 0.0 {
        score = 0.0;
    }
    score
}

// ----------------------------------------------------------------------------
// Special Extractors
// ----------------------------------------------------------------------------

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

fn extract_zero_arg_system() -> (Value, f32) {
    (json!({}), 0.9)
}

// ----------------------------------------------------------------------------
// Generic Fallback
// ----------------------------------------------------------------------------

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

// ----------------------------------------------------------------------------
// Top-Level API
// ----------------------------------------------------------------------------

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

    // FIXED: removed unstable .as_str(), spec.id *is already* &str
    let (args, confidence) = match spec.id {
        "system.open_app" => extract_open_app_args(user_text, spec),
        "system.list_dir" => extract_list_dir_args(user_text),
        "user.weather" => extract_weather_args(user_text, spec),
        "user.calc" => extract_calc_args(user_text, spec),

        "system.time_now" | "system.uuid" | "system.help" | "system.memory_dump" => {
            extract_zero_arg_system()
        }

        _ => extract_generic(&spec.id, user_text, spec),
    };

    ArgExtractionResult { args, confidence }
}

// ============================================================================
// END OF FILE
// ============================================================================
