// ============================================================================
// File: talkos-core/src/core/prompt_builder.rs
// Module: Prompt Builder
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Puts the system prompt together. That is the text that tells the language
// model how to behave, before it sees any message.
//
// The layers, in this order:
//   1. The guardrails (characters/prompt_guardrails.rs)
//   2. The character: who it is and how it sounds
//   3. Product rules (PRODUCT_BEHAVIOR in this file), and what holds for the
//      answers of the character in any case
//   4. The settings of the user, only if TALKOS_PROMPT_USER_LAYER is on
//
//   - What the user typed is not part of it. The callers send that as
//     messages of its own.
//   - Tokens: the prompt is left out when the length of a conversation is
//     counted. `estimate_tokens` gives its size.
// ============================================================================

use super::characters::{prompt_guardrails::PROMPT_GUARDRAILS, Character, CharacterSettings};

// ----------------------------------------------------------------------------
// Product Behavior Layer (Layer 3)
// ----------------------------------------------------------------------------
// How TalkOS answers, whatever the character is. This text goes to the model.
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

/// Returns true if layer 4 (the settings of the user) goes into the prompt.
///
/// It is off unless TALKOS_PROMPT_USER_LAYER is set to 1, true, yes or on.
fn user_layer_enabled() -> bool {
    match std::env::var("TALKOS_PROMPT_USER_LAYER") {
        Ok(value) => matches!(
            value.as_str(),
            "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"
        ),
        Err(_) => false,
    }
}
/// Builds the system prompt for one character with the settings of the user.
///
/// It only borrows both, for as long as `'a` lasts, so nothing is copied.
pub struct PromptBuilder<'a> {
    character: &'a dyn Character,
    settings: &'a CharacterSettings,
    has_character: bool,
}

impl<'a> PromptBuilder<'a> {
    /// Makes a builder for this character and these settings, with its tone on.
    pub fn new(character: &'a dyn Character, settings: &'a CharacterSettings) -> Self {
        Self {
            character,
            settings,
            has_character: true,
        }
    }

    /// Turns the tone of the character on or off, and returns the builder. When it
    /// is off, only the tone is left out: the other rules of the character stay.
    pub fn with_character(mut self, has_character: bool) -> Self {
        self.has_character = has_character;
        self
    }

    /// Puts all layers together and returns the system prompt.
    ///
    /// The order is the one in the file header. Layer 4 is left out unless its
    /// variable turns it on.
    pub fn build(&self) -> String {
        let mut prompt = String::new();

        // Layer 1: Guardrails. They come first and are never left out.
        prompt.push_str(PROMPT_GUARDRAILS);
        prompt.push_str("\n\n");

        // Layer 2: Who it is. It is left out when its tone is turned off.
        if self.has_character {
            prompt.push_str(self.character.character_layer_prompt());
            prompt.push_str("\n\n");
        }

        // Layer 3: Product behavior, and the ways that stay in any case
        prompt.push_str(PRODUCT_BEHAVIOR);
        prompt.push_str("\n\n");
        prompt.push_str(self.character.ways());
        prompt.push_str("\n\n");

        // Layer 4: Settings of the user
        if user_layer_enabled() {
            prompt.push_str(&self.build_user_layer());
        }

        prompt
    }

    /// Returns layer 4: the values of the sliders, the modes that are on, and the
    /// temporary instructions if there are any.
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

    /// Returns about how many tokens the system prompt has.
    ///
    /// It counts four bytes for a token, which is a rough rule for English text.
    pub fn estimate_tokens(&self) -> usize {
        let prompt = self.build();
        prompt.len().div_ceil(4)
    }
}

// END OF FILE
