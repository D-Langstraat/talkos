//! "Do that again", "remove it again lol", "ok put it back".
//!
//! "It" is what was done last, or taken back last. That is known here, so no
//! model has to guess, and it goes the same quick way as the first time. What
//! people say around it, like "lol" or "I regret everything", isn't part of
//! the order.

use crate::t;
use std::time::Instant;

use super::engine::{Assistant, OnProgress, Session};
use super::intent::Intent;
use super::pieces;
use super::reply::Reply;
use super::understand::understand as built_in;
use super::voice;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Something goes, or goes off.
    Away,
    /// Something comes, or goes on.
    Here,
}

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
        .max_by_key(|(_, length)| *length)?;
    let mut rest = &words[length..];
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

impl Assistant {
    /// Do what "it" stands for, when that is known.
    pub(super) fn once_more(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Option<Reply> {
        let acted = self.acted.clone().or_else(|| self.last_on_record())?;
        let again = |this: &mut Self, session: &mut Session, progress: OnProgress| {
            this.stood_for = Some(acted.text.clone());
            this.answer(session, &acted.text, progress)
        };
        let made = matches!(way_of(&acted.text), Some(Way::Here))
            && ["make", "create", "build", "new "]
                .iter()
                .any(|verb| acted.text.to_lowercase().contains(verb));
        let mut reply = match wish.order {
            Order::Again => again(self, session, progress),
            Order::Close => match built_in(&acted.text) {
                Some(Intent::Open(target)) => {
                    let close = format!("close {target}");
                    self.stood_for = Some(close.clone());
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
                self.stood_for = Some(order.clone());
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
        let done = !reply.text.contains("already");
        if wish.chatter && done && reply.ok && !reply.asks {
            reply.text = format!("{} {}", reply.text, voice::it_happens());
        }
        Some(reply)
    }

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

/// The order alone, without "lol" and the like around it.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn order(text: &str) -> Option<Order> {
        understand(text).map(|wish| wish.order)
    }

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
