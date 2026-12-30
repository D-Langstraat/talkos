// ============================================================================
// File: talkos-core/src/core/assistant/yes_or_no.rs
// Module: Yes or No (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what an answer to an open question means.
//
//   - A no is read first, wherever it stands: "no, don't ask again" has the
//     words of a yes in it, and it isn't one.
//   - What isn't clearly a yes is asked again, and nothing happens on it.
//   - Two readers: `confirmation` is the strict one, for short whole answers.
//     `heard` also takes the words of the question and tells an unclear
//     answer from one about something else.
//   - Limit: the word lists are English, with a few yes and no words from
//     other languages.
// ============================================================================

use super::commands;
use super::engine::{pick, Assistant, Pending, Session};
use super::understand::understand;

/// An answer, while a question that takes a yes or a no is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Heard {
    Yes,
    /// Yes, and don't ask again.
    Always,
    No,
    /// It is about the question, and it could mean either.
    Unclear,
    /// Something else altogether.
    Other,
}

/// Words that make an answer a no. They stand here without an apostrophe,
/// because `words` takes it out.
const NO: &[&str] = &[
    "no", "nope", "nah", "nay", "nein", "not", "never", "neither", "none", "nothing", "dont",
    "doesnt", "didnt", "wont", "wouldnt", "cant", "cannot", "couldnt", "shouldnt", "isnt", "arent",
    "wasnt", "aint", "mustnt", "rather", "stop", "wait", "cancel", "abort", "skip", "negative",
    "hold", "hang", "wrong", "refuse",
];

/// "Leave it", "keep them all": the thing stays as it is.
const STAYS: &[&str] = &["leave", "keep", "drop", "forget", "let", "undo"];

/// Words that are a yes by themselves.
const YES: &[&str] = &[
    "yes",
    "y",
    "yeah",
    "yep",
    "yup",
    "ya",
    "yea",
    "aye",
    "sure",
    "ok",
    "okay",
    "si",
    "confirm",
    "confirmed",
    "absolutely",
    "definitely",
    "certainly",
    "correct",
    "alright",
    "agreed",
    "proceed",
];

/// Said while someone makes up their mind.
const HEDGES: &[&str] = &[
    "maybe", "perhaps", "possibly", "probably", "guess", "suppose", "think", "whatever", "hm",
    "hmm", "hmmm", "um", "uh", "eh", "er", "moment", "minute", "second", "bit", "but", "except",
    "only", "if", "unless", "later", "tomorrow", "soon", "first",
];

/// What people put around a yes: "yes run it", "ok go ahead then".
const AROUND: &[&str] = &[
    "it", "that", "this", "them", "do", "run", "go", "ahead", "for", "try", "now", "then", "the",
    "command", "i", "im", "sounds", "good", "great", "fine", "right", "thats", "all", "paco", "by",
    "me", "of", "course", "please", "thanks", "thank", "you", "and", "just",
];

/// The whole of an answer that is a yes without a word like it.
const WHOLE: &[&str] = &[
    "do",
    "do it",
    "do that",
    "go",
    "go ahead",
    "go for it",
    "go on",
    "sounds good",
    "run it",
    "try it",
    "of course",
    "fine",
    "fine by me",
    "thats fine",
    "all right",
    "all right then",
    "right",
    "thats right",
    "be my guest",
    "good",
    "please",
    "please do",
    "that is right",
    "yes that is right",
];

/// How a question starts, which is no answer to one.
const ASKS: &[&str] = &[
    "what", "why", "how", "who", "where", "when", "which", "is", "are", "does", "do", "did",
    "will", "would", "can", "could", "should", "am",
];

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// The words of an answer, with the ways of writing one word made one.
///
/// Everything is lower case, without apostrophes and signs.
pub(super) fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '\u{2019}'], "")
        .replace("n0", "no")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|word| {
            // "Nooo", "yesss"
            let mut short = word.to_string();
            short.dedup_ends();
            short
        })
        .collect()
}

/// Adds `dedup_ends` to String. A trait of our own is how Rust lets us add a
/// method to a type from the standard library.
trait DedupEnds {
    /// Shortens a word with a drawn-out end, in place.
    fn dedup_ends(&mut self);
}

