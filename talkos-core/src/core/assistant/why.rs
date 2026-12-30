// ============================================================================
// File: talkos-core/src/core/assistant/why.rs
// Module: Why (what a question about trouble means)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What a "why" is about.
//
//   - "Why did the video player crash?" is not about the last command that
//     failed. So the subject comes first: what is left of the question once
//     the asking, the trouble and the small words are gone.
//   - A thing with a name needs evidence about that thing. Only a bare "why
//     did it fail?" takes the newest failure. A wrong subject is worse than
//     no answer.
//   - How it fits in: the engine reads each sentence with `about` first.
//     When it looks for the failure that is meant, it checks here whether
//     that one fits.
// ============================================================================

use super::engine::Assistant;
use crate::t;

use super::reply::Reply;
use super::said_at;
use crate::core::exec::journal::Record;

use crate::core::exec::safety;
use crate::core::text::shorten;

/// What a question about trouble is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct About {
    /// The words that name it. None for "that" and "it".
    ///
    /// In small letters.
    pub words: Vec<String>,
    /// It went away by itself, and didn't just go wrong.
    pub closed: bool,
}

/// Words that say it went away.
const CLOSED: &[&str] = &[
    "abort",
    "aborted",
    "close",
    "closed",
    "closes",
    "closing",
    "crash",
    "crashed",
    "crashes",
    "crashing",
    "die",
    "died",
    "dies",
    "disappear",
    "disappeared",
    "dying",
    "exit",
    "exited",
    "gone",
    "quit",
    "quits",
    "quitting",
    "shut",
    "shutting",
    "vanish",
    "vanished",
];

/// Words that say something went wrong.
const TROUBLE: &[&str] = &[
    "break", "breaking", "broke", "broken", "error", "errors", "fail", "failed", "failing",
    "fails", "failure", "freeze", "freezes", "freezing", "froze", "frozen", "hang", "hanging",
    "hangs", "happen", "happened", "hung", "problem", "stop", "stopped", "stopping", "stops",
    "stuck", "trouble", "work", "worked", "working", "works", "wrong",
];

/// Words that ask for a reason. One of them has to be in the question.
const ASKS: &[&str] = &[
    "why", "what", "what's", "whats", "how", "reason", "explain", "cause", "caused", "tell", "know",
];

/// Words that name nothing.
const SMALL: &[&str] = &[
    "a",
    "after",
    "again",
    "ago",
    "all",
    "always",
    "am",
    "an",
    "and",
    "any",
    "app",
    "application",
    "are",
    "at",
    "be",
    "because",
    "been",
    "before",
    "but",
    "by",
    "can",
    "can't",
    "come",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "don't",
    "down",
    "earlier",
    "for",
    "from",
    "get",
    "gets",
    "getting",
    "go",
    "goes",
    "going",
    "got",
    "had",
    "has",
    "hasn't",
    "have",
    "he",
    "her",
    "here",
    "hey",
    "his",
    "hour",
    "hours",
    "i",
    "in",
    "is",
    "isn't",
    "it",
    "it's",
    "its",
    "itself",
    "just",
    "keep",
    "keeps",
    "last",
    "made",
    "make",
    "makes",
    "me",
    "minute",
    "minutes",
    "morning",
    "my",
    "no",
    "not",
    "now",
    "of",
    "off",
    "on",
    "one",
    "only",
    "or",
    "our",
    "out",
    "own",
    "paco",
    "please",
    "really",
    "right",
    "she",
    "so",
    "something",
    "still",
    "sudden",
    "suddenly",
    "that",
    "that's",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "this",
    "those",
    "times",
    "to",
    "today",
    "tonight",
    "twice",
    "up",
    "us",
    "was",
    "wasn't",
    "we",
    "went",
    "were",
    "when",
    "while",
    "with",
    "won't",
    "would",
    "wouldn't",
    "yesterday",
    "you",
    "your",
];

/// Whatever ran in a terminal can be called that.
const A_COMMAND: &[&str] = &[
    "bash", "code", "command", "commands", "line", "message", "output", "program", "script",
    "terminal",
];

// ============================================================================
// Public API
// ============================================================================

