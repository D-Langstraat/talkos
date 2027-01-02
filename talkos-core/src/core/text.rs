// ============================================================================
// File: talkos-core/src/core/text.rs
// Module: Text Helpers
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Small text helpers shared by the parts that interpret what people type.
//
//   - Slips of the finger: is_typo_of and is_jumble_of say whether a word was
//     probably meant to be another one. They help to find programs, commands
//     and files by a name that was not typed quite right.
//   - Length: shorten cuts a text for display.
//   - Limits: capital letters count as different. The caller has to bring
//     both words to the same form first.
// ============================================================================

/// Returns how many edits turn `a` into `b`. An edit adds, removes or replaces
/// one character, or swaps two neighbors.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // The usual table for this has one row for each character of `a` and one
    // column for each character of `b`. Only the last two rows are ever needed:
    // `last` for the plain edits, and `before` for a swap, which reaches two
    // rows back.
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + cost);
            // The two last characters are the same ones in the other order, so
            // one swap does it.
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// Returns true if `typed` is plausibly a slip of the finger for `meant`.
///
/// Words of up to 3 letters must match exactly, because too many of them are
/// one letter apart. Up to 7 letters allow one edit, longer ones two.
pub fn is_typo_of(typed: &str, meant: &str) -> bool {
    let allowed = match meant.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    };
    // The lengths come first, because comparing them is quick and rules out
    // most words.
    typed.chars().count().abs_diff(meant.chars().count()) <= allowed
        && edit_distance(typed, meant) <= allowed
}

/// Returns true if `typed` has nearly the letters of `meant` in another order,
/// like "ternamal" for "terminal".
///
/// Only words of 7 letters or more count. One letter may be extra and one may
/// be missing.
pub fn is_jumble_of(typed: &str, meant: &str) -> bool {
    if meant.chars().count() < 7 {
        return false;
    }
    // `left` holds the letters of `meant` that were not found yet. Each letter
    // of `typed` crosses one out, and what finds none is counted as extra.
    let mut left: Vec<char> = meant.chars().collect();
    let extra = typed
        .chars()
        .filter(|c| match left.iter().position(|l| l == c) {
            Some(i) => {
                left.remove(i);
                false
            }
            None => true,
        })
        .count();
    extra <= 1 && left.len() <= 1 && edit_distance(typed, meant) <= 3
}

/// Returns the first `max` characters, with an ellipsis at the end when
/// something was cut. A text that fits comes back as it is.
pub fn shorten(text: &str, max: usize) -> String {
    // char_indices gives the byte position of each character. Cutting there
    // never splits a character that takes more than one byte.
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A swap of neighbors counts as one edit, and the plain cases are right.
    #[test]
    fn counts_edits_and_swaps() {
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("waht", "what"), 1);
        assert_eq!(edit_distance("firefox", "firefox"), 0);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    /// Longer words forgive one slip, and short ones none.
    #[test]
    fn short_words_get_no_slack() {
        assert!(is_typo_of("shutdwon", "shutdown"));
        assert!(is_typo_of("voluem", "volume"));
        assert!(!is_typo_of("cat", "car"));
        assert!(!is_typo_of("mail", "find"));
    }

    /// A text with an accented letter is cut between characters, not inside
    /// one.
    #[test]
    fn shortening_never_splits_a_character() {
        assert_eq!(shorten("añb", 2), "añ…");
        assert_eq!(shorten("añb", 3), "añb");
    }
}

// END OF FILE
