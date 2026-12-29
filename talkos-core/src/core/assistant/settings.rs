//! Is this about a setting of the computer? Whatever TalkOS can't set by
//! itself ends at the page that does, so nobody is left with "I don't know
//! how".

const POLITE: &[&str] = &[
    "please ",
    "hey ",
    "paco ",
    "can you ",
    "could you ",
    "can you please ",
    "would you ",
    "just ",
    "now ",
    "ok ",
    "i want you to ",
    "i want to ",
    "i need you to ",
    "i need to ",
    "i'd like you to ",
    "i'd like to ",
    "i would like to ",
    "help me ",
];

fn bare(text: &str) -> String {
    let mut low = text.trim().to_lowercase().replace('\u{2019}', "'");
    while let Some(rest) = POLITE.iter().find_map(|p| low.strip_prefix(p)) {
        low = rest.trim_start_matches([',', ' ']).to_string();
    }
    low
}

fn has(low: &str, any: &[&str]) -> bool {
    low.split(|c: char| !c.is_alphanumeric())
        .any(|w| any.contains(&w))
}

pub(super) fn names_settings(text: &str) -> bool {
    has(&text.to_lowercase(), &["settings"])
}

const PLACES: &[&str] = &["settings", "preferences", "prefs"];

/// "Open the sound settings", "display preferences": the page is what they
/// want. "Turn it down in the settings" is a job, and says which way.
pub(super) fn wants_the_page(text: &str) -> bool {
    let low = bare(text);
    let words: Vec<&str> = low.split_whitespace().collect();
    let last = words
        .last()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()));
    let goes = [
        "open", "show", "go", "bring", "take", "pull", "where", "get", "find", "launch",
    ];
    // "The settings for Users".
    let of_something = words
        .windows(2)
        .any(|w| PLACES.contains(&w[0]) && ["for", "of", "about"].contains(&w[1]));
    has(&low, PLACES)
        && (of_something || last.is_some_and(|last| PLACES.contains(&last)))
        && (words.len() <= 4 || goes.contains(&words[0]))
        || asks_where(text)
}

/// The job in "turn it off in the settings" and "use system settings to turn
/// it off", without the way there. I have ways of my own.
pub(super) fn without_the_way_there(text: &str) -> Option<String> {
    const LEADS: &[&str] = &[
        "in", "from", "via", "through", "using", "with", "inside", "under", "use", "open", "go",
        "at",
    ];
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain = |i: usize| {
        let word = words[i].trim_matches(|c: char| !c.is_alphanumeric());
        word.to_lowercase()
    };
    let end = (0..words.len()).find(|i| PLACES.contains(&plain(*i).as_str()))?;
    let start = (end.saturating_sub(5)..end).find(|i| LEADS.contains(&plain(*i).as_str()))?;
    let mut rest = words[..start].to_vec();
    let mut after = words[end + 1..].to_vec();
    while after
        .first()
        .is_some_and(|w| ["and", "to", "then", "app", "menu"].contains(w))
    {
        after.remove(0);
    }
    rest.extend(after);
    let whole = rest.join(" ");
    let whole = whole.trim_matches([',', ' ']);
    (rest.len() > 1).then(|| whole.to_string())
}

/// "Where are the settings for my printer", "how do I get to the sound
/// settings": the page itself is the answer.
pub(super) fn asks_where(text: &str) -> bool {
    let low = text.to_lowercase();
    names_settings(&low)
        && (has(&low, &["where"])
            || has(&low, &["how"]) && has(&low, &["get", "find", "open", "reach", "see"]))
        && !has(&low, &["saved", "stored", "kept", "keep", "store", "save"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_settings_are() {
        assert!(asks_where("where are the settings for my printer"));
        assert!(asks_where("How do I get to the sound settings?"));
        assert!(!asks_where("where are my settings saved"));
        assert!(!asks_where("how do settings work"));
    }
}
