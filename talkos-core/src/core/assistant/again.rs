// ============================================================================
// File: talkos-core/src/core/assistant/again.rs
// Module: Again and Back (reading "it")
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands orders like "do that again", "remove it again lol" and "ok put
// it back", and carries them out.
//
//   - What "it" is: what was done last, or taken back last. The assistant
//     knows that (see Acted), so no model has to guess, and it goes the same
//     quick way as the first time.
//   - Small talk: what people say around it, like "lol" or "I regret
//     everything", is not part of the order. The lists CHATTER and IT are used
//     by many other readers in this folder too.
//   - How it fits in: the engine calls understand() and then once_more().
//     opposite.rs calls take_back() when an order has no opposite of its own.
//   - Limit: the forms are English.
// ============================================================================

use super::engine::{Assistant, OnProgress, Session};
use super::intent::Intent;
use super::pieces;
use super::reply::Reply;
use super::understand::understand as built_in;
use super::voice;
use crate::t;
use std::time::Instant;

/// The last thing that was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Acted {
    /// The request, in words that can be said again.
    pub text: String,
    /// It has been taken back since.
    pub undone: bool,
    /// Not known for what was done before a restart.
    pub when: Option<Instant>,
}

/// In which direction an order goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Something goes, or goes off.
    Away,
    /// Something comes, or goes on.
    Here,
}

/// What they want done with "it".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// The same once more.
    Again,
    /// How it was before.
    Back,
    /// "Remove it", "turn it on".
    Do(Way),
    Close,
}

/// An order about "it", as understand() read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    order: Order,
    /// Something was said beside it, just talking.
    chatter: bool,
}

/// Said before or after an order without changing it.
pub(super) const CHATTER: &[&str] = &[
    "ok", "okay", "oh", "um", "uh", "hmm", "ugh", "nah", "no", "nope", "yeah", "yes", "yep", "lol",
    "lmao", "haha", "hahaha", "please", "pls", "plz", "paco", "hey", "man", "dude", "bro", "buddy",
    "oops", "whoops", "wait", "sorry", "actually", "just", "jk", "well", "so", "and", "then",
    "alright", "fine", "anyway", "thanks", "now", "maybe", "damn", "wow", "sike", "psych",
];
pub(super) const IT: &[&str] = &["it", "that", "this", "them", "those", "these"];
/// Goes on with the order, so what follows isn't just talk.
const GOES_ON: &[&str] = &[
    "and", "then", "from", "in", "into", "to", "on", "at", "with", "called", "named", "as", "for",
    "by", "of", "if", "when", "or", "inside", "under", "after", "before", "every", "tomorrow",
    "tonight", "later", "folder", "file", "files", "app", "window", "until", "near", "next",
    "onto", "off", "up", "down", "out", "using", "except",
];

// ============================================================================
// Internal Helpers: Reading
// ============================================================================

/// Reads an order about "it" from a message, or returns None when the message
/// is about something else.
///
/// Chatter in front is skipped, then the longest form in FORMS that fits wins.
/// What comes after it decides: more talk is fine, but a word that goes on with
/// the order ("remove it from the list") makes it a request for others to read.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\u{2019}', '\''], "");
    let all: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // "Never mind, off again"
    let all = match all.strip_prefix(&["never", "mind"]) {
        Some(more) if !more.is_empty() => more,
        _ => &all[..],
    };
    let start = all.iter().position(|w| !CHATTER.contains(w))?;
    let words = &all[start..];
    // "IT" in a form stands for any word of the list IT. The result is how many
    // words the form took.
    let fits = |form: &str| {
        let form: Vec<&str> = form.split(' ').collect();
        let same = words.len() >= form.len()
            && form
                .iter()
                .zip(words)
                .all(|(f, w)| f == w || *f == "IT" && IT.contains(w));
        same.then_some(form.len())
    };
    const FORMS: &[(Order, &[&str])] = &[
        (
            Order::Again,
            &[
                "do IT again",
                "do IT once more",
                "do IT one more time",
                "do the same again",
                "do the same thing again",
                "again",
                "once more",
                "one more time",
                "redo IT",
                "redo",
                "repeat IT",
                "same again",
                "run IT again",
                "try IT again",
            ],
        ),
        (
            Order::Back,
            &[
                "undo IT",
                "undo",
                "put IT back",
                "bring IT back",
                "bring back IT",
                "set IT back",
                "change IT back",
                "turn IT back",
                "switch IT back",
                "get IT back",
                "give IT back",
                "i want IT back",
                "i need IT back",
                "take IT back",
                "reverse IT",
                "revert IT",
                "go back",
                "how it was",
                "how it was before",
                "as it was",
                "like it was",
                "the way it was",
                "put IT how it was",
                "put IT the way it was",
                "put IT like it was",
                "the other way",
                "the other way round",
                "the other way around",
            ],
        ),
        (
            Order::Do(Way::Away),
            &[
                "remove IT",
                "hide IT",
                "delete IT",
                "get rid of IT",
                "take IT away",
                "take IT off",
                "take IT down",
                "turn IT off",
                "turn off IT",
                "switch IT off",
                "disable IT",
                "trash IT",
                "mute IT",
                "lose IT",
                "make IT go away",
                "drop IT",
                "back off",
                "off again",
                "turn IT back off",
                "switch IT back off",
            ],
        ),
        (
            Order::Do(Way::Here),
            &[
                "add IT",
                "show IT",
                "turn IT on",
                "turn on IT",
                "switch IT on",
                "enable IT",
                "unhide IT",
                "unmute IT",
                "restore IT",
                "back on",
                "on again",
                "turn IT back on",
                "switch IT back on",
            ],
        ),
        (Order::Close, &["close IT"]),
    ];
    let (order, length) = FORMS
        .iter()
        .flat_map(|(order, forms)| forms.iter().map(move |form| (*order, *form)))
        .filter_map(|(order, form)| Some((order, fits(form)?)))
        // The longest form wins, so "turn it back on" is not read as "turn it
        // back".
        .max_by_key(|(_, length)| *length)?;
    let mut rest = &words[length..];
    // A slice pattern: `first` is the next word and `more` is the rest. Small
    // words that add nothing are skipped one by one.
    while let [first, more @ ..] = rest {
        let small = ["again", "back", "now", "please", "too", "then"].contains(first);
        if !small || matches!(*first, "then") && !more.is_empty() {
            break;
        }
        rest = more;
    }
    // "Again" alone may begin many a sentence.
    let short = matches!(
        words[0],
        "again" | "undo" | "redo" | "once" | "one" | "same"
    );
    let talk = rest.iter().all(|w| CHATTER.contains(w));
    if rest.first().is_some_and(|w| GOES_ON.contains(w)) && !talk || short && !talk {
        return None;
    }
    Some(Wish {
        order,
        chatter: !rest.is_empty() || all[..start].iter().any(|w| w.starts_with("lol")),
    })
}

