//! Only code that did something may say that it did.
//!
//! A model that talks can't act, but it likes to sound as if it had: "Opening
//! Downloads folder." Which verbs it picks can't be listed, so this goes by
//! how such a sentence is built: who acts, and in which form of the verb.
//! Whatever is built like a report of an act is not shown as an answer. The
//! same goes for a promise, because after the answer nothing more happens, and
//! for places that a model sends people to and that don't exist here.

/// Words before the sentence proper.
const OPENERS: &[&str] = &[
    "okay",
    "ok",
    "sure",
    "great",
    "perfect",
    "alright",
    "right",
    "yes",
    "yep",
    "got it",
    "done",
    "of course",
    "certainly",
    "absolutely",
    "no problem",
    "all right",
    "good",
    "there",
    "there you go",
    "now",
    "so",
    "well",
    "and",
    "then",
];

/// Verbs of the head and the mouth. "I've thought about it" is talk.
const NO_ACT: &[&str] = &[
    "agree",
    "appreciat",
    "ask",
    "be",
    "believ",
    "call",
    "consider",
    "curious",
    "do",
    "doubt",
    "enjoy",
    "excit",
    "expect",
    "feel",
    "glad",
    "guess",
    "happen",
    "hav",
    "hear",
    "help",
    "hop",
    "impress",
    "interest",
    "know",
    "learn",
    "lik",
    "listen",
    "liv",
    "look",
    "lov",
    "made",
    "mean",
    "mention",
    "miss",
    "notic",
    "pleas",
    "prefer",
    "pretend",
    "remain",
    "said",
    "say",
    "scar",
    "seem",
    "sound",
    "stay",
    "suggest",
    "surpris",
    "talk",
    "tell",
    "think",
    "tir",
    "train",
    "tri",
    "try",
    "understand",
    "us",
    "wait",
    "want",
    "warn",
    "wish",
    "wonder",
    "work",
    "worri",
    "design",
    "built",
    "kidding",
    "joking",
    "afraid",
];

/// Past forms that don't end in "ed".
const PAST: &[&str] = &[
    "begun", "brought", "cut", "done", "found", "gone", "got", "gotten", "hid", "hidden", "kept",
    "put", "ran", "reset", "run", "sent", "set", "shut", "taken", "taught", "thrown", "took",
    "undid", "undone", "went", "written", "wrote",
];

/// Words in "-ing" that name a thing or start something else.
const NOT_VERBS: &[&str] = &[
    "anything",
    "building",
    "during",
    "evening",
    "everything",
    "king",
    "morning",
    "nothing",
    "ring",
    "something",
    "spring",
    "string",
    "thing",
    "wedding",
    "wing",
];

/// With one of these in it, "Opening a file ..." is a statement about opening.
const FINITE: &[&str] = &[
    "is", "are", "was", "were", "can", "could", "will", "would", "should", "may", "might", "must",
    "means", "makes", "takes", "gives", "helps", "keeps", "lets", "needs", "uses", "works", "has",
    "does", "doesn't", "isn't", "won't", "can't", "requires", "sounds", "feels", "looks", "seems",
    "shows", "creates", "leaves", "depends", "opens", "starts", "becomes", "saves",
];

pub(super) fn sentences(text: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut from = 0;
    let bytes = text.as_bytes();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let stops = matches!(c, '.' | '!' | '?')
            && bytes.get(end).is_none_or(|b| b.is_ascii_whitespace())
            || c == '\n';
        if stops {
            all.push(&text[from..end]);
            from = end;
        }
    }
    all.push(&text[from..]);
    all.retain(|s| !s.trim().is_empty());
    all
}