/// Returns what it is about, when someone asks why something went wrong.
/// `None` for any other sentence.
pub(super) fn about(text: &str) -> Option<About> {
    let low = text.to_lowercase().replace('’', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-_./+".contains(c)))
        .map(|w| w.trim_matches(['.', '\'', '-']))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let closed = has(CLOSED);
    if words.len() > 20 || !(closed || has(TROUBLE)) || !has(ASKS) {
        return None;
    }
    // The filter goes over `&&str` items by reference, so the type has three
    // `&`.
    let names = |w: &&&str| {
        let known = [ASKS, CLOSED, TROUBLE, SMALL, A_COMMAND];
        !known.iter().any(|list| list.contains(w)) && !w.chars().all(|c| c.is_ascii_digit())
    };
    Some(About {
        words: words.iter().filter(names).map(|w| w.to_string()).collect(),
        closed,
    })
}

impl About {
    /// Whether the question names nothing, as in "why did it fail?".
    pub fn is_bare(&self) -> bool {
        self.words.is_empty()
    }

    /// Returns the words that name it, as one text.
    fn name(&self) -> String {
        self.words.join(" ")
    }

    /// Whether this command is what they mean: by its name, by what it touched, or
    /// by what it does. A bare question fits every command.
    pub fn fits(&self, record: &Record) -> bool {
        if self.is_bare() {
            return true;
        }
        // The reasons of the safety check say in plain words what a command
        // does, so "the copy" fits a `cp`.
        let does = safety::assess(&record.command).reasons.join(" ");
        let does = match record.command.contains("apt") || record.command.contains("snap") {
            true => t!("why.install_update_upgrade_package_software", does = does),
            false => does,
        };
        let known: Vec<String> = [&record.command, &record.stderr_tail, &does]
            .iter()
            .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
            .filter(|w| w.len() > 1)
            .map(str::to_lowercase)
            .collect();
        self.words.iter().any(|word| {
            word.split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() > 1)
                .any(|word| known.iter().any(|k| alike(word, k)))
        })
    }
}

/// Whether two words are forms of the same one, such as "copy" and "copies" or
/// "install" and "installing".
fn alike(one: &str, other: &str) -> bool {
    let same = one
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let (short, long) = (
        one.chars().count().min(other.chars().count()),
        one.chars().count().max(other.chars().count()),
    );
    // They begin the same for at least three letters. The shorter one may
    // differ in its last letter, and the longer one may have up to three more.
    one == other || same >= 3 && same + 1 >= short && long - same <= 3
}

/// Past this, nobody means it any more without saying so.
const LATELY_MS: i64 = 10 * 60 * 1000;

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the reply that Paco knows nothing about the thing that the question
    /// names. `None` when it names nothing, or when `record`, the failure that was
    /// found, is about it.
    pub(super) fn why_about_something_else(&self, record: Option<&Record>) -> Option<Reply> {
        let about = self.why_about.as_ref().filter(|about| !about.is_bare())?;
        if record.is_some_and(|record| about.fits(record)) {
            return None;
        }
        Some(
            Reply::say(t!("why.i_dont_know_nothing_that_went", name = about.name()))
                .choice(t!("why.what_went_wrong_last"), "what went wrong"),
        )
    }

    /// Returns a sentence that says which failure this is, when it isn't fresh any
    /// more. For one of the last ten minutes it is empty.
    pub(super) fn which_failure(&self, record: &Record) -> String {
        let age = said_at::now().timestamp_millis() - record.time_utc_ms;
        if age < LATELY_MS {
            return String::new();
        }
        t!(
            "why.the_last_thing_that_failed_was",
            command = shorten(&record.command, 60),
            record = self.when_in_a_sentence(record)
        )
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The subject is what is left without the small words, and sentences
    /// without trouble or without a "why" have none.
    #[test]
    fn finds_what_a_question_is_about() {
        for (text, words) in [
            ("why did the video player crash?", "video player"),
            ("why did it fail", ""),
            ("what went wrong", ""),
            ("why did that command fail", ""),
            ("how come my printer stopped working", "printer"),
            (
                "what happened to the spreadsheet, it just closed",
                "spreadsheet",
            ),
            ("explain why chess keeps crashing on me", "chess"),
            ("why did the copy fail", "copy"),
        ] {
            let found = about(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(found.words.join(" "), words, "{text}");
        }
        for text in [
            "why is the sky blue",
            "close the video player",
            "open firefox",
            "stop the music",
        ] {
            assert_eq!(about(text), None, "{text}");
        }
    }
}

// END OF FILE
