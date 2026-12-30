// ============================================================================
// File: talkos-core/src/core/policy.rs
// Module: Policy Manager (STUB)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// STUB: the place for rules that are applied to input before the language
// model sees it. There are no rules in it, and nothing in TalkOS calls it.
//
//   - What it does now: it hands the text back unchanged.
//   - Ideas for it, none of them built here: allowed actions, permission
//     levels, choosing between a local and a cloud model, privacy modes, and
//     changing the input.
// ============================================================================

/// STUB: holds nothing yet.
pub struct PolicyManager;

impl Default for PolicyManager {
    /// Returns the same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyManager {
    /// Makes a new manager. There is nothing to set up yet.
    pub fn new() -> Self {
        PolicyManager
    }

    /// STUB: returns `input` unchanged.
    ///
    /// It is meant to apply the rules and return the text that is left.
    pub fn apply_policies(&self, input: &str) -> String {
        // TODO: decide which rules belong here and apply them to `input`:
        //   - remove or change parts of the text
        //   - warn about commands that are not allowed
        //   - follow the privacy settings
        input.to_string()
    }
}

// END OF FILE
