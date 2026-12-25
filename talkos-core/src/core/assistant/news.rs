//! What came with this version, told by TalkOS itself, and mentioned once
//! after an update.

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const KEY: &str = "version that said hello";

pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 12 {
        return false;
    }
    if ["whats new", "what is new", "release notes", "changelog"]
        .contains(&words.join(" ").as_str())
    {
        return true;
    }
    let him = has(&["you", "your", "talkos", "paco", "version"]);
    let new = has(&[
        "new",
        "changed",
        "different",
        "added",
        "changelog",
        "notes",
        "newest",
    ]);
    let asks = has(&["what", "whats", "anything", "show", "tell", "which"]);
    // What changed on the computer, and what someone wants changed, is not it.
    him && new
        && asks
        && !has(&[
            "computer", "chat", "chats", "since", "file", "files", "settings", "do", "have",
            "about", "know", "name",
        ])
        && (has(&["version", "update", "updated", "talkos", "release"]) || words.len() <= 5)
}

impl Assistant {
    pub(super) fn whats_new(&self) -> Reply {
        let lines = [
            t!("news.away"),
            t!("news.changed"),
            t!("news.sends"),
            t!("news.timer"),
            t!("news.finish"),
            t!("news.layout"),
            t!("news.dropped"),
            t!("news.shortcuts"),
            t!("news.signs_in"),
        ];
        Reply::say(t!("news.in_this_version", version = VERSION))
            .details(lines.join("\n"))
            .choice(
                t!("news.try_changed"),
                "what changed on this computer since yesterday",
            )
            .choice(
                t!("news.try_sends"),
                "what does this computer send out about me",
            )
    }

    /// For the hello, once after an update.
    pub(super) fn is_new_since_the_update(&self) -> Option<String> {
        let kept = self.parts.memory.get_value(KEY).ok()?;
        let known = kept.as_deref() == Some(VERSION);
        if known || self.is_private() || !self.said_hello_with_this_version() {
            return None;
        }
        self.said_its_new.set(true);
        self.in_the_hello.set(None);
        Some(t!("news.i_am_new", version = VERSION))
    }

    pub(super) fn said_hello_with_this_version(&self) -> bool {
        self.parts.memory.set(KEY, VERSION).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_what_came_with_it() {
        for text in [
            "what's new?",
            "what's new in this version of talkos?",
            "what changed in the new version",
            "show me your release notes",
        ] {
            assert!(understand(text), "{text}");
        }
        for text in [
            "what's new on this computer since monday",
            "what do you know about me",
            "do you have a new name",
            "what changed since tuesday",
            "make a new version of this file",
        ] {
            assert!(!understand(text), "{text}");
        }
    }
}
