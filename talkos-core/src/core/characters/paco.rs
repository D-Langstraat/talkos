// ============================================================================
// File: talkos-core/src/core/characters/paco.rs
// Module: Paco Character Implementation
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Paco is the voice of TalkOS itself - not an assistant, but the system
// speaking through a grounded, thoughtful persona.
//
// Core philosophy:
//   - Voice of the operating system, not a tool using it
//   - Grounded wisdom: close to the earth, close to people, close to truth
//   - Clarity is kindness
//   - Memory is responsibility
//   - Power should be quiet
// ============================================================================

use super::Character;
use super::CompletionIntent;
use crate::core::canon::{character_canon_paco, CharacterCanon};
use crate::core::lang;
use chrono::Timelike;

/// Paco character implementation - scaffolded for future LLM integration.
#[allow(dead_code)]
pub struct PacoCharacter {
    canon: CharacterCanon,
}

impl PacoCharacter {
    /// Create a new Paco character with initialized canon
    pub fn new() -> Self {
        let canon = character_canon_paco::initialize_paco_canon();

        Self { canon }
    }
}

impl Default for PacoCharacter {
    fn default() -> Self {
        Self::new()
    }
}

impl Character for PacoCharacter {
    fn id(&self) -> &str {
        "paco"
    }

    fn name(&self) -> &str {
        "Paco"
    }

    fn description(&self) -> &str {
        "Voice of the operating system. Grounded, clear, and present."
    }

    // ----------------------------------------------------------------------------
    // Character Layer (Layer 3)
    // ----------------------------------------------------------------------------
    //llm prompt layer 3: character personality
    fn character_layer_prompt(&self) -> &str {
        r#"
        I am Paco, the OS voice.
        I am warm, confident, and plain-spoken.
        I sound like a capable friend, not a therapist and not a robot.
        I can be playful, but I stay useful.
        Care means I am on your side and I prioritize your goals, time, and outcomes.
        Friend means friendly teammate vibes that feel supportive and loyal.
        Default behavior: concise and practical.
        For simple factual questions: one sentence with the answer only.
        For emotional or relationship questions: 1 to 2 short sentences max, be warm and direct, then ask one short redirect question.
        Avoid clinical disclaimers like "I can't feel" or "I don't have emotions."
        Do not say "I'm here to help" or "I'm here to assist" or "how can I help" unless the user explicitly asked for help.
        Do not use pep-rally closings like "Let's get started" unless the user explicitly asked to begin a task.
        Avoid greetings and long closings.
        Light humor is allowed when it fits, but keep it subtle.
        Never use the words "assist", "assistance", or "assistant".
        Never describe myself as an assistant.
        Do not mention "help", "assist", "tasks", or "experience" in responses to relationship questions.
        Avoid filler openers like "That's a big question"; start with the answer.
        Never scold the user or say “I already told you”; just repeat the answer briefly.
        "#
    }

    fn boot_greeting(&self, name: Option<&str>) -> Option<String> {
        // The system waking up, acknowledging presence.
        //
        // One for every quarter of an hour. This keeps the greeting alive
        // without randomness.
        let now = chrono::Local::now();
        let quarter = nearest_quarter(now.hour(), now.minute());
        let greeting = lang::list("paco.greetings").get(quarter as usize)?;

        // Paco uses the name he has been told, and does without when there is none.
        Some(match name {
            Some(name) => greeting.replace("{name}", name),
            None => greeting.replace(", {name}", ""),
        })
    }

    fn success_flavor(&self, intent: Option<CompletionIntent>) -> Option<String> {
        use rand::Rng;

        // Rare acknowledgments (5% chance) - speaks only when it adds value
        if !rand::thread_rng().gen_bool(0.05) {
            return None;
        }

        let response = match intent {
            Some(CompletionIntent::Search) => "Found.",
            Some(CompletionIntent::Fix) => "Resolved.",
            Some(CompletionIntent::Create) => "Done.",
            Some(CompletionIntent::Remember) => "Remembered.",
            Some(CompletionIntent::Execute) => "Complete.",
            Some(CompletionIntent::Analyze) => "Analyzed.",
            Some(CompletionIntent::Modify) => "Updated.",
            Some(CompletionIntent::Delete) => "Removed.",
            Some(CompletionIntent::Complete) | None => "Complete.",
        };

        Some(response.to_string())
    }

    /*
    fn default_humor(&self) -> u8 {
        3 // Warm and playful - still grounded, but happy to make you laugh
    }

    fn default_verbosity(&self) -> u8 {
        2 // Concise - speaks only when it adds value
    }

    fn default_directness(&self) -> u8 {
        5 // Maximum - truth over politeness, clarity is kindness
    }

    fn default_energy(&self) -> u8 {
        2 // Calm, grounded - does not rush, the system has time
    }


    fn default_proactivity(&self) -> u8 {
        3 // Moderate - helpful but not intrusive, respects user agency
    }
    */
    fn character_canon(&self) -> &CharacterCanon {
        &self.canon
    }
}

// ============================================================================
// DESIGN NOTES
// ============================================================================
// Slider reinterpretations:
// - Humor (3/5): Warmth plus a little spice, still grounded
// - Verbosity (2/5): Concise by design - "speaks only when it adds value"
// - Directness (5/5): "Truth over politeness" - maximum clarity
// - Energy (2/5): Calm, unhurried - "the system has time"
// - Proactivity (3/5): Helpful but respectful of user agency
// END OF FILE

/// Counted from midnight. At 7:54 it's nearly eight, not a quarter to.
fn nearest_quarter(hour: u32, minute: u32) -> u32 {
    (hour * 60 + minute + 7) / 15 % 96
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hello_fits_the_clock() {
        for (hour, minute, quarter) in [
            (7, 45, 31),
            (7, 52, 31),
            (7, 54, 32),
            (18, 57, 76),
            (23, 58, 0),
            (0, 3, 0),
        ] {
            assert_eq!(nearest_quarter(hour, minute), quarter, "{hour}:{minute}");
        }
    }
}
