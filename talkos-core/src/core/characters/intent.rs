// ============================================================================
// File: talkos-core/src/core/characters/intent.rs
// Module: Completion Intent Types
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Names what kind of work was just finished, for example a search or a fix,
// so that a character can say a fitting word about it (see
// `Character::success_flavor` in characters/mod.rs).
//
//   - Why an enum: the compiler checks every kind. Comparing free text would
//     break without a warning when somebody writes a word another way.
//   - Limit: nothing in TalkOS passes an intent yet. The types and the
//     answers are written, but no finished task calls them.
// ============================================================================

/// The kind of work that was completed.
///
/// The code that did the work knows what happened and picks the value. The
/// character then picks its words by it, without looking at any text.
///
/// No caller uses it yet, so `dead_code` is allowed below.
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
    /// Turns a common English verb into an intent, in upper or lower case.
    ///
    /// `verb` is one word, such as "find". Returns None if the verb is not in the
    /// list below. It is meant for places that only know the kind of work at run
    /// time. Nothing calls it yet.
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

// END OF FILE
