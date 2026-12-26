//! "Go ahead and make that change": what they talked about a moment ago.
//!
//! That is an offer that is still open, or a request that nothing came of but
//! words. Asked "can you hide the clock?" and answered with what can be done,
//! they say "do it" and mean the clock.

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use super::voice;
use crate::core::hands_off;
use crate::t;

/// Whether all of it only points at what was said before.
pub(super) fn understand(text: &str) -> bool {
    const DOES: &[&str] = &[
        "do",
        "make",
        "apply",
        "carry",
        "finish",
        "perform",
        "execute",
        "implement",
        "proceed",
        "ahead",
    ];
    const POINTS: &[&str] = &[
        "that", "it", "this", "so", "change", "changes", "one", "thing", "those", "these",
    ];
    const AROUND: &[&str] = &[
        "go", "and", "please", "yes", "yeah", "yep", "ok", "okay", "sure", "then", "the", "just",
        "now", "for", "me", "paco", "can", "could", "you", "would", "will", "out", "with", "i",
        "said", "asked", "want", "wanted", "to", "well", "a", "try", "get", "done", "like",
        "right", "start", "what", "let's", "lets", "of", "all", "actually",
    ];
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    (2..=12).contains(&words.len())
        && has(DOES)
        && (has(POINTS) || low.contains("what i "))
        && words[0] != "what"
        && words
            .iter()
            .all(|w| DOES.contains(w) || POINTS.contains(w) || AROUND.contains(w))
}

/// "Can you hide the clock?" as an order.
fn as_an_order(said: &str) -> &str {
    let said = said.trim().trim_end_matches('?');
    let starts = [
        "can you please ",
        "could you please ",
        "can you ",
        "could you ",
        "would you ",
        "are you able to ",
        "is it possible to ",
        "is there a way to ",
        "do you know how to ",
        "can i ",
        "could i ",
        "how do i ",
        "how can i ",
    ];
    starts
        .iter()
        .find_map(|start| {
            let head = said.get(..start.len())?;
            head.eq_ignore_ascii_case(start)
                .then(|| &said[start.len()..])
        })
        .unwrap_or(said)
}

impl Assistant {
    pub(super) fn go_ahead(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if !understand(text) {
            return None;
        }
        // The first button of an offer is what was offered.
        if session.pending.is_some() {
            return Some(self.answer(session, "yes", progress));
        }
        let before = self.before.clone().filter(|before| before.nothing);
        let offered = self.asked_last() || session.choices.last().is_some_and(|c| c.say == "no");
        if offered && !session.choices.is_empty() {
            let first = session.choices.remove(0).say;
            return Some(self.answer(session, &first, progress));
        }
        // An answered question asks for nothing more.
        let wished = |said: &str| !understand(said) && !hands_off::only_asks(said);
        let Some(before) = before.filter(|before| wished(&before.text)) else {
            return Some(Reply::say(voice::yes_to_what()));
        };
        let order = as_an_order(before.said.as_deref().unwrap_or(&before.text)).to_string();
        self.stood_for = Some(order.clone());
        let reply = self.answer(session, &order, progress);
        if reply.missed || !reply.ok && !reply.asks {
            let says = match reply.text.is_empty() {
                true => t!("go_ahead.not_that", order = order),
                false => reply.text.clone(),
            };
            return Some(Reply {
                text: says,
                ..reply
            });
        }
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_points_at_what_was_said() {
        for said in [
            "go ahead and make that change",
            "do it",
            "yes please do that",
            "ok make the change",
            "just do what i said",
            "can you do that for me",
            "go ahead with it",
        ] {
            assert!(understand(said), "{said}");
        }
        for said in [
            "make it bigger",
            "do it again",
            "make that window smaller",
            "do the dishes",
            "that",
            "what can you do",
            "what did you do",
            "make a change log",
        ] {
            assert!(!understand(said), "{said}");
        }
    }

    #[test]
    fn a_polite_question_is_an_order() {
        assert_eq!(as_an_order("Can you hide the clock?"), "hide the clock");
        assert_eq!(as_an_order("hide the clock"), "hide the clock");
    }
}
