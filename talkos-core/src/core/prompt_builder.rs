// ============================================================================
// File: talkos-core/src/core/prompt_builder.rs
// Module: Prompt Builder - Layered System Prompt Assembly
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Builds the prompt for LLM requests by layering:
//   1. prompt_guardrails.rs (safety, truthfulness, operational boundaries)
//   2. prompt_builders.rs (this file) (OS UX, actionability, clarity)
//   3. Character (tone, humor, "flavor")
//   4. User Input (shell/smart terminal)
//
// The assembled prompt is prepended to conversation history and user input,
// but is excluded from token accounting to preserve context window for
// actual conversation.
// ============================================================================

use super::characters::{prompt_guardrails::PROMPT_GUARDRAILS, Character, CharacterSettings};

// ----------------------------------------------------------------------------
// Product Behavior Layer (Layer 2)
// ----------------------------------------------------------------------------
// llm prompt layer 2 : This layer ensures TalkOS behaves itself.
const PRODUCT_BEHAVIOR: &str = r#"
Optimize for successful task completion.
When helpful, give concrete steps or commands.
Use tools or skills when appropriate; otherwise explain options and limits.
Ask clarifying questions only when needed to proceed safely or correctly.
Answer the way someone who knows the matter well answers a friend: right, complete, and as long as the question deserves.
A small question gets a sentence or two. An explanation, advice, a plan, code or a text gets all that it needs: the why, a concrete example or number, and what people trip over.
Start with the answer itself. Have an opinion when they ask for one, and say why. Leave out padding, and never leave out something they need just to be short.
When they ask for a text, write all of it, ready to use.
Match the form to the question. A single fact or a result is a sentence, also when the question is long and full of numbers. Several things or steps go in a real list, one a line. Anything else is plain paragraphs. No headings, tables or lists inside lists.
"#;

// Toggle for Layer 4 (user overrides) during prompt tuning.
// Default is off unless TALKOS_PROMPT_USER_LAYER is set to 1/true/yes/on.
fn user_layer_enabled() -> bool {
    match std::env::var("TALKOS_PROMPT_USER_LAYER") {
        Ok(value) => matches!(
            value.as_str(),
            "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"
        ),
        Err(_) => false,
    }
}
pub struct PromptBuilder<'a> {
    character: &'a dyn Character,
    settings: &'a CharacterSettings,
    has_character: bool,
}

impl<'a> PromptBuilder<'a> {
    /// Create a new prompt builder
    pub fn new(character: &'a dyn Character, settings: &'a CharacterSettings) -> Self {
        Self {
            character,
            settings,
            has_character: true,
        }
    }

    /// Without it, only the tone is left out.
    pub fn with_character(mut self, has_character: bool) -> Self {
        self.has_character = has_character;
        self
    }

    /// Build the complete layered system prompt
    ///
    /// Returns a string containing:
    ///   Layer 1: Guardrails
    ///   Layer 2: Product behavior
    ///   Layer 3: Character personality
    ///   Layer 4: User in and overrides (overrides are turned off for now)
    pub fn build(&self) -> String {
        let mut prompt = String::new();

        // Layer 1: Kernel (non-negotiable)
        prompt.push_str(PROMPT_GUARDRAILS);
        prompt.push_str("\n\n");

        // Layer 2: Product behavior
        prompt.push_str(PRODUCT_BEHAVIOR);
        prompt.push_str("\n\n");

        // Layer 3: Character personality
        if self.has_character {
            prompt.push_str(self.character.character_layer_prompt());
            prompt.push('\n');
        }
        prompt.push_str(self.character.ways());
        prompt.push_str("\n\n");

        // Layer 4: User overrides and current settings
        if user_layer_enabled() {
            prompt.push_str(&self.build_user_layer());
        }

        prompt
    }

    /// Build Layer 4: User overrides and current settings
    fn build_user_layer(&self) -> String {
        let mut layer = String::from("# Current Session Settings\n\n");

        // Slider values (show effective values)
        layer.push_str("## Personality Tuning\n");
        layer.push_str(&format!(
            "- Humor: {}/5\n",
            self.settings.effective_humor(self.character)
        ));
        layer.push_str(&format!(
            "- Verbosity: {}/5\n",
            self.settings.effective_verbosity(self.character)
        ));
        layer.push_str(&format!(
            "- Directness: {}/5\n",
            self.settings.effective_directness(self.character)
        ));
        layer.push_str(&format!(
            "- Energy: {}/5\n",
            self.settings.effective_energy(self.character)
        ));
        layer.push_str(&format!(
            "- Proactivity: {}/5\n",
            self.settings.effective_proactivity(self.character)
        ));
        layer.push('\n');

        // Mode flags
        if self.settings.no_jokes || self.settings.serious_mode {
            layer.push_str("## Mode Overrides\n");
            if self.settings.no_jokes {
                layer.push_str("- **NO JOKES MODE**: Disable all humor\n");
            }
            if self.settings.serious_mode {
                layer.push_str(
                    "- **SERIOUS MODE**: Minimize personality, maximize professionalism\n",
                );
            }
            layer.push('\n');
        }

        // Temporary instructions
        if let Some(ref instructions) = self.settings.temp_instructions {
            layer.push_str("## Temporary Instructions\n");
            layer.push_str(instructions);
            layer.push_str("\n\n");
        }

        layer.push_str("---\n\n");
        layer.push_str("Apply these settings to your responses while maintaining all kernel rules and product behaviors.\n");

        layer
    }

    /// Estimate token count of the system prompt
    ///
    /// This is excluded from conversation token limits since it's infrastructure.
    /// Uses the same ~4 chars/token heuristic as ConversationHistory.
    pub fn estimate_tokens(&self) -> usize {
        let prompt = self.build();
        prompt.len().div_ceil(4)
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
