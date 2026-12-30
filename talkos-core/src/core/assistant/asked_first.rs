// ============================================================================
// File: talkos-core/src/core/assistant/asked_first.rs
// Module: Asked First (a question before some work)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands "ask me again before updates" and "stop asking me before you
// update": whether a question comes first, for one kind of work. Such a
// sentence names the work and never asks for it.
//
//   - How it fits in: the engine calls understand() and then asked_first().
//     What may go without a question is kept in core/exec/always.rs.
//   - Asking again works for every kind of work on that list.
//   - Not asking can be turned on by words for updates only. For anything
//     else the button beside the commands does it.
//   - Limit: a kind of work that always needs a question is not read here.
// ============================================================================

use super::engine::Assistant;
use super::everyday;
use super::permissions;
use super::reply::Reply;
use crate::core::exec::always::{self, Allowed};
use crate::t;
use std::collections::BTreeSet;

/// What they want: a question first, or none, and for which work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    /// The beginnings of the words for the work. None means all of it.
    about: Vec<String>,
    /// True to be asked first, false to go ahead without a question.
    asks: bool,
    /// Exactly the one with this name, from the list in the menu.
    ///
    /// Then `about` is empty.
    named: Option<String>,
}

// What stem() makes of "update".
const UPDATES: &str = "updat";

/// "Updates", "updating" and "updated" are one thing here.
///
/// A short beginning is enough to compare words. Words for the same work get
/// the same one: an upgrade is an update, and a backup is a snapshot.
fn stem(word: &str) -> String {
    let same = match word {
        "upgrade" | "upgrades" | "upgrading" | "upgraded" => "update",
        "backup" | "backups" => "snapshot",
        word => word,
    };
    let short = ["ing", "ed", "es", "s", "e"]
        .iter()
        .find_map(|end| same.strip_suffix(end))
        .filter(|short| short.len() >= 3);
    short.unwrap_or(same).to_string()
}

/// Returns the words of a text in small letters, without apostrophes, so
/// "don't" is "dont".
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\u{2019}', '\''], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Reads such a wish from a message, or returns None when it is about something
/// else.
///
/// Two forms are known: "ask me before ..." and "... without asking". Every
/// word around the work has to fit, so that "ask me something about updates" is
/// not one.
pub(super) fn understand(text: &str) -> Option<Wish> {
    if let Some(name) = permissions::named(text) {
        return Some(Wish {
            about: Vec::new(),
            asks: true,
            named: Some(name.to_string()),
        });
    }
    let words = words_of(text);
    if words.len() > 18 {
        return None;
    }
    let low: Vec<&str> = words.iter().map(String::as_str).collect();
    let at = low.iter().position(|w| ["ask", "asking"].contains(w))?;
    let (before, after) = (low.get(..at)?, low.get(at + 1..)?);
    const POLITE: &[&str] = &[
        "please", "paco", "hey", "ok", "okay", "can", "could", "would", "will", "you", "should",
        "i", "want", "need", "to", "always", "now", "start", "just", "do", "must", "have", "from",
        "on", "then", "dont", "not", "stop", "never", "no", "quit", "without",
    ];
    let has = |some: &[&str], any: &[&str]| some.iter().any(|w| any.contains(w));
    let asks = !has(
        before,
        &["dont", "not", "stop", "never", "no", "quit", "without"],
    );
    let lasts = has(
        &low,
        &["always", "never", "again", "anymore", "dont", "stop"],
    ) || low.windows(2).any(|two| two == ["now", "on"])
        || low.windows(2).any(|two| two == ["every", "time"]);
    let named: Vec<&str> = match before.iter().all(|w| POLITE.contains(w)) {
        // "Ask me [again] before you update anything".
        true => {
            // `how` is what stands between "ask" and the word for "before", and
            // `what` starts with that word.
            let (how, what) =
                after.split_at(after.iter().position(|w| {
                    ["before", "about", "when", "whenever", "for", "if"].contains(w)
                })?);
            const HOW: &[&str] = &[
                "me",
                "again",
                "first",
                "always",
                "every",
                "time",
                "permission",
                "anymore",
                "my",
                "for",
            ];
            if !how.iter().all(|w| HOW.contains(w)) || has(&["how", "why", "what"], before) {
                return None;
            }
            what.get(1..)?.to_vec()
        }
        // "Always update without asking me".
        false => {
            let without = before.iter().position(|w| *w == "without")?;
            let rest = [
                "me", "first", "again", "from", "now", "on", "anymore", "every", "time",
            ];
            // Without a word like "always", it is about this one time, and so a
            // request to do the work.
            if !lasts || !after.iter().all(|w| rest.contains(w)) {
                return None;
            }
            before.get(..without)?.to_vec()
        }
    };
    const SMALL: &[&str] = &[
        "you", "i", "me", "my", "the", "a", "an", "any", "your", "it", "always", "please", "paco",
        "again", "from", "now", "on", "every", "time", "make", "making", "do", "doing", "run",
        "running", "system", "computer", "programs", "apps", "of", "and", "for", "to", "first",
        "just", "want", "can", "could", "should", "get", "getting", "anymore", "new", "next",
    ];
    let mut about: Vec<String> = named
        .iter()
        .filter(|word| !SMALL.contains(word))
        .map(|word| stem(word))
        .collect();
    let all = ["everyth", "anyth", "command", "someth"];
    // "Update everything" is about updates.
    if about.iter().any(|word| !all.contains(&word.as_str())) {
        about.retain(|word| !all.contains(&word.as_str()));
    }
    if named.is_empty() || about.is_empty() {
        return None;
    }
    // For all work there is only the way to more questions, and none to fewer.
    if about.iter().all(|word| all.contains(&word.as_str())) {
        return asks.then_some(Wish {
            about: Vec::new(),
            asks,
            named: None,
        });
    }
    // Something that I never do without a question isn't one of these.
    let kinds = always::every_kind();
    let known = |word: &String| kinds.iter().any(|kind| is_about(kind, word));
    (about.len() <= 3 && about.iter().all(known)).then_some(Wish {
        about,
        asks,
        named: None,
    })
}

