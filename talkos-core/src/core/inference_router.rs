//
// core/inference_router.rs
// -------------------------
// The Inference Router is the central decision-maker for TalkOS.
// Every piece of text, audio transcription, or command eventually
// flows through this module.
//
// In the future, this router will:
//   • decide between local inference vs. cloud inference
//   • dispatch work to the skills runtime
//   • apply policies (safety, permissions, context)
//   • manage multi-turn context and memory
//
// For now, this is a STUB implementation — it compiles, runs,
// and forms the structure for the real logic you’ll add later.
//

use crate::core::policy::PolicyManager;

pub struct InferenceRouter {
    // The policy engine is responsible for applying rules and filters
    // before TalkOS generates a response. Eventually this will handle:
    //   • safety checks
    //   • mode selection (local mode, private mode, cloud mode)
    //   • system capabilities
    policy: PolicyManager,
}

impl InferenceRouter {
    // Constructor: creates a new InferenceRouter with a default PolicyManager.
    pub fn new() -> Self {
        InferenceRouter {
            policy: PolicyManager::new(),
        }
    }

    // Main entry point for routing input through the system.
    // Parameters:
    //   input: &str — the text or command that needs processing.
    //
    // Returns:
    //   A String response (placeholder for now).
    pub fn route(&self, input: &str) -> String {
        // Apply policy rules first (placeholder — returns unchanged input).
        let processed_input = self.policy.apply_policies(input);

        // TODO (future):
        //   • If offline → route to local model (llama.cpp, etc.)
        //   • If online → decide between cloud / hybrid inference
        //   • If skill invocation → send to skills runtime
        //
        // For now, we return a simple stub message.
        format!("(stub inference) {}", processed_input)
    }
}
