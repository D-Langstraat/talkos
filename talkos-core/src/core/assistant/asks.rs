// ============================================================================
// File: talkos-core/src/core/assistant/asks.rs
// Module: Several Asks in One Sentence
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Takes a sentence like "update the screen lock to 2 hours, then undo that"
// apart, and does the asks in order. Each gets a line of its own in the
// answer.
//
//   - A question in between: an ask that needs a yes waits for it, and the
//     rest goes on afterwards. See the_rest().
//   - Careful with "and": a sentence is only split when each part is something
//     that TalkOS can read by itself. "Cats and dogs" stay together.
//   - How it fits in: the engine calls split() before it reads a message as
//     one request.
//   - Limit: 2 to 8 asks, in one line of up to 400 bytes.
// ============================================================================

use super::engine::{is_built_in, pick, Assistant, OnProgress, Session};
use super::intent::Intent;
use super::reply::Reply;
use super::to_do;
use super::understand::understand;
use super::yes_or_no;
use super::{browser, everyday, make, schedule, setups};
use crate::core::desktop::apps::App;
use crate::t;

// ============================================================================
// Internal Helpers: Taking It Apart
// ============================================================================

/// The asks in it, when there are more than one and each is one by itself.
///
/// Returns None when it is one ask, and then the message is read as a whole.
/// `apps` are the installed programs, whose names may hold an "and".
pub(super) fn split(text: &str, apps: &[App]) -> Option<Vec<String>> {
    if text.contains('\n') || text.len() > 400 {
        return None;
    }
    // "Go to the settings and turn it off" is one job, and I have a way of my
    // own there.
    if let Some(parts) = parts(text, false) {
        let goes_there = |part: &String| super::settings::wants_the_page(part);
        if parts.len() == 2 && goes_there(&parts[0]) && !goes_there(&parts[1]) {
            return Some(parts[1..].to_vec());
        }
    }
    let whole = understand(text);
    // What to remember, a command, or a plan for later may hold a "then" of
    // its own.
    let one_thing = matches!(
        whole,
        Some(
            Intent::Learn(_)
                | Intent::Command(_)
                | Intent::DescribeCommand(_)
                | Intent::Explain(_)
                | Intent::SearchChats(_)
                | Intent::ImproveSelf(_)
        )
    ) || schedule::understand(text).is_some()
        || setups::understand(text).is_some()
        // "Open firefox and go to google"
        || browser::understand(text).is_some()
        || super::open_parts::read(text, apps).is_some();
    if one_thing {
        return None;
    }
    // "Then" always starts something new. "And" only does when the sentence
    // makes no sense as one ask, so "cats and dogs" stay together.
    if let Some(parts) = parts(text, true) {
        return Some(parts);
    }
    let stays_whole = !matches!(whole, None | Some(Intent::Several(_)))
        || everyday::understand(text).is_some()
        || make::understand(text, 2000).is_some();
    if stays_whole {
        return None;
    }
    parts(text, false)
}

