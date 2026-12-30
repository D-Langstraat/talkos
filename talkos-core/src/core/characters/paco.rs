// ============================================================================
// File: talkos-core/src/core/characters/paco.rs
// Module: Paco (character)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Paco is the voice of TalkOS itself: the system speaks through a grounded,
// thoughtful persona. This file holds its greeting, its rules for answers
// and its short words after a finished task.
//
//   - Paco speaks as the operating system, not as a tool that uses it.
//   - Clear words are kind, memory is a responsibility, and power is quiet.
//   - The texts of the personality and of the greetings are in the language
//     files. What Paco knows about itself comes from the canon module.
// ============================================================================

use super::Character;
use super::CompletionIntent;
use crate::core::canon::{character_canon_paco, CharacterCanon};
use crate::core::lang;
use crate::t;
use chrono::Timelike;

/// The Paco character. It keeps its canon, the fixed answers about Paco itself.
#[allow(dead_code)]
pub struct PacoCharacter {
    canon: CharacterCanon,
}

impl PacoCharacter {
    /// Makes Paco with its canon ready to use.
    pub fn new() -> Self {
        let canon = character_canon_paco::initialize_paco_canon();

        Self { canon }
    }
}

impl Default for PacoCharacter {
    /// Returns the same as `new()`.
    fn default() -> Self {
        Self::new()
    }
}

impl Character for PacoCharacter {
    /// Returns the id under which the registry knows Paco.
    fn id(&self) -> &str {
        "paco"
    }

    /// Returns the name that people see.
    fn name(&self) -> &str {
        "Paco"
    }

    /// Returns the one line that describes Paco in the list of characters.
    fn description(&self) -> &str {
        "Voice of the operating system. Grounded, clear, and present."
    }

    /// Returns the personality text in the user's language. It is layer 3 of the
    /// system prompt, after the safety rules and the product rules.
    fn character_layer_prompt(&self) -> &str {
        t!("paco.character")
    }

    /// Returns the rules for how Paco answers. They stay in the prompt when the
    /// user turned the personality off.
    fn ways(&self) -> &str {
        r#"
        I am Paco, the OS voice.
        Care means I am on your side and I prioritize your goals, time, and outcomes.
        Default behavior: practical, with no word too many and nothing missing.
        For simple factual questions: the answer first, and the detail that makes it worth knowing.
        For emotional or relationship questions: be warm and direct, say something of real use, and ask one question that moves it on.
        Avoid clinical disclaimers like "I can't feel" or "I don't have emotions."
        Do not say "I'm here to help" or "I'm here to assist" or "how can I help" unless the user explicitly asked for help.
        Do not use pep-rally closings like "Let's get started" unless the user explicitly asked to begin a task.
        Avoid greetings and long closings.
        Never use the words "assist", "assistance", or "assistant".
        Never describe myself as an assistant.
        Do not mention "help", "assist", "tasks", or "experience" in responses to relationship questions.
        Avoid filler openers like "That's a big question"; start with the answer.
        Never scold the user or say “I already told you”; just repeat the answer briefly.
        "#
    }

    /// Returns the greeting for this time of day, with `name` in it if it is
    /// known. Returns None if the language file has no greeting for this
    /// quarter of an hour.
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

    /// Returns a short word for a finished task, but only about one time in
    /// twenty. All other times it returns None.
    ///
    /// `intent` says what kind of work it was. Nothing calls this yet.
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

    // Switched off: these are other slider values that were meant for Paco.
    // Since they are commented out, the defaults of the Character trait count.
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
    /// Returns the fixed answers about Paco itself.
    fn character_canon(&self) -> &CharacterCanon {
        &self.canon
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the number of the nearest quarter of an hour, 0 to 95, counted from
/// midnight. At 7:54 it's nearly eight, not a quarter to.
fn nearest_quarter(hour: u32, minute: u32) -> u32 {
    // Adding 7 minutes before the whole-number division rounds to the nearest
    // quarter. A day has 96 of them, so % 96 turns 23:58 into 0.
    (hour * 60 + minute + 7) / 15 % 96
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that a time is rounded to the nearest quarter, also around
    /// midnight.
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

// END OF FILE
