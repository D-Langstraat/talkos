// ============================================================================
// File: talkos-core/src/core/assistant/moving.rs
// Module: File Name Endings (small helper)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells whether a name has an ending like ".txt", so that a file can be told
// from other words.
//
//   - How it fits in: make.rs uses it to find the name of a new file in a
//     sentence.
//   - Requests to move a file, like "send a.txt to the home folder", are not
//     read here.
// ============================================================================

/// Whether a name has something before its last dot and one to five letters or
/// digits after it. So "flush.md" has an ending, and ".bashrc" has none.
pub(super) fn has_an_ending(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, end)| {
        !stem.is_empty() && (1..=5).contains(&end.len()) && end.chars().all(char::is_alphanumeric)
    })
}

// END OF FILE
