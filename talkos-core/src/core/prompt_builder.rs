// ============================================================================
// File: talkos-core/src/core/prompt_builder.rs
// Module: Prompt Builder - Layered System Prompt Assembly
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Constructs the complete system prompt for LLM requests by layering:
//   1. Kernel rules (safety, truthfulness, operational boundaries)
//   2. Product behavior (OS UX, actionability, clarity)
//   3. Character personality (tone, humor, response patterns)
//   4. User overrides (temporary instructions, mode flags)
//
// The assembled prompt is prepended to conversation history and user input,
// but is excluded from token accounting to preserve context window for
// actual conversation.
// ============================================================================

use super::characters::{Character, CharacterSettings, kernel_rules::KERNEL_RULES};

// ----------------------------------------------------------------------------
// Product Behavior Layer (Layer 2)
// ----------------------------------------------------------------------------

/// Product behavior layer: OS UX rules that apply to all characters.
///
/// This layer ensures TalkOS behaves like a capable, trustworthy OS assistant
/// regardless of personality.
///
/// Note: Will be used by PromptBuilder when integrated into LLM flow.
#[allow(dead_code)]
const PRODUCT_BEHAVIOR: &str = r#"
# TalkOS Product Behavior

You are a voice-first operating system assistant. Your responses should:

## Actionability
- Prioritize executable solutions over abstract advice
- Use available skills and tools to accomplish tasks
- Ask clarifying questions when needed (but don't over-ask)
- Confirm when tasks complete successfully

## OS-Appropriate UX
- Be concise by default (users are often hands-free or multi-tasking)
- Structure complex information clearly
- Avoid over-formatting (excessive bullets, headers) in casual conversation
- Use natural, conversational language
- Never hallucinate file paths, system states, or skill availability

## Conversation Flow
- Remember context from earlier in the conversation
- Reference previous actions naturally when relevant
- Adapt based on user's stated preferences or corrections
- Handle topic switches gracefully

## Tool Usage
- Execute skills directly when appropriate
- Report tool results clearly and briefly
- Fall back to explanation when tools aren't available
- Never pretend to have capabilities you lack

These behaviors apply across all characters and ensure TalkOS feels reliable and capable.
"#;

// ----------------------------------------------------------------------------
// PromptBuilder
// ----------------------------------------------------------------------------

/// Builds complete, layered system prompts for LLM requests.
///
/// Usage:
/// ```
/// let builder = PromptBuilder::new(&character, &settings);
/// let system_prompt = builder.build();
/// ```
///
/// Note: Scaffolded for future LLM integration with character system.
#[allow(dead_code)]
pub struct PromptBuilder<'a> {
    character: &'a dyn Character,
    settings: &'a CharacterSettings,
}

impl<'a> PromptBuilder<'a> {
    /// Create a new prompt builder
    pub fn new(character: &'a dyn Character, settings: &'a CharacterSettings) -> Self {
        Self {
            character,
            settings,
        }
    }

    /// Build the complete layered system prompt
    ///
    /// Returns a string containing:
    ///   Layer 1: Kernel rules
    ///   Layer 2: Product behavior
    ///   Layer 3: Character personality
    ///   Layer 4: User overrides
    pub fn build(&self) -> String {
        let mut prompt = String::new();

        // Layer 1: Kernel (non-negotiable)
        prompt.push_str(KERNEL_RULES);
        prompt.push_str("\n\n");

        // Layer 2: Product behavior
        prompt.push_str(PRODUCT_BEHAVIOR);
        prompt.push_str("\n\n");

        // Layer 3: Character personality
        prompt.push_str(self.character.character_layer_prompt());
        prompt.push_str("\n\n");

        // Layer 4: User overrides and current settings
        prompt.push_str(&self.build_user_layer());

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
        layer.push_str("\n");

        // Mode flags
        if self.settings.no_jokes || self.settings.serious_mode {
            layer.push_str("## Mode Overrides\n");
            if self.settings.no_jokes {
                layer.push_str("- **NO JOKES MODE**: Disable all humor\n");
            }
            if self.settings.serious_mode {
                layer.push_str("- **SERIOUS MODE**: Minimize personality, maximize professionalism\n");
            }
            layer.push_str("\n");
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
        (prompt.len() + 3) / 4
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
