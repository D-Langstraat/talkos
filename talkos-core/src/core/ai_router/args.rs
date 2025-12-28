// ============================================================================
// File: talkos-core/src/core/ai_router/args.rs
// Module: Semantic Argument Extraction
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module converts natural-language user text into structured JSON
// arguments for specific skills.
//
// It is the bridge between:
//
//   - "I think this is a call to system.open_app"
//
// and a fully-formed, machine-usable instruction:
//
//   - { "app": "chrome" }
//
// The goal is to keep extraction:
//   - deterministic
//   - lightweight (no external models)
//   - easy to extend as more skills appear
//
// NOTE:
//   This module does NOT decide *which* skill to call. That is the job of
//   the semantic router (embedding.rs) and rule-based logic in
//   core/inference_router.rs. This module only fills in the "args" JSON.
// ============================================================================

use serde_json::{json, Value};

// ============================================================================
// Data Model
// ============================================================================

/// Result of attempting to extract arguments for a given skill.
#[derive(Debug, Clone)]
pub struct ArgExtraction {
    /// Structured JSON arguments for the target skill.
    pub args: Value,
    /// Confidence in the extraction (0.0 - 1.0).
    ///
    /// Callers can use this to decide whether to trust the output or
    /// fall back to a simpler behavior.
    pub confidence: f32,
}

// ============================================================================
// Public API
// ============================================================================

/// Attempt to extract arguments for a given skill ID from user text.
///
/// Returns:
///   - Some(ArgExtraction) on success
///   - None if the extractor has no idea what to do
///
/// This function is intentionally conservative: it only returns Some when
/// it has a reasonably clear interpretation of the text.
pub fn extract_for_skill(skill_id: &str, user_text: &str) -> Option<ArgExtraction> {
    match skill_id {
        "system.open_app" => extract_open_app(user_text),
        "system.list_dir" => extract_list_dir(user_text),
        "user.weather" => extract_weather(user_text),
        "system.time_now" => extract_time_now(user_text),
        "system.memory_dump" => extract_memory_dump(user_text),
        "user.calc" => extract_calc(user_text),
        _ => None,
    }
}

// ============================================================================
// Extractors: system.open_app
// ============================================================================

fn extract_open_app(text: &str) -> Option<ArgExtraction> {
    // Strategy:
    //   1) Lowercase for matching verbs
    //   2) Look for verbs: open / launch / start / run
    //   3) Take everything after the verb as the "app" phrase
    //   4) Strip leading filler words ("the", "app", "application")
    //
    // Examples:
    //   "open chrome"           -> "chrome"
    //   "launch the browser"    -> "browser"
    //   "run visual studio code"-> "visual studio code"

    let lower = text.to_lowercase();
    let verbs = ["open", "launch", "start", "run"];

    for verb in &verbs {
        if let Some(idx) = lower.find(verb) {
            let after = text[idx + verb.len()..].trim();

            if after.is_empty() {
                continue;
            }

            let mut tokens: Vec<&str> = after.split_whitespace().collect();

            if !tokens.is_empty() {
                let first = tokens[0].to_lowercase();
                if first == "the" || first == "app" || first == "application" {
                    tokens.remove(0);
                }
            }

            let app = tokens.join(" ").trim().to_string();

            if !app.is_empty() {
                return Some(ArgExtraction {
                    args: json!({ "app": app }),
                    confidence: 0.85,
                });
            }
        }
    }

    // Fallback: if user just said a single word, treat it as an app name.
    let simple_tokens: Vec<&str> = text.split_whitespace().collect();
    if simple_tokens.len() == 1 {
        let app = simple_tokens[0].trim();
        if !app.is_empty() {
            return Some(ArgExtraction {
                args: json!({ "app": app }),
                confidence: 0.60,
            });
        }
    }

    None
}

// ============================================================================
// Extractors: system.list_dir
// ============================================================================

fn extract_list_dir(text: &str) -> Option<ArgExtraction> {
    // Strategy:
    //   1) If there is a quoted path ("C:\Foo Bar"), use that
    //   2) Else, if we see obvious path-like tokens (slashes, backslashes, colon),
    //      use the last such token
    //   3) Else, default to current directory (".")

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(ArgExtraction {
            args: json!({ "path": "." }),
            confidence: 0.70,
        });
    }

    // 1) Quoted path detection
    if let Some(start) = trimmed.find('"') {
        if let Some(end) = trimmed[start + 1..].find('"') {
            let end_idx = start + 1 + end;
            let path = &trimmed[start + 1..end_idx];

            if !path.trim().is_empty() {
                return Some(ArgExtraction {
                    args: json!({ "path": path.trim() }),
                    confidence: 0.90,
                });
            }
        }
    }

    // 2) Path-like token detection
    let mut best_path: Option<String> = None;

    for token in trimmed.split_whitespace() {
        if token.contains('/') || token.contains('\\') || token.contains(':') {
            best_path = Some(token.trim_matches(|c| c == ',' || c == '.').to_string());
        }
    }

    if let Some(path) = best_path {
        if !path.is_empty() {
            return Some(ArgExtraction {
                args: json!({ "path": path }),
                confidence: 0.80,
            });
        }
    }

    // 3) Default to current directory
    Some(ArgExtraction {
        args: json!({ "path": "." }),
        confidence: 0.50,
    })
}

// ============================================================================
// Extractors: user.weather
// ============================================================================

fn extract_weather(text: &str) -> Option<ArgExtraction> {
    // For now, the weather skill accepts a free-form query.
    // We just forward the full user text.
    let query = text.trim();

    if query.is_empty() {
        return Some(ArgExtraction {
            args: json!({ "query": "" }),
            confidence: 0.50,
        });
    }

    Some(ArgExtraction {
        args: json!({ "query": query }),
        confidence: 0.80,
    })
}

// ============================================================================
// Extractors: system.time_now
// ============================================================================

fn extract_time_now(_text: &str) -> Option<ArgExtraction> {
    // Time skill does not require any arguments.
    Some(ArgExtraction {
        args: json!({}),
        confidence: 0.95,
    })
}

// ============================================================================
// Extractors: system.memory_dump
// ============================================================================

fn extract_memory_dump(_text: &str) -> Option<ArgExtraction> {
    // Memory dump is a pure diagnostic call with no parameters.
    Some(ArgExtraction {
        args: json!({}),
        confidence: 0.95,
    })
}

// ============================================================================
// Extractors: user.calc
// ============================================================================

fn extract_calc(text: &str) -> Option<ArgExtraction> {
    // Strategy:
    //   1) Remove leading "calculate", "calc", "compute", "evaluate", "what is"
    //   2) Trim the rest and treat it as the expression
    //
    // Examples:
    //   "calculate 2+2"          -> "2+2"
    //   "what is 5 times 9"      -> "5 times 9"
    //   "compute 3.14 * 2"       -> "3.14 * 2"

    let mut expr = text.trim().to_string();
    let lower = expr.to_lowercase();

    let patterns = [
        "calculate ",
        "calc ",
        "compute ",
        "evaluate ",
        "what is ",
        "what's ",
        "whats ",
        "math ",
    ];

    for pat in &patterns {
        if lower.starts_with(pat) {
            expr = expr[pat.len()..].trim().to_string();
            break;
        }
    }

    if expr.is_empty() {
        return None;
    }

    Some(ArgExtraction {
        args: json!({ "expr": expr }),
        confidence: 0.80,
    })
}

// ============================================================================
// END OF FILE
// ============================================================================
