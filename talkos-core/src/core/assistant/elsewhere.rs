//! What things are called on other computers. People bring their words along,
//! so "night shift" is the night light and "this pc" is this computer.

/// What it's called there, and what it is here. Longer ones first, because the
/// first that fits is taken.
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

/// Whole requests that go by another name.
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

const FLYING: &[&str] = &[
    "airplane mode",
    "aeroplane mode",
    "flight mode",
    "plane mode",
];

/// The same, only where the words mean nothing else in here.
pub(super) fn certain(text: &str) -> Option<String> {
    let low = format!(" {} ", text.to_lowercase());
    let foreign = CALLED
        .iter()
        .any(|(there, _)| there.contains(' ') && low.contains(&format!(" {there} ")));
    let asked = low.trim().trim_end_matches(['.', '!', '?']);
    let whole = ASKED.iter().any(|(there, _)| *there == asked);
    let flies = FLYING.iter().any(|name| low.contains(name));
    (foreign || whole || flies)
        .then(|| in_words_from_here(text))
        .flatten()
}

/// The same in the words that hold here, or `None` when nothing was foreign.
pub(super) fn in_words_from_here(text: &str) -> Option<String> {
    let low = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    if FLYING.iter().any(|name| low.contains(name)) {
        let words: Vec<&str> = low.split_whitespace().collect();
        let off = words
            .iter()
            .any(|w| ["off", "disable", "stop", "leave"].contains(w));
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
        // Only as whole words. The same bytes in both, or it isn't safe.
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

#[cfg(test)]
mod tests {
    use super::*;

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