/// Whether a request took something away or brought it.
///
/// Returns None when neither can be told from its words. Words for taking away
/// are looked for first, so "turn off" is Away.
fn way_of(text: &str) -> Option<Way> {
    let low = format!(" {} ", text.to_lowercase());
    let has = |all: &[&str]| all.iter().any(|w| low.contains(&format!(" {w} ")));
    if has(&[
        "remove",
        "hide",
        "delete",
        "off",
        "get rid of",
        "take away",
        "disable",
        "trash",
        "mute",
        "without",
        "pause",
        "stop",
        "erase",
        "no",
    ]) {
        return Some(Way::Away);
    }
    has(&[
        "add",
        "put",
        "show",
        "on",
        "enable",
        "bring back",
        "give me",
        "restore",
        "unhide",
        "unmute",
        "resume",
        "play",
        "make",
        "create",
        "build",
        "new",
    ])
    .then_some(Way::Here)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Do what "it" stands for, when that is known.
    ///
    /// `wish` is what understand() read. Returns None when nothing was done
    /// lately, or when the order makes no sense for it; then the message goes
    /// on to the other readers.
    pub(super) fn once_more(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Option<Reply> {
        let acted = self.acted.clone().or_else(|| self.last_on_record())?;
        // Runs the old request once more. stood_for keeps those words, so they
        // are remembered as what was done, and not "do it again".
        let again = |this: &mut Self, session: &mut Session, progress: OnProgress| {
            this.stood_for = Some(acted.text.clone());
            this.answer(session, &acted.text, progress)
        };
        // Whether the last request made something new, like a folder.
        let made = matches!(way_of(&acted.text), Some(Way::Here))
            && ["make", "create", "build", "new "]
                .iter()
                .any(|verb| acted.text.to_lowercase().contains(verb));
        let mut reply = match wish.order {
            Order::Again => again(self, session, progress),
            Order::Close => match built_in(&acted.text) {
                Some(Intent::Open(target)) => {
                    let close = format!("close {target}");
                    self.answer(session, &close, progress)
                }
                _ => return None,
            },
            // Undo by itself keeps going further back, step by step.
            Order::Back if acted.undone => Reply::say(t!("again.its_back_already"))
                .choice(t!("again.do_it_again"), "do that again"),
            Order::Back => self.turn_round(session, &acted, progress)?,
            // "Move the clock to the left", "turn it off": the clock goes.
            Order::Do(way) if pieces::moved(&acted.text).is_some() => {
                let piece = pieces::moved(&acted.text)?;
                let order = match way {
                    Way::Away => format!("hide the {piece}"),
                    Way::Here => format!("show the {piece}"),
                };
                self.answer(session, &order, progress)
            }
            Order::Do(way) => {
                let same = way_of(&acted.text)? == way;
                match (same, acted.undone) {
                    // A second folder with the same name isn't what "show it"
                    // asks for.
                    (true, false) if made => return None,
                    (true, _) => again(self, session, progress),
                    (false, false) => self.turn_round(session, &acted, progress)?,
                    (false, true) => Reply::say(t!("again.thats_how_it_is_already"))
                        .choice(t!("again.do_it_again"), "do that again"),
                }
            }
        };
        // Nothing was done when the answer says that it is so already, and then
        // a remark about changing one's mind would not fit.
        let done = !reply.text.contains("already");
        if wish.chatter && done && reply.ok && !reply.asks {
            reply.text = format!("{} {}", reply.text, voice::it_happens());
        }
        Some(reply)
    }

    /// Undoes the last thing, for a request that has no opposite.
    ///
    /// Returns None when nothing on the undo list is still in place, or when
    /// the newest change there came from another request than the last one.
    pub(super) fn take_back(
        &mut self,
        session: &mut Session,
        progress: OnProgress,
    ) -> Option<Reply> {
        // Not everything that was done has a way back.
        let open = self
            .parts
            .undo
            .all()
            .into_iter()
            .rev()
            .find(|c| !c.undone)?;
        let mine = self
            .acted
            .as_ref()
            .is_none_or(|acted| acted.text.eq_ignore_ascii_case(&open.asked));
        mine.then(|| self.answer(session, "undo that", progress))
    }

    /// After a restart, the undo list still knows what was done last.
    ///
    /// Only from the last 12 hours, and not when it was a change to TalkOS
    /// itself.
    fn last_on_record(&self) -> Option<Acted> {
        let last = self.parts.undo.all().pop()?;
        let fresh = chrono::Local::now() - last.when < chrono::Duration::hours(12);
        (fresh && !last.asked.is_empty() && !last.own_code).then_some(Acted {
            text: last.asked,
            undone: last.undone,
            when: None,
        })
    }
}

// ============================================================================
// Internal Helpers: Small Talk
// ============================================================================

/// The order alone, without "lol" and the like around it.
///
/// Returns None when nothing had to come off. One word always stays, so "lol"
/// alone is not emptied.
pub(super) fn without_chatter(text: &str) -> Option<String> {
    const ENDS: &[&str] = &[
        "lol", "lmao", "haha", "hahaha", "pls", "plz", "man", "dude", "bro", "buddy", "jk",
        "thanks", "please", "paco",
    ];
    const STARTS: &[&str] = &[
        "ok", "okay", "nah", "yeah", "lol", "hey", "dude", "bro", "man", "well", "alright", "um",
        "uh", "hmm", "oops", "whoops", "wait", "actually", "so", "paco",
    ];
    let bare = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let mut words: Vec<&str> = text.split_whitespace().collect();
    let before = words.len();
    while words.len() > 1 && ENDS.contains(&bare(words[words.len() - 1]).as_str()) {
        words.pop();
    }
    while words.len() > 1 && STARTS.contains(&bare(words[0]).as_str()) {
        words.remove(0);
    }
    (words.len() < before).then(|| words.join(" ").trim_end_matches(',').to_string())
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns only the order that was read, without the note about chatter.
    fn order(text: &str) -> Option<Order> {
        understand(text).map(|wish| wish.order)
    }

    /// Checks that each kind of order is found with small talk around it.
    #[test]
    fn it_and_again_are_orders_whatever_is_said_around_them() {
        for text in [
            "do that again",
            "Do it again!",
            "again",
            "ok redo that",
            "one more time please",
            "lol do it again",
        ] {
            assert_eq!(order(text), Some(Order::Again), "{text}");
        }
        for text in [
            "ok put it back",
            "put it back",
            "wait no bring it back",
            "undo that lol",
            "nah i want it back",
            "sorry, put that back i didn't mean it",
        ] {
            assert_eq!(order(text), Some(Order::Back), "{text}");
        }
        for text in [
            "remove it again i regret everything",
            "nah remove it lol",
            "ok get rid of it again",
            "hide it",
            "turn it off again please",
            "yeah no, take it away",
        ] {
            assert_eq!(order(text), Some(Order::Do(Way::Away)), "{text}");
        }
        for text in ["turn it on again", "ok show it", "add it back"] {
            assert_eq!(order(text), Some(Order::Do(Way::Here)), "{text}");
        }
    }

    /// Checks that sentences with a target of their own are not taken for one
    /// about "it".
    #[test]
    fn other_requests_are_left_alone() {
        for text in [
            "remove it from the list",
            "put it in documents",
            "remove that folder",
            "delete it and make a new one",
            "show it to me in the browser and print",
            "again and again he tried",
            "undo the dark mode",
            "open files",
            "it",
            "remove the clock again",
            "do it at 8 tomorrow",
            "turn it off after 10 minutes",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// Checks what without_chatter() takes off, and what it leaves.
    #[test]
    fn talk_around_an_order_comes_off() {
        for (said, left) in [
            ("open downloads lol", Some("open downloads")),
            ("ok, open files please", Some("open files")),
            ("open files", None),
            ("lol", None),
        ] {
            assert_eq!(without_chatter(said).as_deref(), left, "{said}");
        }
    }
}

// END OF FILE
