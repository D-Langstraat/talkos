// ============================================================================
// File: talkos-core/src/core/types.rs
// Module: Shared Inference Types (placeholder)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// STUB: simple shapes for a question to a model and its answer.
//
//   - Nothing in TalkOS uses them now. The real types are next to the code
//     that needs them, for example in interprocess_communication/messages.rs.
// ============================================================================

/// A request from the user or from another part of TalkOS.
#[derive(Debug, Clone)]
pub struct InferenceRequest {
    /// The text as it was typed or said.
    pub text: String,
}

/// The answer to an InferenceRequest.
#[derive(Debug, Clone)]
pub struct InferenceResponse {
    /// The text that the model wrote.
    pub text: String,
}

// END OF FILE
