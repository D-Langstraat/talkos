// ============================================================================
// File: talkos-core/src/core/characters/mod.rs
// Module: Character System
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the character system for TalkOS, allowing the LLM to
// have different personalities and response styles while maintaining the same
// core capabilities and safety guardrails.
//
// Architecture:
//   - Character-as-code: Rust modules are source of truth
//   - SQL customization: User preferences stored in database
//   - Layered prompts: kernel -> product -> character -> user overrides
//
// Design principles:
//   - Characters change style, NEVER capabilities or guardrails
//   - System prompts are excluded from token accounting
//   - Character switching only affects future messages
// ============================================================================

use std::collections::HashMap;
use std::sync::Arc;

// Re-export character implementations
pub mod intent;
pub mod paco;
pub mod prompt_guardrails;

// Re-export intent type for convenience
pub use intent::CompletionIntent;

// Import canon types for character trait
use crate::core::canon::CharacterCanon;

// ----------------------------------------------------------------------------
// Character Trait
// ----------------------------------------------------------------------------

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
/// Note: Trait and implementations are scaffolded for future character switching.
/// PacoCharacter exists but is not yet integrated into the shell's LLM flow.
#[allow(dead_code)]
pub trait Character: Send + Sync {
    /// Unique identifier for this character (e.g., "paco", "cortex")
    fn id(&self) -> &str;

    /// Human-readable name (e.g., "Paco")
    fn name(&self) -> &str;

    /// Short description for /character list display
    fn description(&self) -> &str;

    /// The character's personality layer of the system prompt.
    /// This is injected AFTER kernel and product layers.
    fn character_layer_prompt(&self) -> &str;

    /// What holds for the character's answers whatever they sound like. It
    /// stays when somebody turned the personality off.
    fn ways(&self) -> &str {
        ""
    }

    /// Optional boot greeting (shown once on startup), with the user's name
    /// when they have told it
    fn boot_greeting(&self, _name: Option<&str>) -> Option<String> {
        None
    }

    /// Optional success flavor (shown occasionally after task completion)
    /// Intent indicates what operation just completed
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

// ----------------------------------------------------------------------------
// Character Registry
// ----------------------------------------------------------------------------

/// Central registry of all available characters.
///
/// Similar to SkillRegistry, this provides:
///   - Character lookup by id
///   - List all available characters
///   - Thread-safe access via Arc<CharacterRegistry>
///
/// Note: Will be used when character switching UI is implemented.
#[allow(dead_code)]
pub struct CharacterRegistry {
    characters: HashMap<String, Arc<dyn Character>>,
}

impl CharacterRegistry {
    /// Create a new registry and populate with built-in characters
    pub fn new() -> Self {
        let mut registry = Self {
            characters: HashMap::new(),
        };

        // Register built-in characters
        registry.register("paco", Arc::new(paco::PacoCharacter::new()));

        // Future characters:
        // registry.register("cortex", Arc::new(cortex::CortexCharacter));
        // registry.register("whisper", Arc::new(whisper::WhisperCharacter));

        registry
    }

    /// Register a character implementation
    pub fn register(&mut self, id: &str, character: Arc<dyn Character>) {
        self.characters.insert(id.to_string(), character);
    }

    /// Get a character by id
    pub fn get(&self, id: &str) -> Option<Arc<dyn Character>> {
        self.characters.get(id).cloned()
    }

    /// List all registered character ids (alphabetically sorted)
    pub fn list_all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.characters.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Check if a character exists
    pub fn contains(&self, id: &str) -> bool {
        self.characters.contains_key(id)
    }
}

impl Default for CharacterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ----------------------------------------------------------------------------
// Character Settings (from SQL)
// ----------------------------------------------------------------------------

/// User customizations for character behavior, loaded from database.
///
/// These override the character's defaults and allow per-user tuning.
///
/// Note: Will be loaded from SQL when character customization UI is added.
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
    /// Get effective humor level (override or character default)
    pub fn effective_humor(&self, character: &dyn Character) -> u8 {
        self.humor_override
            .unwrap_or_else(|| character.default_humor())
    }

    /// Get effective verbosity level
    pub fn effective_verbosity(&self, character: &dyn Character) -> u8 {
        self.verbosity_override
            .unwrap_or_else(|| character.default_verbosity())
    }

    /// Get effective directness level
    pub fn effective_directness(&self, character: &dyn Character) -> u8 {
        self.directness_override
            .unwrap_or_else(|| character.default_directness())
    }

    /// Get effective energy level
    pub fn effective_energy(&self, character: &dyn Character) -> u8 {
        self.energy_override
            .unwrap_or_else(|| character.default_energy())
    }

    /// Get effective proactivity level
    pub fn effective_proactivity(&self, character: &dyn Character) -> u8 {
        self.proactivity_override
            .unwrap_or_else(|| character.default_proactivity())
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