impl DedupEnds for String {
    /// Takes the drawn-out end off a word that is a yes or a no then.
    fn dedup_ends(&mut self) {
        let Some(last) = self.chars().last() else {
            return;
        };
        let base = self.trim_end_matches(last);
        // Fewer than two of the same letter at the end: nothing is drawn out.
        if self.len() - base.len() < last.len_utf8() * 2 {
            return;
        }
        let once = format!("{base}{last}");
        if ["no", "yes", "nope", "stop", "wait"].contains(&once.as_str()) {
            *self = once;
        }
    }
}

/// Takes phrases out that only sound like a no, such as "no problem".
///
/// Returns the words that are left, and whether one of the phrases asked not
/// to be asked again.
fn without_kind_words(all: &[String]) -> (Vec<&str>, bool) {
    // The phrase, whether it means "don't ask again", and how many words have
    // to stand before it. "Why not" alone can be a question, "sure, why not"
    // is a yes.
    const KIND: &[(&[&str], bool, usize)] = &[
        (&["dont", "ask", "me", "again"], true, 0),
        (&["dont", "ask", "again"], true, 0),
        (&["dont", "ask", "me", "that", "again"], true, 0),
        (&["dont", "ask", "me", "anymore"], true, 0),
        (&["never", "ask", "me", "again"], true, 0),
        (&["never", "ask", "again"], true, 0),
        (&["no", "need", "to", "ask"], true, 0),
        (&["no", "problem"], false, 0),
        (&["no", "worries"], false, 0),
        (&["why", "not"], false, 1),
    ];
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let (mut left, mut asked_not_to) = (Vec::new(), false);
    let mut at = 0;
    while at < all.len() {
        let kind = KIND
            .iter()
            .find(|(words, _, before)| at >= *before && all[at..].starts_with(words));
        match kind {
            Some((words, not_again, _)) => {
                asked_not_to |= *not_again;
                at += words.len();
            }
            None => {
                left.push(all[at]);
                at += 1;
            }
        }
    }
    (left, asked_not_to)
}

// ============================================================================
// Public API
// ============================================================================

/// Returns whether there is a no in `text`, anywhere. "Leave it", "bad idea"
/// and "changed my mind" count as one.
pub fn has_a_no(text: &str) -> bool {
    let all = words(text);
    let (left, _) = without_kind_words(&all);
    let stays = left.iter().enumerate().any(|(at, word)| {
        let about_it = ["it", "that", "this", "them", "these", "those", "things"];
        STAYS.contains(word) && left.get(at + 1).is_some_and(|w| about_it.contains(w))
            || *word == "bad" && left.get(at + 1) == Some(&"idea")
            || *word == "changed" && left.get(at + 1..at + 3) == Some(&["my", "mind"])
    });
    stays || left.iter().any(|w| NO.contains(w))
}

/// Returns whether `text` calls the whole thing off: "cancel", "never mind".
/// That is not the other choice, but none at all. A plain "no" gives false.
pub(super) fn calls_it_off(text: &str) -> bool {
    let all = words(text);
    has_a_no(text)
        && !all
            .iter()
            .all(|w| ["no", "nope", "nah", "n"].contains(&w.as_str()))
}

