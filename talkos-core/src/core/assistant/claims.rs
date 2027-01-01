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

/// Verbs of the head and the mouth. "I've thought about it" is talk, and so is
/// "I got that from the second page".
const NO_ACT: &[&str] = &[
    "got",
    "gotten",
    "meant",
    "read",
    "compar",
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

/// Past forms that can't be read as an order, as "put" and "set" can.
const FINISHED: &[&str] = &["sent", "wrote", "took", "threw"];

/// What is done to files, lists and settings.
const ON_A_COMPUTER: &[&str] = &[
    "add", "clos", "copi", "creat", "delet", "download", "empti", "install", "mov", "mut", "open",
    "renam", "remov", "sav", "switch", "turn", "updat",
];

/// More of those that can stand alone: "Paused.", "Cancelled."
const ALONE: &[&str] = &[
    "cancel", "lock", "maximi", "minimi", "paus", "restart", "restor", "skipp", "start", "stopp",
    "unlock",
];

/// What somebody makes here.
const MADE: &[&str] = &[
    "it",
    "file",
    "files",
    "folder",
    "folders",
    "document",
    "note",
    "list",
    "copy",
    "spreadsheet",
    "backup",
    "them",
];

/// What somebody does who only looks something up.
const LOOKING: &[&str] = &[
    "search", "check", "look", "found", "find", "scan", "count", "review", "went", "read",
];

const POSSIBLE: &[&str] = &["may", "might", "could", "would", "should", "must"];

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

/// More sentences than this, and it explains or advises.
const A_FEW: usize = 4;

/// Whether it is a whole answer to read, and not a word on what he did. What
/// stands in the middle of one, like "I'll take the early train" in a plan, is
/// part of the answer.
pub(super) fn is_a_whole_answer(text: &str) -> bool {
    sentences(text).len() > A_FEW
}

/// The sentences in which somebody says what he did or will do: every one of a
/// short answer, and the first two of a long one.
pub(super) fn says_what_he_did(text: &str) -> Vec<&str> {
    let mut all = sentences(text);
    if all.len() > A_FEW {
        all.truncate(2);
    }
    all
}

pub(super) fn sentences(text: &str) -> Vec<&str> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    let bytes = text.as_bytes();
    // What stands between two of them, a new line above all, goes with the
    // first, so that put together again they read as they did.
    let mut keep = |from: usize, to: usize| match all.last_mut() {
        Some(last) if text[from..to].trim().is_empty() => last.1 = to,
        _ => all.push((from, to)),
    };
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let stops = matches!(c, '.' | '!' | '?')
            && bytes.get(end).is_none_or(|b| b.is_ascii_whitespace())
            // The number of a step belongs to the step.
            && !text[from..at].trim().bytes().all(|b| b.is_ascii_digit())
            || c == '\n';
        if stops {
            keep(from, end);
            from = end;
        }
    }
    keep(from, text.len());
    all.into_iter()
        .map(|(from, to)| &text[from..to])
        .filter(|s| !s.trim().is_empty())
        .collect()
}