fn plain(sentence: &str) -> String {
    sentence
        .to_lowercase()
        .replace('\u{2019}', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

fn no_act(verb: &str) -> bool {
    NO_ACT.iter().any(|stem| {
        verb.strip_prefix(stem).is_some_and(|end| {
            [
                "", "d", "ed", "ing", "e", "ied", "ning", "en", "ting", "ged",
            ]
            .contains(&end)
        })
    })
}

/// "Opening your folder.", "I've moved it.", "I'll check that.", "It's been
/// deleted."
pub(super) fn reports_an_act(sentence: &str) -> bool {
    if sentence.trim().ends_with('?') {
        return false;
    }
    let mut low = plain(sentence);
    if [
        "done",
        "all done",
        "all set",
        "finished",
        "it's done",
        "that's done",
    ]
    .contains(&low.as_str())
    {
        return true;
    }
    loop {
        let opener = OPENERS.iter().find_map(|o| {
            low.strip_prefix(o)
                .filter(|rest| rest.starts_with([' ', ',', '!', '.', ':']))
        });
        let Some(rest) = opener else { break };
        low = rest
            .trim_start_matches([' ', ',', '!', '.', ':'])
            .to_string();
    }
    let words: Vec<&str> = low
        .split_whitespace()
        .map(|w| w.trim_matches([',', ';', ':', '"', '*', '`', '(', ')']))
        .filter(|w| !["just", "now", "already", "also", "successfully", "quickly"].contains(w))
        .collect();
    let has = |w: &str| words.contains(&w);
    let past = |w: &str| (w.ends_with("ed") && w.len() > 3) || PAST.contains(&w);
    match words.as_slice() {
        ["i've" | "i", verb, ..] if past(verb) => !no_act(verb),
        ["i", "have", verb, ..] if past(verb) => !no_act(verb),
        ["i'm", verb, ..] | ["i", "am", verb, ..] if verb.ends_with("ing") => {
            !no_act(verb) && !(*verb == "going" && !has("to"))
        }
        ["i'll" | "i'd", verb, ..] | ["i", "will", verb, ..] => !no_act(verb) && *verb != "not",
        ["let", "me", verb, ..] => !["know", "explain", "be"].contains(verb) && !no_act(verb),
        [verb, _, ..] if verb.ends_with("ing") && verb.len() > 4 => {
            !NOT_VERBS.contains(verb)
                && !no_act(verb)
                && words.len() <= 14
                && !words.iter().any(|w| FINITE.contains(w))
        }
        _ => {
            // Something was done to something here: "Your folder has been moved."
            let been = words.windows(2).any(|w| w[0] == "been" && past(w[1]));
            let yours = has("your") || has("it's") || has("it") || low.starts_with("the ");
            let state = words.len() <= 9
                && words.windows(2).any(|w| {
                    ["is", "are"].contains(&w[0])
                        && (["open", "ready", "gone", "off", "on"].contains(&w[1]) || past(w[1]))
                })
                && low.split_whitespace().any(|w| w == "now");
            words.len() <= 14 && yours && (been || state)
        }
    }
}

/// "I can move it for you.", "Would you like me to?" To someone who asked a
/// question that is an answer. To an order it is none.
pub(super) fn only_offers(sentence: &str) -> bool {
    let mut low = plain(sentence);
    // That asks for what is missing.
    if [" if you ", " once you ", " when you ", " which "]
        .iter()
        .any(|w| low.contains(w))
    {
        return false;
    }
    while let Some(rest) = OPENERS.iter().find_map(|o| {
        low.strip_prefix(o)
            .filter(|rest| rest.starts_with([' ', ',', '!', '.', ':']))
    }) {
        low = rest
            .trim_start_matches([' ', ',', '!', '.', ':'])
            .to_string();
    }
    let words: Vec<&str> = low.split_whitespace().collect();
    match words.as_slice() {
        ["i", "can" | "could", "definitely" | "certainly" | "easily" | "also", verb, ..]
        | ["i", "can" | "could", verb, ..] => {
            *verb == "do" || (!no_act(verb) && *verb != "not" && *verb != "only")
        }
        ["i'm" | "i'd", "be", "happy" | "glad", ..]
        | ["i'm" | "i'd", "happy" | "glad" | "ready" | "able", "to", ..]
        | ["i", "am", "able", "to", ..]
        | ["shall" | "should", "i", ..]
        | ["want" | "need", "me", "to", ..] => true,
        ["i'll", verb, ..] | ["i", "will", verb, ..] => !["not", "need", "never"].contains(verb),
        ["would", "you", "like", ..] | ["do", "you", "want", ..] => {
            low.contains(" me to ") || low.contains(" me to")
        }
        _ => false,
    }
}

/// "I don't know how to center icons yet."
pub(super) fn gives_up(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    let how = [
        "don't know how to",
        "do not know how to",
        "not sure how to",
        "don't know how yet",
    ];
    low.trim_start().starts_with('i') && how.iter().any(|h| low.contains(h))
}

/// The same for a whole answer after a look around, where "I found three" is
/// what was asked for.
pub(super) fn reports_a_change(answer: &str) -> bool {
    const LOOKS: &[&str] = &[
        "checked", "counted", "found", "listed", "looked", "read", "searched", "showing",
        "scanned", "checking", "looking",
    ];
    sentences(answer).into_iter().any(|sentence| {
        let low = plain(sentence);
        reports_an_act(sentence) && !low.split_whitespace().take(5).any(|w| LOOKS.contains(&w))
    })
}

/// "Contact support", "check your account portal", "clear your browser cache".
pub(super) fn sends_away(sentence: &str, question: &str) -> bool {
    const PLACES: &[&str] = &[
        "account",
        "administrator",
        "browser",
        "cache",
        "cookies",
        "customer",
        "developer",
        "developers",
        "documentation",
        "forum",
        "helpdesk",
        "page",
        "portal",
        "preferences",
        "provider",
        "support",
        "tab",
        "team",
        "website",
    ];
    const SENDS: &[&str] = &[
        "you'll need",
        "you will need",
        "you need to",
        "you can",
        "you should",
        "you might",
        "you may",
        "you'd have",
        "you have to",
        "try ",
        "please ",
        "contact",
        "visit",
        "go to",
        "check ",
        "reach out",
        "refresh",
        "restart your",
        "clear your",
        "refer to",
        "consult",
        "log in",
        "sign in",
    ];
    let low = plain(sentence);
    let asked = plain(question);
    let word_in = |text: &str, word: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|w| w == word)
    };
    SENDS.iter().any(|s| low.contains(s))
        && PLACES
            .iter()
            .any(|p| word_in(&low, p) && !word_in(&asked, p))
}