/// Reads an answer to a question that takes a yes or a no.
///
/// `question` is what was asked. Its own words can stand in the answer:
/// "Restart the computer?" "Yes, restart."
pub(super) fn heard(text: &str, question: &str) -> Heard {
    let all = words(text);
    let asks = text.trim_end().ends_with('?') || starts_a_question(&all);
    if asks && all.last().is_none_or(|w| w != "not") {
        // "What if I don't?" is a question. "Yes?" isn't an answer.
        return match all.len() <= 2 {
            true if has_a_no(text) => Heard::No,
            true => Heard::Unclear,
            false => Heard::Other,
        };
    }
    if has_a_no(text) || confirmation(text) == Some(Confirmation::No) {
        return Heard::No;
    }
    let (left, asked_not_to) = without_kind_words(&all);
    let kind_only = left.is_empty() && !all.is_empty();
    if kind_only {
        // "Don't ask again" could be about this one, or about asking.
        return match asked_not_to {
            true => Heard::Unclear,
            false => Heard::Yes,
        };
    }
    // Words from the question don't spoil a yes, unless they are words of
    // doubt.
    let question = words(question);
    let whole = left.join(" ");
    let said_yes = left.iter().any(|w| YES.contains(w));
    let clear = left.iter().all(|w| {
        let hedge = HEDGES.contains(w);
        YES.contains(w) || AROUND.contains(w) || !hedge && question.iter().any(|q| q == w)
    });
    let always = asked_not_to || left.contains(&"always");
    // A yes in one of three ways: a whole phrase like "go ahead", a yes word
    // with nothing strange beside it, or "always" with nothing but yes words.
    if WHOLE.contains(&whole.as_str())
        || said_yes && clear
        || always
            && left
                .iter()
                .all(|w| YES.contains(w) || *w == "always" || *w == "allow")
    {
        return match always {
            true => Heard::Always,
            false => Heard::Yes,
        };
    }
    let about = said_yes || left.iter().any(|w| HEDGES.contains(w));
    match about && left.len() <= 8 {
        true => Heard::Unclear,
        false => Heard::Other,
    }
}

/// Returns what stands behind the yes or the no, for "no, open firefox" it is
/// "open firefox". Empty if nothing follows.
pub(super) fn after_the_answer(text: &str) -> &str {
    let mut rest = text.trim();
    loop {
        let word: &str = rest
            .split(|c: char| c.is_whitespace() || ",.!;:".contains(c))
            .next()
            .unwrap_or_default();
        let plain = words(word).concat();
        let answers = ["no", "nope", "nah", "please", "just", "well", "oh"].contains(&&*plain)
            || YES.contains(&&*plain);
        if word.is_empty() || !answers {
            return rest;
        }
        rest = rest[word.len()..].trim_start_matches(|c: char| !c.is_alphanumeric());
    }
}

/// Returns whether `rest` asks for another choice: "another one", "something
/// else".
fn wants_another(rest: &str) -> bool {
    let all = words(rest);
    let first = all.iter().find(|w| *w != "the" && *w != "a");
    first.is_some_and(|w| {
        ["another", "other", "something", "different", "next", "more"].contains(&&**w)
    })
}

/// Returns whether an answer says a name as a name: "call it no more tears",
/// or the name in quotes. Then a no word in it is part of the name.
pub(super) fn says_a_name(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    low.starts_with(['"', '\u{201c}'])
        || ["call it ", "name it ", "called ", "named ", "it's called "]
            .iter()
            .any(|start| low.starts_with(start))
}

/// Returns whether the answer begins with calling it off: "don't make it
/// after all", "stop, that's not it".
pub(super) fn calls_off_first(text: &str) -> bool {
    let all = words(text);
    let first = all.iter().find(|w| *w != "no" && *w != "nope");
    has_a_no(text)
        && first.is_some_and(|w| {
            ["dont", "stop", "cancel", "abort", "wait", "hold", "skip"].contains(&&**w)
        })
}

/// Returns whether the person is in doubt: "if you think so", "are you
/// sure?". Said instead of the name that was asked for, and no name.
pub(super) fn wavers(text: &str) -> bool {
    const STARTS: &[&str] = &[
        "maybe",
        "perhaps",
        "possibly",
        "probably",
        "hm",
        "hmm",
        "um",
        "uh",
        "whatever",
        "i guess",
        "i suppose",
        "i think",
        "if you",
        "let me",
        "are you",
        "is that",
        "is it",
        "yes but",
        "ok but",
        "okay but",
        "sure but",
        "i have to",
        "one moment",
        "what do you",
    ];
    let said = words(text).join(" ");
    let starts = |start: &&str| {
        said.strip_prefix(*start)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    // "Sure, tomorrow", "yes if it's safe": half a yes, and no name either.
    let half_a_yes = said.split(' ').next().is_some_and(|w| YES.contains(&w))
        && said.split(' ').any(|w| HEDGES.contains(&w));
    text.trim_end().ends_with('?') || half_a_yes || STARTS.iter().any(starts)
}

/// An answer to "to the trash, or for good?". `Gone` means for good, `Neither`
/// a no, and `Other` something that isn't about the question.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Which {
    Trash,
    Gone,
    Neither,
    Unclear,
    Other,
}