/// Whether a kind of work has this stem among its words.
fn is_about(one: &Allowed, word: &str) -> bool {
    words_of(&one.in_words()).iter().any(|w| stem(w) == word)
}

impl Assistant {
    /// Carries out the wish and returns the answer.
    ///
    /// To ask again, the kinds of work that fit are taken off the list. To stop
    /// asking, updates are put on it, but only when the user said so in this
    /// message and not in a private chat.
    pub(super) fn asked_first(&mut self, wish: &Wish) -> Reply {
        if wish.about.is_empty() && wish.named.is_none() {
            return self.ask_again();
        }
        // An update may bring its snapshot along, and that went with it.
        let with_it = match wish.about.iter().any(|word| word == UPDATES) {
            true => always::updates(),
            false => BTreeSet::new(),
        };
        let fits = |one: &Allowed| {
            if let Some(name) = &wish.named {
                return match one {
                    Allowed::Exactly(command) => command == name,
                    other => other.in_words() == *name,
                };
            }
            with_it.contains(one) || wish.about.iter().any(|word| is_about(one, word))
        };
        if wish.asks {
            let gone: Vec<Allowed> = self.parts.always.all().into_iter().filter(fits).collect();
            let what: BTreeSet<String> = gone.iter().map(Allowed::in_words).collect();
            for one in &gone {
                if let Err(e) = self.parts.always.take_off(one) {
                    return Reply::sorry(t!("engine.i_couldnt_change_that", e = e));
                }
            }
            return match what.is_empty() {
                true => Reply::say(t!("always.i_ask_anyway")),
                false => {
                    let what: Vec<String> = what.into_iter().collect();
                    Reply::say(t!("going.i_ask_again", what = everyday::together(&what)))
                }
            };
        }
        let guessed = self.stood_for.is_some();
        // For anything else the button stands beside the commands it is about.
        if guessed || self.is_private() || !wish.about.iter().all(|word| word == UPDATES) {
            return Reply::say(t!("always.the_button_does_it"));
        }
        match self.parts.always.add(always::updates()) {
            Ok(()) => Reply::say(t!("always.updates_at_once"))
                .choice(t!("engine.ask_me_again"), "ask me again before updates"),
            Err(e) => Reply::sorry(t!("engine.i_couldnt_change_that", e = e)),
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks both directions, and that a request to do the work is not a wish
    /// about questions.
    #[test]
    fn a_question_before_the_work_is_not_the_work() {
        let wish = |about: &str, asks| {
            Some(Wish {
                about: about.split_whitespace().map(str::to_string).collect(),
                asks,
                named: None,
            })
        };
        for (text, read) in [
            ("ask me again before updates", wish("updat", true)),
            (
                "please always ask me first before you update my system",
                wish("updat", true),
            ),
            ("i want you to ask before installing", wish("install", true)),
            ("start asking me about updates again", wish("updat", true)),
            ("ask me before you do anything", wish("", true)),
            ("stop asking me before updates", wish("updat", false)),
            ("don't ask me before you upgrade", wish("updat", false)),
            ("always update without asking", wish("updat", false)),
            (
                "update everything without asking me from now on",
                wish("updat", false),
            ),
            // None of it is about a question that comes first.
            ("update everything without asking", None),
            ("ask me something about updates", None),
            ("why do you ask me before updates", None),
            ("ask me about my day", None),
            ("ask me again tomorrow", None),
            ("update everything again", None),
            ("don't ask me before you delete files", None),
        ] {
            assert_eq!(understand(text), read, "{text}");
        }
    }
}

// END OF FILE
