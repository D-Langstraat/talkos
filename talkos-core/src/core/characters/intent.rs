// ============================================================================
// File: talkos-core/src/core/characters/intent.rs
// Module: Completion Intent Types
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines type-safe completion intents for character success acknowledgments.
// Replaces fragile string matching with compiler-enforced precision.
//
// Usage:
//   let intent = CompletionIntent::Search;
//   if let Some(msg) = character.success_flavor(Some(intent)) {
//       println!("{}", msg);
//   }
// ============================================================================

/// Represents the intent or outcome of a completed operation.
///
/// This enum allows characters to provide context-appropriate acknowledgments
/// without fragile string matching. The calling code determines what actually
/// happened and passes the appropriate intent.
///
/// Note: Implemented and ready for use. Will be called when success_flavor is
/// integrated into the shell's completion flow.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionIntent {
    /// User searched for or located something
    Search,

    /// User fixed or debugged something
    Fix,

    /// User created or built something
    Create,

    /// System saved or remembered something
    Remember,

    /// User executed a command or script
    Execute,

    /// User analyzed or processed data
    Analyze,

    /// User modified or updated something
    Modify,

    /// User deleted or removed something
    Delete,

    /// Generic completion (fallback)
    Complete,
}

impl CompletionIntent {
    /// Helper to convert from common action verbs.
    /// Useful for shell integration when intent isn't known at compile time.
    ///
    /// Returns None if the verb doesn't map to a known intent.
    pub fn from_verb(verb: &str) -> Option<Self> {
        match verb.to_lowercase().as_str() {
            "search" | "find" | "query" => Some(Self::Search),
            "fix" | "debug" | "repair" => Some(Self::Fix),
            "create" | "build" | "make" => Some(Self::Create),
            "save" | "remember" | "store" => Some(Self::Remember),
            "execute" | "run" | "invoke" => Some(Self::Execute),
            "analyze" | "process" | "compute" => Some(Self::Analyze),
            "modify" | "update" | "edit" => Some(Self::Modify),
            "delete" | "remove" | "clear" => Some(Self::Delete),
            _ => None,
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
