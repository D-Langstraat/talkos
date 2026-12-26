//! After a change that anybody can see, a word is enough: the change itself says
//! the rest. The whole sentence is there for whoever likes it better.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::settings::AfterAChange;
use crate::t;

/// "You talk too much", "tell me more after a change".
pub(super) fn understand(text: &str) -> Option<AfterAChange> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_matches(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 12 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let part = |any: &[&str]| any.iter().any(|part| low.contains(part));
    // "Talk louder" is about the voice, and "say more about cats" about cats.
    let of_something = has(&["about", "voice", "loud", "louder", "slower", "faster"]);
    let talks = has(&[
        "talk", "talks", "talking", "say", "saying", "chat", "words", "word",
    ]);
    let too_much = has(&["chatty", "wordy", "talkative", "verbose", "longwinded"])
        || talks && part(&["too much", "too many", "so much", "so many"]);
    let less =
        talks && has(&["less", "fewer"]) || part(&["one word is enough", "a word is enough"]);
    if (too_much || less) && !of_something {
        let not_enough = part(&["not chatty enough", "not too", "isn't too"]);
        return (!not_enough).then_some(AfterAChange::AWord);
    }
    let after = part(&["after a change", "after you change", "after each change"])
        || part(&[
            "when you change",
            "when you move",
            "what you changed each time",
        ]);
    let more = has(&["more", "whole", "full", "sentence", "sentences"]);
    let plain = [
        "talk more",
        "say more",
        "talk more please",
        "you can talk more",
    ];
    if !of_something && (after && more || plain.contains(&low)) {
        return Some(AfterAChange::ASentence);
    }
    None
}

impl Reply {
    /// What is enough to say when the change is in plain sight. What isn't,
    /// like a color that nobody can read, comes along in `but`.
    pub(super) fn in_a_word(mut self, word: &str, but: &str) -> Self {
        // It went wrong, and that takes a sentence.
        if self.ok {
            self.word = Some([word, but.trim()].join(" ").trim().to_string());
        }
        self
    }
}

impl Assistant {
    pub(super) fn set_after_a_change(&mut self, how: AfterAChange) -> Reply {
        let mut settings = self.settings.clone();
        settings.paco.after_a_change = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match how {
            AfterAChange::AWord => t!("few_words.a_word"),
            AfterAChange::ASentence => t!("few_words.a_sentence"),
        })
    }

    /// The last thing before an answer goes out.
    pub(super) fn in_few_words(&self, reply: &mut Reply) {
        let Some(word) = reply.word.take() else {
            return;
        };
        if self.settings.paco.after_a_change == AfterAChange::AWord {
            reply.text = word;
            // They see it. Nobody has to hear it too.
            reply.aloud.get_or_insert_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_much_he_says_can_be_asked_for() {
        use AfterAChange::{ASentence, AWord};
        for (says, wanted) in [
            ("you talk too much", Some(AWord)),
            ("Paco, talk less!", Some(AWord)),
            ("you're getting too chatty", Some(AWord)),
            ("use fewer words please", Some(AWord)),
            ("one word is enough", Some(AWord)),
            ("say more after you change something", Some(ASentence)),
            ("whole sentences after a change please", Some(ASentence)),
            ("talk more", Some(ASentence)),
            ("say more about the harbor", None),
            ("talk a bit louder", None),
            ("how many words are in this file", None),
            ("is it too much to ask", None),
        ] {
            assert_eq!(understand(says), wanted, "{says}");
        }
    }
}