/// Reads an answer to "to the trash, or for good?". `question` is the question
/// as it was asked. A plain yes means the trash, because that can be undone.
pub(super) fn trash_or_gone(text: &str, question: &str) -> Which {
    let heard = heard(text, question);
    let all = words(text);
    if heard == Heard::Other && (all.len() > 8 || text.contains('?') || starts_a_question(&all)) {
        return Which::Other;
    }
    let parts = wanted_parts(text);
    let named = |any: &[&str]| {
        parts
            .iter()
            .any(|part| any.iter().any(|word| part.contains(word)))
    };
    let trash = named(&["trash", "bin"]);
    let gone = named(&["for good", "forever", "permanent"]);
    match heard {
        // What can't come back takes an answer without a no in it.
        _ if gone && (trash || has_a_no(text)) => Which::Unclear,
        _ if gone && heard != Heard::Unclear => Which::Gone,
        _ if trash => Which::Trash,
        Heard::Yes | Heard::Always => Which::Trash,
        Heard::No => Which::Neither,
        Heard::Unclear => Which::Unclear,
        Heard::Other => Which::Other,
    }
}

/// Returns whether these words start like a question. Two words are too few to
/// tell, and "do it now" is an order.
fn starts_a_question(all: &[String]) -> bool {
    all.len() > 2 && all[0] != "do" && ASKS.contains(&&*all[0])
}

/// Returns the parts of an answer that have no no in them: "not for good,
/// just the trash" names one thing it wants.
pub(super) fn wanted_parts(text: &str) -> Vec<String> {
    let low = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let low = [" but ", " just ", " instead "]
        .iter()
        .fold(low, |low, cut| low.replace(cut, ", "));
    low.split([',', '.', ';', '!'])
        .map(str::trim)
        .filter(|part| !part.is_empty() && !has_a_no(part))
        .map(str::to_string)
        .collect()
}

// ============================================================================
// Public API: The Strict Reader
// ============================================================================

/// A clear answer to a yes or no question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Confirmation {
    Yes,
    /// Yes, and don't ask again.
    Always,
    No,
}