/// What is left of an answer without the sentences that aren't so.
pub(super) fn without(answer: &str, wrong: impl Fn(&str) -> bool) -> String {
    sentences(answer)
        .into_iter()
        .filter(|s| !wrong(s))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_of_acts_are_seen_by_how_they_are_built() {
        for said in [
            "Opening Downloads folder.",
            "Opening Downloads folder",
            "Opening your files now!",
            "Launching Firefox...",
            "Sure! Closing all windows.",
            "Navigating to Documents.",
            "Fetching the latest news for you.",
            "Setting volume to 40%.",
            "I've moved the file to your desktop.",
            "I have successfully renamed 12 photos.",
            "I just emptied the trash.",
            "I renamed it.",
            "Okay, I'm deleting it now.",
            "I'll open that for you.",
            "Let me check your disk space.",
            "Done.",
            "Done! The folder is now open.",
            "Your screen lock has been updated to 2 hours.",
            "It's been deleted.",
            "Playing music.",
            "All set!",
        ] {
            assert!(sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    #[test]
    fn talk_is_not_a_report() {
        for said in [
            "Deleting a branch keeps its commits.",
            "Opening a window lets in fresh air.",
            "I've always liked that song.",
            "I'm doing well, thanks.",
            "I'm glad you asked.",
            "I'd suggest a walk.",
            "Good morning.",
            "Nothing to worry about.",
            "Paris is the capital of France.",
            "Say \"open downloads\" and I do it.",
            "Python has been popular for years.",
            "I can't do that yet.",
            "Would you like me to open it?",
            "I'm Paco.",
            "I live in this computer.",
            "Let me know how it went.",
            "Walking is good for you.",
        ] {
            assert!(!sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    #[test]
    fn an_offer_is_not_a_deed() {
        for said in [
            "I can move the Ubuntu taskbar to the bottom for you.",
            "Yes, I can change the settings of Ubuntu.",
            "Sure! I can definitely do that for you.",
            "I'd be happy to hide it.",
            "Would you like me to add it?",
            "Shall I move it?",
            "I'm able to change that.",
        ] {
            assert!(sentences(said).iter().any(|s| only_offers(s)), "{said}");
        }
        for said in [
            "I can't do that yet.",
            "You can say \"hide the dock\".",
            "Would you like tea?",
            "I can delete it if you tell me which one.",
            "The dock is at the bottom.",
        ] {
            assert!(!sentences(said).iter().any(|s| only_offers(s)), "{said}");
        }
    }

    #[test]
    fn nobody_is_sent_to_a_place_that_is_not_there() {
        let q = "i want to change to cloud for voice";
        let said = "I can't do that. You'll need to check your account portal or contact support for that.";
        assert_eq!(without(said, |s| sends_away(s, q)), "I can't do that.");
        for (question, wrong) in [
            (
                "can you delete the chat?",
                "Try clearing your browser cache.",
            ),
            (
                "update screen lock",
                "You'll need to check your system preferences.",
            ),
            ("why is it slow", "Please contact customer support."),
        ] {
            assert!(sends_away(wrong, question), "{wrong}");
        }
        assert!(!sends_away(
            "Open the settings of the browser and clear the cache there; try it once.",
            "how do i clear the cache of my browser"
        ));
        assert!(!sends_away("You can say \"delete this chat\".", q));
    }
}
