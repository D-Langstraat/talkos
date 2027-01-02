// ============================================================================
// File: talkos-core/src/core/characters/mod.rs
// Module: Character System
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines what a character is: the personality that TalkOS answers with.
// A character changes the style of the answers, never what TalkOS can do or
// which safety rules hold.
//
//   - Characters are Rust code: one file for each. Paco is the only one now.
//   - What the user changed (sliders, no jokes, serious mode) is kept in the
//     database by memory.rs and arrives here as CharacterSettings.
//   - prompt_builder.rs puts the system prompt together in layers: the
//     guardrails, the character, product rules, and the user's settings. The
//     last layer is off unless TALKOS_PROMPT_USER_LAYER turns it on.
//   - The system prompt is left out when tokens are counted.
//   - Changing the character only affects messages that come after it.
// ============================================================================

use std::collections::HashMap;
use std::sync::Arc;

// The characters, and what belongs to them
pub mod intent;
pub mod paco;
pub mod prompt_guardrails;

// Re-export intent type for convenience
pub use intent::CompletionIntent;

// Import canon types for character trait
use crate::core::canon::CharacterCanon;

// ============================================================================
// Integration Points: The Character Trait
// ============================================================================

/// Defines the interface for a character personality in TalkOS.
///
/// Characters provide:
///   - Personality and tone guidance for the LLM
///   - Behavioral hooks (boot greetings, success flavors)
///   - Default slider values for tunability
///
/// Characters do NOT control:
///   - Safety rules (handled by kernel layer)
///   - Skill availability (handled by registry)
///   - Memory or persistence (handled by memory system)
///
/// `Send + Sync` lets several threads share one character. Most methods have
/// a default body, so a new character only writes what is special about it.
#[allow(dead_code)]
pub trait Character: Send + Sync {
    /// Unique identifier for this character (e.g., "paco", "cortex")
    fn id(&self) -> &str;

    /// Human-readable name (e.g., "Paco")
    fn name(&self) -> &str;

    /// Short description for /character list display
    fn description(&self) -> &str;

    /// The character's personality layer of the system prompt.
    /// This is injected right AFTER the guardrails.
    fn character_layer_prompt(&self) -> &str;

    /// What holds for the character's answers whatever they sound like. It
    /// stays when somebody turned the personality off.
    ///
    /// Returns text for the system prompt. It is empty unless the character has
    /// such rules.
    fn ways(&self) -> &str {
        ""
    }

    /// Returns the greeting for the start, or None if the character has none.
    /// `_name` is the user's name when they have told it.
    fn boot_greeting(&self, _name: Option<&str>) -> Option<String> {
        None
    }

    /// Returns a short word after a finished task, or None to stay quiet.
    /// `_intent` says what kind of work it was. Nothing calls this yet.
    fn success_flavor(&self, _intent: Option<CompletionIntent>) -> Option<String> {
        None
    }

    /// Default humor level (0-5, where 0=none, 5=maximum)
    fn default_humor(&self) -> u8 {
        2
    }

    /// Default verbosity (0-5, where 0=terse, 5=detailed)
    fn default_verbosity(&self) -> u8 {
        3
    }

    /// Default directness (0-5, where 0=indirect, 5=blunt)
    fn default_directness(&self) -> u8 {
        4
    }

    /// Default energy level (0-5, where 0=calm, 5=enthusiastic)
    fn default_energy(&self) -> u8 {
        3
    }

    /// Default proactivity (0-5, where 0=reactive, 5=proactive)
    fn default_proactivity(&self) -> u8 {
        3
    }

    /// Character-specific canonical responses.
    ///
    /// This defines facts about the character's personality, preferences,
    /// and identity that should always return deterministic answers.
    ///
    /// Examples:
    ///   - "How much do you like tacos?" -> Character-specific answer
    ///   - "What's your favorite color?" -> Different per character
    ///
    /// Note: Character canon NEVER contradicts OS canon. OS-level truths
    /// about TalkOS itself are handled by the OS canon layer.
    fn character_canon(&self) -> &CharacterCanon;
}