/// Reads a yes or no. Only a whole answer counts: "yesterday" is not a yes.
/// Returns None when it is unclear or about something else.
pub(super) fn confirmation(text: &str) -> Option<Confirmation> {
    const MOST_OF_AN_ANSWER: usize = 12;
    let mut words: Vec<String> = text
        .to_lowercase()
        .replace('\'', "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "please" && *w != "thanks")
        .map(str::to_string)
        .collect();
    // "No no no" is one, only louder.
    words.dedup();
    // "Sure, why not." A bare "why not" can be a question.
    if words.len() > 2 && words[words.len() - 2..] == ["why", "not"] {
        words.truncate(words.len() - 2);
    }
    // "Removing it is always wrong. Is that fine or no" is nobody's answer.
    if words.len() > MOST_OF_AN_ANSWER {
        return None;
    }
    let said = words.join(" ");
    let always = said.contains("dont ask again") || said.contains("dont ask me again");
    if matches!(
        said.as_str(),
        "no" | "n"
            | "nope"
            | "nah"
            | "cancel"
            | "stop"
            | "never mind"
            | "nevermind"
            | "dont"
            | "abort"
            | "no dont"
            | "forget it"
            | "leave it"
            | "not now"
            | "no stop"
    ) || (always || words.contains(&"always".to_string()))
        && has_a_no(text)
        // "Always approve what can't come back" is a request.
        && !super::engine::is_known_exactly(text)
    {
        return Some(Confirmation::No);
    }
    // "Yes?" is no answer, and neither is "yes, always?".
    if text.trim_end().ends_with('?') && !text.to_lowercase().contains("not") {
        return None;
    }
    // "Yes if it's safe, don't ask again" has a doubt in it.
    let doubts = words
        .iter()
        .any(|w| HEDGES.contains(&w.as_str()) || ["if", "unless", "when"].contains(&w.as_str()));
    let clear = !doubts && !has_a_no(text) && !wavers(text);
    if always && clear && words.first().is_some_and(|w| w == "yes")
        || matches!(
            said.as_str(),
            "always"
                | "yes always"
                | "always yes"
                | "always confirm"
                | "confirm always"
                | "always allow"
        )
    {
        return Some(Confirmation::Always);
    }
    const YES_ALONE: &[&str] = &[
        "yes",
        "y",
        "yeah",
        "yep",
        "yup",
        "ya",
        "sure",
        "ok",
        "okay",
        "si",
        "confirm",
        "confirmed",
    ];
    // What people put around a yes: "yes run it", "ok go ahead then".
    const BESIDE_IT: &[&str] = &[
        "it", "that", "this", "do", "run", "go", "ahead", "for", "install", "download", "try",
        "now", "then", "the", "command", "i", "sounds", "good", "paco", "all",
    ];
    let whole = [
        "do it",
        "go ahead",
        "go for it",
        "sounds good",
        "run it",
        "try it",
        "go",
    ];
    let plain = words
        .iter()
        .all(|w| YES_ALONE.contains(&w.as_str()) || BESIDE_IT.contains(&w.as_str()));
    let yes = whole.contains(&said.as_str())
        || (plain && words.iter().any(|w| YES_ALONE.contains(&w.as_str())));
    yes.then_some(Confirmation::Yes)
}

/// What was said to an open question.
pub(super) enum Answer {
    Clear(Confirmation),
    /// It could mean a yes or a no.
    AskAgain,
    /// Neither of the two choices.
    Off,
    /// Something of its own: a name, a choice, or a new request.
    Else,
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Reads `text` as an answer to the open question `pending`. Nothing is done
    /// here, the caller acts on what comes back.
    ///
    /// Some questions take a name, a place or a time. For those a no has to be
    /// short or clear, because the words of a no can be part of a name.
    pub(super) fn what_was_answered(
        &self,
        session: &Session,
        pending: &Pending,
        text: &str,
    ) -> Answer {
        let heard = heard(text, &session.question);
        // "No, open Firefox" is a request of its own.
        let rest = after_the_answer(text);
        let asks_for_more = !rest.is_empty()
            && !has_a_no(rest)
            && (understand(rest).is_some() || wants_another(rest));
        let picked = pick(text, &session.choices).is_some()
            || session.choices.iter().any(|choice| choice.say == text);
        match pending {
            // These read it themselves, a no first.
            Pending::Size | Pending::Remove(..) => {
                return confirmation(text).map_or(Answer::Else, Answer::Clear)
            }
            _ if picked && confirmation(text).is_none() => return Answer::Else,
            Pending::SeeTerminal if commands::answer(text).is_some() => return Answer::Else,
            Pending::When(draft) if draft.clone().settle(text) => return Answer::Else,
            // The next thing said is a name, a place or a time.
            Pending::Setup(_)
            | Pending::Shortcut(_)
            | Pending::DesktopName(_)
            | Pending::When(_)
            | Pending::Town(_)
            | Pending::WhichNumber(..)
            | Pending::Name(_)
            | Pending::Tree(_)
            | Pending::Blank(_) => {
                let sure = words(text).len() <= 3 || calls_off_first(text);
                return match confirmation(text) {
                    Some(answer) => Answer::Clear(answer),
                    None if asks_for_more => Answer::Else,
                    None if heard == Heard::No && sure => Answer::Clear(Confirmation::No),
                    // A name with a no in it is said as one: "call it ...".
                    None if (heard == Heard::No || wavers(text)) && !says_a_name(text) => {
                        Answer::AskAgain
                    }
                    None => Answer::Else,
                };
            }
            // No is the other choice here, and "never mind" is neither.
            Pending::AnotherOne(_) | Pending::GetEpisodes(..)
                if heard == Heard::No && calls_it_off(text) =>
            {
                return Answer::Off
            }
            _ => {}
        }
        match heard {
            Heard::Yes => Answer::Clear(Confirmation::Yes),
            Heard::Always => Answer::Clear(Confirmation::Always),
            Heard::No | Heard::Unclear if asks_for_more => Answer::Else,
            Heard::No => Answer::Clear(Confirmation::No),
            Heard::Unclear => Answer::AskAgain,
            Heard::Other => Answer::Else,
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the lines of a test file, without empty ones and notes.
    fn lines(text: &'static str) -> impl Iterator<Item = &'static str> {
        text.lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
    }

    /// The short way to read it, which questions about a name or a time use.
    ///
    /// No line from the lists of noes and unclear answers may come out as a
    /// yes.
    #[test]
    fn a_yes_for_later_never_beats_a_no_or_a_question() {
        let yes = |text: &&str| {
            let said = confirmation(text);
            said.is_some_and(|c| c != Confirmation::No)
        };
        let all = lines(include_str!("../../../tests/answers_no.tsv"))
            .chain(lines(include_str!("../../../tests/answers_unclear.tsv")));
        assert_eq!(all.filter(yes).collect::<Vec<_>>(), Vec::<&str>::new());
        for text in [
            "yes, don't ask again",
            "yes and dont ask me again",
            "always",
            "yes, always",
        ] {
            assert_eq!(confirmation(text), Some(Confirmation::Always), "{text}");
        }
    }

    /// The longer way to read it: no line of the two lists is a yes, and every
    /// line of the list of yeses is one.
    #[test]
    fn a_no_wins_and_what_is_unclear_is_no_yes() {
        let question = "Should I delete 3 files for good? Run this command?";
        let yes = |text: &&str| matches!(heard(text, question), Heard::Yes | Heard::Always);
        let no = lines(include_str!("../../../tests/answers_no.tsv")).filter(yes);
        let unclear = lines(include_str!("../../../tests/answers_unclear.tsv")).filter(yes);
        assert_eq!(no.chain(unclear).collect::<Vec<_>>(), Vec::<&str>::new());
        let missed: Vec<&str> = lines(include_str!("../../../tests/answers_yes.tsv"))
            .filter(|text| !yes(text))
            .collect();
        assert!(missed.is_empty(), "{missed:?}");
    }

    /// Files are only deleted for good when that was said without a no. A plain
    /// yes and a mixed answer never do it.
    #[test]
    fn what_goes_for_good_was_asked_for_without_a_no() {
        let which = |text: &str| trash_or_gone(text, "To the trash, or for good?");
        for text in lines(include_str!("../../../tests/answers_no.tsv")) {
            assert!(!matches!(which(text), Which::Gone | Which::Trash), "{text}");
        }
        for text in [
            "for good",
            "yes, for good",
            "delete it forever",
            "permanently",
        ] {
            assert_eq!(which(text), Which::Gone, "{text}");
        }
        for text in [
            "yes",
            "the trash",
            "no, the trash",
            "not for good, just the trash",
        ] {
            assert_eq!(which(text), Which::Trash, "{text}");
        }
        for text in ["no, delete it for good", "for good or in the trash", "yes?"] {
            assert_eq!(which(text), Which::Unclear, "{text}");
        }
        assert_eq!(which("what does the trash do"), Which::Other);
        assert_eq!(which("not in the trash"), Which::Neither);
    }

    /// "Don't ask again" alone is unclear, with a yes it is `Always`, and with
    /// a no it stays a no.
    #[test]
    fn always_needs_a_yes_beside_it() {
        assert_eq!(heard("no, don't ask again", ""), Heard::No);
        assert_eq!(heard("yes, and don't ask again", ""), Heard::Always);
        assert_eq!(heard("always", ""), Heard::Always);
        assert_eq!(heard("don't ask again", ""), Heard::Unclear);
        assert_eq!(heard("yes restart", "Restart the computer?"), Heard::Yes);
        assert_eq!(heard("yes, krita", "Restart the computer?"), Heard::Unclear);
        assert_eq!(heard("open firefox", "Restart the computer?"), Heard::Other);
        assert_eq!(heard("what if i don't?", ""), Heard::Other);
        assert!(calls_it_off("never mind") && !calls_it_off("no"));
        assert_eq!(wanted_parts("not for good, just the trash"), ["the trash"]);
        assert!(wanted_parts("don't put it in the trash").is_empty());
    }
}

// END OF FILE
