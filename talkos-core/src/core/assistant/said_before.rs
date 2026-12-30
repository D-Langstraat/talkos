// ============================================================================
// File: talkos-core/src/core/assistant/said_before.rs
// Module: Said Before (what was asked earlier in this chat)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers "What did I ask you first?" and "What was my last question?" with
// one line out of this chat, word for word, instead of a guess by the model.
//
//   - How it fits: the engine calls understand() and then said_before().
//   - Limit: only this chat, and only the first, the last and the one before
//     that. "What did I say about the roof" is a search and not for here.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use super::said_at;
use crate::t;

/// Which line of the chat is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    First,
    /// The one before this.
    Last,
    /// The one before that.
    BeforeThat,
}

/// Finds out which of their own lines `text` asks for. Every word has to be in
/// one of the three lists, else it is None.
pub(super) fn understand(text: &str) -> Option<Which> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    const ASKED: &[&str] = &[
        "ask",
        "asked",
        "say",
        "said",
        "question",
        "questions",
        "type",
        "typed",
        "tell",
        "told",
        "message",
        "request",
        "write",
        "wrote",
    ];
    const WHICH: &[&str] = &[
        "first",
        "last",
        "previous",
        "earlier",
        "before",
        "just",
        "start",
        "started",
        "beginning",
        "with",
        "opened",
    ];
    const SMALL: &[&str] = &[
        "what",
        "whats",
        "was",
        "is",
        "the",
        "very",
        "thing",
        "did",
        "do",
        "i",
        "my",
        "me",
        "you",
        "to",
        "in",
        "this",
        "chat",
        "conversation",
        "that",
        "of",
        "at",
        "one",
        "again",
        "remind",
        "repeat",
        "show",
        "can",
        "tell",
        "a",
        "it",
        "had",
        "have",
        "talk",
        "our",
        "now",
        "please",
        "were",
        "words",
    ];
    let known = words
        .iter()
        .all(|w| ASKED.contains(w) || WHICH.contains(w) || SMALL.contains(w));
    let theirs = has(&["i", "my"]);
    if !known || !theirs || !has(ASKED) || words.len() > 14 {
        return None;
    }
    if has(&["first", "start", "started", "beginning", "opened"]) {
        return Some(Which::First);
    }
    if has(&["before"]) && has(&["that", "it"]) {
        return Some(Which::BeforeThat);
    }
    has(&["last", "previous", "just", "before"]).then_some(Which::Last)
}

impl Assistant {
    /// Returns the reply with that line, and with its time when that is known.
    pub(super) fn said_before(&self, which: Which) -> Reply {
        let talk = self.this_chat();
        // Their name was an answer, and not something they came for.
        let name = self.learned.name().unwrap_or_default().to_lowercase();
        let mut theirs: Vec<_> = talk
            .iter()
            .filter(|one| !one.asked.is_empty() && one.asked.to_lowercase() != name)
            .collect();
        let found = match which {
            Which::First => theirs.first().copied(),
            // pop() takes the last one off the list. The second pop() then
            // gives the one before it.
            Which::Last => theirs.pop(),
            Which::BeforeThat => {
                theirs.pop();
                theirs.pop()
            }
        };
        let Some(found) = found else {
            return Reply::say(t!("said_before.nothing_yet"));
        };
        let at = found.at.map_or(String::new(), |at| {
            said_at::beside(at, said_at::now(), self.counts_to_24)
        });
        Reply::say(match at.is_empty() {
            true => t!("said_before.you_said", what = found.asked),
            false => t!("said_before.you_said_at", what = found.asked, at = at),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves which line is asked for, and that questions about something else
    /// are left alone.
    #[test]
    fn asking_for_their_own_words() {
        for (text, which) in [
            ("what did i ask you first?", Some(Which::First)),
            ("what was my first question", Some(Which::First)),
            ("what was the last thing I said", Some(Which::Last)),
            ("what did I just ask you", Some(Which::Last)),
            ("and what did i say before that", Some(Which::BeforeThat)),
            ("what did i say about the roof", None),
            ("what did you say first", None),
            ("what was my last command", None),
            ("who was the first president", None),
        ] {
            assert_eq!(understand(text.trim_start_matches("and ")), which, "{text}");
        }
    }
}

// END OF FILE
