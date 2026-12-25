//! Names that mean two places. A small model answers for the one it hears of
//! most, so it is told about the other when nobody said which.

use crate::core::lang;

/// The name, and words that say which one is meant.
const TWO: &[(&str, &[&str])] = &[
    (
        "georgia",
        &[
            "state", "country", "us", "usa", "atlanta", "tbilisi", "caucasus", "font",
        ],
    ),
    ("korea", &["south", "north", "seoul", "pyongyang"]),
    (
        "congo",
        &[
            "democratic",
            "republic",
            "drc",
            "kinshasa",
            "brazzaville",
            "river",
        ],
    ),
    (
        "washington",
        &["state", "dc", "d", "city", "george", "seattle", "post"],
    ),
];

pub(super) fn for_prompt(question: &str) -> Option<String> {
    let low = question.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
    // About a place, and not about someone with that name.
    const PLACE: &[&str] = &[
        "capital",
        "where",
        "population",
        "people",
        "flag",
        "big",
        "far",
        "language",
        "currency",
        "money",
        "border",
        "borders",
        "weather",
        "president",
        "governor",
        "size",
    ];
    if !words.iter().any(|w| PLACE.contains(w)) {
        return None;
    }
    let (name, _) = TWO
        .iter()
        .find(|(name, which)| words.contains(name) && !words.iter().any(|w| which.contains(w)))?;
    let both = lang::named_in_english("same_name", name);
    let answer = lang::named_in_english("same_name", "answer for both");
    Some(format!("{both} {answer}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_when_nobody_said_which() {
        assert!(for_prompt("capital of georgia")
            .unwrap()
            .contains("Tbilisi"));
        assert!(for_prompt("what's the capital of georgia the state").is_none());
        assert!(for_prompt("capital of south korea").is_none());
        assert!(for_prompt("capital of france").is_none());
        assert!(for_prompt("write to georgia about lunch").is_none());
    }
}