// ============================================================================
// Public API: Character Registry
// ============================================================================

/// The list of all characters that exist, each under its id.
///
/// The engine, the inference router and the shell each make one and look
/// characters up in it. The characters are held by `Arc`, a shared pointer
/// that counts its owners, so handing one out does not copy it.
#[allow(dead_code)]
pub struct CharacterRegistry {
    characters: HashMap<String, Arc<dyn Character>>,
}

impl CharacterRegistry {
    /// Makes a registry that already holds the built-in characters.
    pub fn new() -> Self {
        let mut registry = Self {
            characters: HashMap::new(),
        };

        // Register built-in characters
        registry.register("paco", Arc::new(paco::PacoCharacter::new()));

        // TODO: register further characters here once they are written. Paco is
        // the only one that exists.

        registry
    }

    /// Adds a character under `id`. One with the same id is replaced.
    pub fn register(&mut self, id: &str, character: Arc<dyn Character>) {
        self.characters.insert(id.to_string(), character);
    }

    /// Returns the character with this id, or None if there is none.
    pub fn get(&self, id: &str) -> Option<Arc<dyn Character>> {
        self.characters.get(id).cloned()
    }

    /// Returns the ids of all characters in alphabetical order.
    pub fn list_all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.characters.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Returns true if there is a character with this id.
    pub fn contains(&self, id: &str) -> bool {
        self.characters.contains_key(id)
    }
}

impl Default for CharacterRegistry {
    /// Returns the same as `new()`: a registry with the built-in characters.
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Public API: Character Settings
// ============================================================================

/// What the user changed about the character.
///
/// memory.rs loads it from the database and saves it there. A slider without
/// a value of its own uses the default of the character.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CharacterSettings {
    /// Currently active character id
    pub active_character: String,

    /// Slider overrides (None = use character default)
    pub humor_override: Option<u8>,
    pub verbosity_override: Option<u8>,
    pub directness_override: Option<u8>,
    pub energy_override: Option<u8>,
    pub proactivity_override: Option<u8>,

    /// Temporary mode flags
    pub no_jokes: bool,
    pub serious_mode: bool,

    /// Per-conversation temporary instructions
    pub temp_instructions: Option<String>,
}

impl Default for CharacterSettings {
    /// Returns the settings of someone who changed nothing: Paco, with the
    /// character's own sliders and no special mode.
    fn default() -> Self {
        Self {
            active_character: "paco".to_string(),
            humor_override: None,
            verbosity_override: None,
            directness_override: None,
            energy_override: None,
            proactivity_override: None,
            no_jokes: false,
            serious_mode: false,
            temp_instructions: None,
        }
    }
}

impl CharacterSettings {
    /// Returns the humor level: the user's own, or else the character's default.
    pub fn effective_humor(&self, character: &dyn Character) -> u8 {
        self.humor_override
            .unwrap_or_else(|| character.default_humor())
    }

    /// Returns the verbosity: the user's own, or else the character's default.
    pub fn effective_verbosity(&self, character: &dyn Character) -> u8 {
        self.verbosity_override
            .unwrap_or_else(|| character.default_verbosity())
    }

    /// Returns the directness: the user's own, or else the character's default.
    pub fn effective_directness(&self, character: &dyn Character) -> u8 {
        self.directness_override
            .unwrap_or_else(|| character.default_directness())
    }

    /// Returns the energy level: the user's own, or else the character's default.
    pub fn effective_energy(&self, character: &dyn Character) -> u8 {
        self.energy_override
            .unwrap_or_else(|| character.default_energy())
    }

    /// Returns the proactivity: the user's own, or else the character's default.
    pub fn effective_proactivity(&self, character: &dyn Character) -> u8 {
        self.proactivity_override
            .unwrap_or_else(|| character.default_proactivity())
    }
}

// END OF FILE
