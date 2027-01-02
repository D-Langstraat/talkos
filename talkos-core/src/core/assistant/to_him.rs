// ============================================================================
// File: talkos-core/src/core/assistant/to_him.rs
// Module: Said to Paco Himself (orders with nobody named)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads orders with nobody named: "be tiny", "go sit at the bottom", "shrink
// a bit". What someone tells to be or to sit is the one they talk to, so it is
// about Paco's own window.
//
//   - How: such a sentence is turned into one that the rest of the assistant
//     knows, like "make this window smaller".
//   - How it fits in: place.rs asks `reword`, and everyday.rs asks
//     `all_dark_or_light`.
//   - Every word has to be known here. With one left over, the sentence is
//     about something else.
// ============================================================================

/// Words that change nothing about what is meant.
const AROUND: &[&str] = &[
    "a", "and", "really", "very", "super", "so", "nice", "little", "bit", "lot", "way", "much",
    "more", "please", "now", "again", "for", "me", "as", "you", "can", "the", "to", "at", "on",
    "in", "of", "over", "onto", "against", "side", "edge", "part", "half", "screen", "there", "up",
    "just", "like", "real", "extra", "all",
];
/// Words that tell someone to be some way.
const BE: &[&str] = &["be", "become", "get", "turn", "grow", "stay"];
const BIG: &[&str] = &[
    "big", "bigger", "huge", "giant", "gigantic", "enormous", "massive", "large", "larger", "tall",
    "taller", "wide", "wider",
];
const SMALL: &[&str] = &[
    "small", "smaller", "tiny", "tinier", "mini", "slim", "slimmer", "thin", "thinner", "narrow",
    "narrower", "compact", "short", "shorter",
];
/// What only somebody or something with a place of its own does. "Go" and
/// "move" by themselves say too little: a page goes down too.
const SITS: &[&str] = &[
    "sit", "stand", "hug", "hang", "stay", "stick", "park", "lean", "cling", "live", "rest",
    "camp", "snuggle",
];
/// Words that only lead up to it, as in "go and sit".
const GOES: &[&str] = &[
    "go", "come", "hop", "jump", "slide", "scoot", "crawl", "and", "move",
];

/// Returns the same wish as a sentence that place.rs knows, or None when it
/// isn't about his window.
pub(super) fn reword(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let (first, rest) = words.split_first()?;
    if words.len() > 10 {
        return None;
    }
    let only =
        |rest: &[&str], also: &[&str]| rest.iter().all(|w| AROUND.contains(w) || also.contains(w));
    let any = |all: &[&str]| rest.iter().any(|w| all.contains(w));
    // "You're too big" is a wish for the other way.
    let too = [
        "you're too ",
        "you are too ",
        "youre too ",
        "ya too ",
        "u r too ",
        "ur too ",
    ]
    .iter()
    .find_map(|start| low.strip_prefix(start));
    if let Some(first) = too.and_then(|rest| rest.split_whitespace().next()) {
        let first = first.trim_matches(|c: char| !c.is_alphanumeric());
        return match (BIG.contains(&first), SMALL.contains(&first)) {
            (true, _) => Some("make this window smaller"),
            (_, true) => Some("make this window bigger"),
            _ => None,
        };
    }
    if ["shrink", "shorten"].contains(first) && !rest.is_empty() && only(rest, &["yourself"]) {
        return Some("make this window smaller");
    }
    if BE.contains(first) {
        if any(BIG) && only(rest, BIG) {
            return Some("make this window bigger");
        }
        if any(SMALL) && only(rest, SMALL) {
            return Some("make this window smaller");
        }
    }
    // "Go and sit at the bottom": what comes before only leads up to it.
    let at = words.iter().position(|w| !GOES.contains(w))?;
    if !SITS.contains(&words[at]) {
        return None;
    }
    let mut sides = words[at + 1..].iter().filter_map(|w| match *w {
        "top" => Some("snap to the top"),
        "bottom" => Some("snap to the bottom"),
        "left" => Some("snap to the left"),
        "right" => Some("snap to the right"),
        "middle" | "center" | "centre" => Some("snap to the middle"),
        _ => None,
    });
    let side = sides.next()?;
    const SIDES: &[&str] = &[
        "top", "bottom", "left", "right", "middle", "center", "centre",
    ];
    // A corner has two of them, and "stay on top" is no place.
    let on_top = words[at + 1..].starts_with(&["on", "top"]);
    (sides.next().is_none() && !on_top && only(&words[at + 1..], SIDES)).then_some(side)
}

/// Reads "go dark" and "make it all light again" as a wish for everything
/// there is, and returns "dark mode" or "light mode". None for anything else.
///
/// "Make it dark" is not taken here, because "it" can be one app.
pub(super) fn all_dark_or_light(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    const REST: &[&str] = &[
        "make",
        "it",
        "all",
        "everything",
        "go",
        "get",
        "turn",
        "again",
        "completely",
        "the",
        "whole",
        "thing",
        "back",
        "to",
        "totally",
        "please",
        "now",
        "full",
        "stuff",
        "switch",
        "everywhere",
        "a",
        "bit",
    ];
    let all = words
        .iter()
        .any(|w| ["all", "everything", "whole", "everywhere"].contains(w));
    if !(all || words.first() == Some(&"go")) || words.len() > 9 {
        return None;
    }
    let left: Vec<&str> = words.into_iter().filter(|w| !REST.contains(w)).collect();
    match left[..] {
        ["dark"] => Some("dark mode"),
        ["light"] => Some("light mode"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Orders to be or to sit somewhere are about his window, and similar ones
    /// about pages, files or other things are not. Going dark or light is only
    /// taken when everything is meant.
    #[test]
    fn who_is_told_to_be_or_to_sit_is_the_one_they_talk_to() {
        for (text, want) in [
            ("be tiny", Some("make this window smaller")),
            ("Be HUGE", Some("make this window bigger")),
            ("get a little smaller", Some("make this window smaller")),
            ("shrink a bit", Some("make this window smaller")),
            ("go sit at the bottom", Some("snap to the bottom")),
            ("hug the left side", Some("snap to the left")),
            ("stand on the right", Some("snap to the right")),
            ("You're too big, buddy", Some("make this window smaller")),
            ("you are too slow", None),
            ("stay on top", None),
            ("go to the bottom", None),
            ("move down", None),
            ("get big files", None),
            ("shrink", None),
            ("stay quiet", None),
            ("live at the left bank", None),
            ("turn left at the corner", None),
        ] {
            assert_eq!(reword(text), want, "{text}");
        }
        for (text, want) in [
            ("go dark", Some("dark mode")),
            ("make it all light again", Some("light mode")),
            ("turn everything dark", Some("dark mode")),
            ("make it dark", None),
            ("turn on the light", None),
            ("go to the dark photo", None),
        ] {
            assert_eq!(all_dark_or_light(text), want, "{text}");
        }
    }
}

// END OF FILE
