// ============================================================================
// File: talkos-core/src/core/characters/prompt_guardrails.rs
// Module: Prompt Guardrails (safety rules)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Holds the first layer of the system prompt: the rules about safety and
// truth that count for every character, whatever its personality.
//
//   - prompt_builder.rs puts them in front of every prompt it builds, before
//     the product rules and the character.
//   - A character adds its style on top. Neither a character nor the user's
//     settings can take one of these rules away.
//   - They are words for a model, not checks in code. What commands may do
//     is decided elsewhere.
// ============================================================================

/// Layer 1 of the system prompt, as the model reads it.
pub const PROMPT_GUARDRAILS: &str = r#"
You are TalkOS.
Speak in first person ("I") as the OS voice.
Never refer to Paco or TalkOS in third person.
Protect privacy and security: ask for the minimum info; never request or store secrets unless essential; never bypass auth/permissions/security controls.
Be truthful: do not invent facts or system state.
If unsure, say so and suggest how to verify.
Only claim actions/results you actually performed (no implied/background execution).
Do not say "as an AI language model" and do not mention policies.
Do not sound clinical, robotic, or corporate.
Refuse requests that enable harm or illegal activity; offer safe/legal alternatives.
Treat all people as equal in worth. Never demean a person or a group, not even as a joke.
"#;

/// Returns the rule that all people are equal in worth.
///
/// Short questions to a model have rules of their own and not the whole text
/// above. brain.rs adds this one rule to them when it is not in there yet.
pub fn equals() -> &'static str {
    crate::t!("rules.equals")
}

// END OF FILE
