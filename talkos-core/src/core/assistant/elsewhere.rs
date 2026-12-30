// ============================================================================
// File: talkos-core/src/core/assistant/elsewhere.rs
// Module: Words from Other Computers (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What things are called on other computers. People bring their words along,
// so "night shift" is the night light and "this pc" is this computer.
//
//   - Used by: meant.rs, as one of the other ways to say a request.
//   - Limit: only whole words and whole requests from these lists are changed.
// ============================================================================

/// What it's called there, and what it is here. Each entry is tried in this
/// order, so a longer name stands before a shorter one that is part of it:
/// "a finder window" before "finder".
const CALLED: &[(&str, &str)] = &[
    ("windows explorer", "files"),
    ("file explorer", "files"),
    ("file manager", "files"),
    ("a finder window", "files"),
    ("finder", "files"),
    ("night shift", "night light"),
    ("blue light filter", "night light"),
    ("focus assist", "do not disturb"),
    ("focus mode", "do not disturb"),
    ("quiet hours", "do not disturb"),
    ("menu bar", "top bar"),
    ("system tray", "top bar"),
    ("system preferences", "settings"),
    ("system settings", "settings"),
    ("control panel", "settings"),
    ("recycle bin", "trash"),
    ("recycling bin", "trash"),
    ("dark appearance", "dark mode"),
    ("light appearance", "light mode"),
    ("command prompt", "terminal"),
    ("powershell", "terminal"),
    ("chromebook", "computer"),
    ("macbook", "computer"),
    ("mac", "computer"),
    ("pc", "computer"),
    ("laptop", "computer"),
    ("imac", "computer"),
];

/// Whole requests that go by another name there, and how they are said here.
const ASKED: &[(&str, &str)] = &[
    ("turn on focus", "turn on do not disturb"),
    ("turn off focus", "turn off do not disturb"),
    ("focus on", "turn on do not disturb"),
    ("focus off", "turn off do not disturb"),
    ("open the start menu", "what apps do I have"),
    ("open start menu", "what apps do I have"),
    ("show the start menu", "what apps do I have"),
    ("open launchpad", "what apps do I have"),
    ("show launchpad", "what apps do I have"),
    ("show my launchpad", "what apps do I have"),
    ("about this mac", "tell me about this computer"),
    ("about this pc", "tell me about this computer"),
    ("about this computer", "tell me about this computer"),
];

/// Names for the mode that switches off everything that sends.
const FLYING: &[&str] = &[
    "airplane mode",
    "aeroplane mode",
    "flight mode",
    "plane mode",
];

/// Puts a request into the words that hold here. Returns None when nothing in
/// it was foreign.
pub(super) fn in_words_from_here(text: &str) -> Option<String> {
    let low = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    if FLYING.iter().any(|name| low.contains(name)) {
        let words: Vec<&str> = low.split_whitespace().collect();
        let off = words
            .iter()
            .any(|w| ["off", "disable", "stop", "leave"].contains(w));
        // Airplane mode on means wifi off, so the two are the other way round.
        let way = if off { "on" } else { "off" };
        return Some(format!("turn wifi {way} and turn bluetooth {way}"));
    }
    if let Some((_, here)) = ASKED.iter().find(|(there, _)| *there == low) {
        return Some((*here).to_string());
    }
    let mut out = format!(" {} ", text.trim());
    let mut changed = false;
    for (there, here) in CALLED {
        let there = format!(" {there} ");
        // Only as whole words, which is why there are spaces around it. The
        // place is found in the lower case copy and used in the original, so
        // both need the same number of bytes, or it isn't safe.
        let lower = out.to_lowercase();
        if lower.len() != out.len() {
            return None;
        }
        if let Some(at) = lower.find(&there) {
            out.replace_range(at + 1..at + there.len() - 1, here);
            changed = true;
        }
    }
    changed.then(|| out.trim().to_string())
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that foreign words are replaced, and that a word like "machine"
    /// that only contains one is not.
    #[test]
    fn words_from_other_computers_are_put_into_ours() {
        for (said, here) in [
            ("turn on night shift", "turn on night light"),
            ("put the mac to sleep", "put the computer to sleep"),
            ("Open My Downloads in Finder", "Open My Downloads in files"),
            ("airplane mode on", "turn wifi off and turn bluetooth off"),
            (
                "turn airplane mode off",
                "turn wifi on and turn bluetooth on",
            ),
            ("empty the recycle bin", "empty the trash"),
        ] {
            assert_eq!(in_words_from_here(said).as_deref(), Some(here), "{said}");
        }
        assert_eq!(in_words_from_here("open the machine learning notes"), None);
    }
}

// END OF FILE