/// Cuts a sentence at the words and signs that join asks, and returns the
/// parts.
///
/// With `only_then` just "then", "afterwards" and the end of a sentence count,
/// and else also "and", "also" and commas. None when the parts are not each an
/// ask of their own.
fn parts(text: &str, only_then: bool) -> Option<Vec<String>> {
    let mut parts: Vec<Vec<&str>> = vec![Vec::new()];
    for word in text.split_whitespace() {
        let low = word
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '&')
            .to_lowercase();
        let joins = match low.as_str() {
            "then" | "afterwards" => true,
            "and" | "&" | "also" | "plus" => !only_then,
            // "Terminal on the top half with the bar at the bottom."
            "with" => !only_then && text.split_whitespace().any(|w| w.starts_with("bar")),
            _ => false,
        };
        let ends = word.ends_with([';', '.', '!']) || (!only_then && word.ends_with(','));
        if joins {
            parts.push(Vec::new());
            continue;
        }
        if let Some(part) = parts.last_mut() {
            part.push(word);
        }
        if ends {
            parts.push(Vec::new());
        }
    }
    let small = ["and", "then", "&", "also", "please", "after", "that,"];
    let parts: Vec<String> = parts
        .into_iter()
        .map(|mut part| {
            while part
                .first()
                .is_some_and(|w| small.contains(&w.to_lowercase().trim_matches(',')))
            {
                part.remove(0);
            }
            while part
                .last()
                .is_some_and(|w| ["and", "&"].contains(&w.to_lowercase().as_str()))
            {
                part.pop();
            }
            part.join(" ")
                .trim_end_matches([',', ';', '.', '!', ' '])
                .to_string()
        })
        .filter(|part| !part.is_empty())
        .collect();
    let several = (2..=8).contains(&parts.len());
    let own = |part: &String| {
        // "Close it" needs to know what "it" is.
        let about_it = part.split_whitespace().last().is_some_and(|w| w == "it");
        let words = part.split_whitespace().count();
        !about_it && words >= 2 && is_built_in(part)
    };
    // "I need batteries, add them to my list" is one request.
    let together = to_do::put_together(text, Some("")).is_some();
    (several && !together && parts.iter().all(own)).then_some(parts)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Does them one after the other, and returns one answer for all.
    ///
    /// It stops at the first one that fails, and says what was left. At one that
    /// asks something it stops too, and the rest waits in `session.later`.
    pub(super) fn one_by_one(
        &mut self,
        session: &mut Session,
        asks: Vec<String>,
        progress: OnProgress,
    ) -> Reply {
        let mut all = Reply {
            anyones: true,
            ..Reply::say("")
        };
        let mut said: Vec<String> = Vec::new();
        let mut asks = asks.into_iter();
        while let Some(ask) = asks.next() {
            let reply = self.do_the_order(session, &ask, progress);
            said.push(reply.text);
            all.ok = reply.ok;
            all.step_aside |= reply.step_aside;
            all.choices = reply.choices;
            all.asks = reply.asks;
            all.anyones &= reply.anyones;
            all.chats = reply.chats;
            if let Some(details) = reply.details {
                let so_far = all.details.take().map(|d| d + "\n").unwrap_or_default();
                all.details = Some(so_far + &details);
            }
            let rest: Vec<String> = asks.as_slice().to_vec();
            if rest.is_empty() {
                break;
            }
            if all.asks {
                // It goes on once this one is answered.
                session.later = rest;
                break;
            }
            if !all.ok {
                let left = rest.join(", then ");
                let left = left.trim_end_matches(['.', '?', '!', ' ']);
                said.push(t!("asks.so_i_left_the_rest", rest = left));
                break;
            }
        }
        // "Opened." once is enough for all of them.
        said.dedup();
        all.text = said.join("\n");
        all
    }

    /// What was to come after a question, now that it is answered.
    ///
    /// `later` holds the asks that wait, `answer` is what the user said, and
    /// `reply` is what came of it. After a no, or when it went wrong, the rest
    /// is left out and the answer says so.
    pub(super) fn the_rest(
        &mut self,
        session: &mut Session,
        later: Vec<String>,
        answer: &str,
        mut reply: Reply,
        progress: OnProgress,
    ) -> Reply {
        let answer = pick(answer, &session.choices).unwrap_or_else(|| answer.to_string());
        let no = yes_or_no::has_a_no(&answer);
        if reply.asks {
            session.later = later;
            return reply;
        }
        if no || !reply.ok {
            reply.text = t!(
                "asks.i_left_the_rest_too",
                text = reply.text,
                later = later.join(", then ")
            );
            return reply;
        }
        let mut rest = self.one_by_one(session, later, progress);
        // "Opened." once is enough for both.
        if !rest.text.lines().any(|line| line == reply.text) {
            rest.text = format!("{}\n{}", reply.text, rest.text);
        }
        rest.anyones &= reply.anyones;
        rest.step_aside |= reply.step_aside;
        rest.details = match (reply.details, rest.details) {
            (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
            (a, b) => a.or(b),
        };
        rest
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks where sentences with several asks are cut.
    #[test]
    fn each_ask_is_one_by_itself() {
        for (text, parts) in [
            (
                "update screen lock to 2 hours, then undo that",
                vec!["update screen lock to 2 hours", "undo that"],
            ),
            (
                "open firefox and turn the volume up",
                vec!["open firefox", "turn the volume up"],
            ),
            (
                "hide the top bar, make everything dark and put the dock at the bottom",
                vec![
                    "hide the top bar",
                    "make everything dark",
                    "put the dock at the bottom",
                ],
            ),
            (
                "what's the weather and what time is it in tokyo",
                vec!["what's the weather", "what time is it in tokyo"],
            ),
            (
                "Hide the dock. Then show the clock.",
                vec!["Hide the dock", "show the clock"],
            ),
        ] {
            assert_eq!(
                split(text, &[]),
                Some(parts.iter().map(|p| p.to_string()).collect()),
                "{text}"
            );
        }
    }

    /// Checks that one ask with an "and" or a "then" in it is not cut.
    #[test]
    fn one_ask_stays_whole() {
        for text in [
            "find pictures of cats and dogs",
            "remember that the printer is upstairs and then left",
            "for work I need firefox and the calculator",
            "every day at 8 open firefox and then turn the volume up",
            "make a folder called salt and pepper",
            "open firefox",
            "what's the difference between then and than",
            "make a folder called trips and open it",
            "$ cd /tmp && ls; then echo hi",
            "tell me a story about a fox and a hen, then a joke",
        ] {
            assert_eq!(split(text, &[]), None, "{text}");
        }
    }
}

// END OF FILE