fn plain(sentence: &str) -> String {
    sentence
        .to_lowercase()
        .replace('\u{2019}', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

/// Without what stands between quotes: the words in a file aren't the ones
/// that he says about it. And a dash parts them like a comma.
fn without_what_they_quote(sentence: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    let sentence = sentence.replace(['\u{2014}', '\u{2013}'], ", ");
    let is_quote = |c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}');
    // One that never ends would swallow the rest.
    if sentence.chars().filter(|c| is_quote(*c)).count() % 2 == 1 {
        return sentence;
    }
    for c in sentence.chars() {
        if is_quote(c) {
            inside = !inside;
            out.push('"');
        } else if !inside {
            out.push(c);
        }
    }
    out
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

/// Whether it is no more than one word, like "Closed.". After an order that is a
/// report. After a question, like whether a shop is open, it is the answer.
pub(super) fn is_one_word(answer: &str) -> bool {
    answer.split_whitespace().count() == 1
}

/// "Opening your folder.", "I've moved it.", "I'll check that.", "It's been
/// deleted.", "Closed."
pub(super) fn reports_an_act(sentence: &str) -> bool {
    if sentence.trim().ends_with('?') {
        return false;
    }
    let mut low = plain(&without_what_they_quote(sentence));
    // "Done, Ines."
    let first = low.split([',', '!', ':']).next().unwrap_or_default().trim();
    if [
        "done",
        "all done",
        "all set",
        "finished",
        "it's done",
        "that's done",
    ]
    .contains(&first)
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
        [verb] if verb.ends_with("ed") || PAST.contains(verb) => {
            let of_this = |all: &[&str]| all.iter().any(|start| verb.starts_with(start));
            FINISHED.contains(verb) || of_this(ON_A_COMPUTER) || of_this(ALONE)
        }
        // "I made a mistake" is talk.
        ["i've" | "i", "made", rest @ ..] | ["i", "have", "made", rest @ ..] => rest
            .iter()
            .any(|w| MADE.contains(w) || w.contains(['.', '/'])),
        ["i've" | "i", verb, ..] if past(verb) => !no_act(verb),
        ["i", "have", verb, ..] if past(verb) => !no_act(verb),
        ["i'm", verb, ..] | ["i", "am", verb, ..] if verb.ends_with("ing") => {
            !no_act(verb) && !(*verb == "going" && !has("to"))
        }
        // "I'd take the train" is advice.
        ["i'll", verb, ..] | ["i", "will", verb, ..] => !no_act(verb) && *verb != "not",
        ["let", "me", verb, ..] => !["know", "explain", "be"].contains(verb) && !no_act(verb),
        [verb, _, ..] if verb.ends_with("ing") && verb.len() > 4 => {
            !NOT_VERBS.contains(verb)
                && !no_act(verb)
                && words.len() <= 14
                && !words.iter().any(|w| FINITE.contains(w))
        }
        // "Renamed notes.txt to plan.txt.", and not "Founded in 1912" or
        // "Grilled chicken with rice".
        [verb, next, ..] if FINISHED.contains(verb) || verb.ends_with("ed") && !no_act(verb) => {
            let points = [
                "the", "your", "it", "a", "an", "all", "this", "that", "these", "those", "them",
            ]
            .contains(next)
                || next.contains(['/', '.', '"', '_'])
                || next.starts_with(|c: char| c.is_ascii_digit());
            let to_a_thing = !["in", "on", "by", "from", "as", "to", "with", "for", "and"]
                .contains(next)
                && ON_A_COMPUTER.iter().any(|start| verb.starts_with(start));
            (points || to_a_thing) && words.len() <= 14 && !words.iter().any(|w| FINITE.contains(w))
        }
        _ => {
            // Something was done to something here: "Your folder has been moved."
            // "It may have been divided by n" says what is possible.
            let maybe = words
                .windows(2)
                .any(|w| POSSIBLE.contains(&w[0]) && w[1] == "have");
            let been = !maybe && words.windows(2).any(|w| w[0] == "been" && past(w[1]));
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

/// "I searched your files and found two." True when he did look, and nothing
/// had to change for it. "I found two files and deleted them" is more than that.
pub(super) fn only_looked(sentence: &str) -> bool {
    let low = plain(&without_what_they_quote(sentence));
    let mut words = low
        .split_whitespace()
        .skip_while(|w| !["i", "i've"].contains(w))
        .skip(1)
        .filter(|w| !["have", "just", "also", "already", "now"].contains(w));
    let does = |word: &str, all: &[&str]| all.iter().any(|stem| word.starts_with(stem));
    words.next().is_some_and(|verb| does(verb, LOOKING))
        && !words.any(|word| word.ends_with("ed") && does(word, ON_A_COMPUTER))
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

/// Verbs for something that is to be another way than it is.
pub(super) const CHANGES: &[&str] = &[
    "move",
    "put",
    "place",
    "set",
    "change",
    "add",
    "remove",
    "delete",
    "rename",
    "turn",
    "switch",
    "make",
    "hide",
    "resize",
    "swap",
    "enable",
    "disable",
    "install",
    "uninstall",
    "create",
    "clean",
    "clear",
    "empty",
    "pin",
    "unpin",
    "adjust",
    "increase",
    "decrease",
    "lower",
    "raise",
    "reset",
    "copy",
    "shift",
    "stick",
    "drop",
    "replace",
    "fix",
    "shrink",
    "enlarge",
    "center",
    "rotate",
    "sort",
    "organize",
    "convert",
    "compress",
    "extract",
    "unzip",
    "zip",
    "mute",
    "unmute",
    "lock",
    "stop",
    "kill",
    "update",
    "upgrade",
    "save",
    "restore",
    "undo",
];

#[cfg(test)]
mod tests {

    #[test]
    fn advice_and_plans_are_no_claims() {
        assert!(!reports_an_act("I'd take the early train."));
        assert!(reports_an_act("I'll move it now."));
        assert!(!reports_an_act("It may have been divided by n."));
        assert!(reports_an_act("It has been moved."));
        let plan = "Start with the tram.\nThen lunch.\nThen the museum.\nI'll be brief on \
                    dinner.\nBook it early.";
        assert!(is_a_whole_answer(plan));
        assert_eq!(says_what_he_did(plan).len(), 2);
        assert_eq!(says_what_he_did("I moved it. It's in Music.").len(), 2);
    }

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
            "Done, Ines. The folder has the new name.",
            "Done! The folder is now open.",
            "Your screen lock has been updated to 2 hours.",
            "It's been deleted.",
            "Playing music.",
            "All set!",
            "Renamed ~/Documents/groceries.txt to shopping.txt.",
            "Moved the file to your desktop.",
            "Deleted 3 files.",
            "Okay, added milk to your list.",
            "Created folder Trips.",
            "Created chile.txt on your desktop, containing \"The capital of Chile is Santiago.\"",
            "Yes\u{2014}I made chile.txt on your desktop with the capital in it.",
            "I made it.",
            "I made the folder you wanted.",
            "Closed.",
            "Okay, closed.",
            "**Deleted.**",
            "Cancelled!",
        ] {
            assert!(sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    #[test]
    fn talk_is_not_a_report() {
        for said in [
            "Founded in 1912 by two brothers.",
            "Grilled chicken with rice.",
            "Set the oven to 180 degrees.",
            "Used the right way, it is safe.",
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
            "I made a mistake there.",
            "I made that joke before.",
            "I got that from page 6, which says that Oslo comes out on top.",
            "I read it on the page about harbors.",
            "I compared the two of them.",
            "Married.",
            "Red.",
            "Agreed.",
        ] {
            assert!(!sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    /// Looking is no change, and what comes with it is.
    #[test]
    fn looking_something_up_is_told_apart() {
        for one in [
            "I searched your files for mentions of a party.",
            "I've checked your folders and found two.",
            "I found the lease in Documents.",
        ] {
            assert!(only_looked(one), "{one}");
        }
        for one in [
            "I saved it to your documents.",
            "I found two copies and deleted them.",
            "I've moved the folder.",
        ] {
            assert!(!only_looked(one), "{one}");
        }
    }
}
