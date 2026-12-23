//! Small text helpers shared by the parts that interpret what people type.

/// Edits needed to turn `a` into `b`, counting a swap of neighbours as one.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// Whether `typed` is plausibly a slip of the finger for `meant`. Short words
/// must match exactly: too many of them are one letter apart.
pub fn is_typo_of(typed: &str, meant: &str) -> bool {
    let allowed = match meant.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    };
    typed.chars().count().abs_diff(meant.chars().count()) <= allowed
        && edit_distance(typed, meant) <= allowed
}

/// Nearly the same letters in another order: "ternamal". Only for long words.
pub fn is_jumble_of(typed: &str, meant: &str) -> bool {
    if meant.chars().count() < 7 {
        return false;
    }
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

/// The first `max` characters, with an ellipsis when something was cut.
pub fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_edits_and_swaps() {
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("waht", "what"), 1);
        assert_eq!(edit_distance("firefox", "firefox"), 0);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn short_words_get_no_slack() {
        assert!(is_typo_of("shutdwon", "shutdown"));
        assert!(is_typo_of("voluem", "volume"));
        assert!(!is_typo_of("cat", "car"));
        assert!(!is_typo_of("mail", "find"));
    }

    #[test]
    fn shortening_never_splits_a_character() {
        assert_eq!(shorten("añb", 2), "añ…");
        assert_eq!(shorten("añb", 3), "añb");
    }
}
