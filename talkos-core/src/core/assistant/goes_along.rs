//! What goes along to the cloud, once somebody chose it.
//!
//! Whoever lets the cloud think has said yes to it: a job sends its goal and
//! what the commands print, and an answer the texts it is about. That is said
//! when the cloud is switched on, and not asked about before every job. Who
//! would rather be asked says so. What nobody switches is in `gate.rs` and in
//! `folder_levels.rs`: passwords and keys, closed folders and private chats
//! stay here, and so does what is known about somebody.

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

pub(super) const ASK_FIRST: &str = "ask me before the cloud sees anything from my PC";
pub(super) const DONT_ASK: &str = "don't ask me before the cloud sees something";

/// Whether he asks each time, when somebody says how they want that.
pub(super) fn understand(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = has(&["ask", "asking", "permission"]);
    if !asks || !has(&["cloud"]) || has(&["voice"]) || words.len() > 18 {
        return None;
    }
    // "Ask the cloud why it failed" is a question for it.
    let the_cloud = words
        .windows(3)
        .any(|w| ["ask", "asking"].contains(&w[0]) && w[1] == "the" && w[2] == "cloud");
    let asks_who = has(&["me", "permission", "asking"]);
    if the_cloud || !asks_who || low.trim_end().ends_with('?') {
        return None;
    }
    Some(!has(&[
        "stop", "don't", "dont", "never", "no", "quit", "without", "not",
    ]))
}

impl Assistant {
    /// Whether what is said from now on may go there with the next question.
    pub(super) fn this_chat_goes_along(&self) -> bool {
        self.brain.thinks_there() && !self.brain.asks_first
    }

    pub(super) fn asks_before_the_cloud(&mut self, yes: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.cloud.ask_first = yes;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.brain.asks_first = yes;
        match yes {
            true => Reply::say(t!("goes_along.asks")),
            false => {
                Reply::say(t!("goes_along.just_goes")).choice(t!("goes_along.ask_me"), ASK_FIRST)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whether_he_asks_before_the_cloud() {
        for text in [
            ASK_FIRST,
            "always ask me before you use the cloud",
            "I want you to ask me first before anything goes to the cloud",
        ] {
            assert_eq!(understand(text), Some(true), "{text}");
        }
        for text in [
            DONT_ASK,
            "stop asking me for permission for the cloud",
            "you don't have to ask me every time the cloud does something",
        ] {
            assert_eq!(understand(text), Some(false), "{text}");
        }
        for text in [
            "ask the cloud why it failed",
            "use the cloud",
            "do you ask me before you use the cloud?",
            "ask me about the weather",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
