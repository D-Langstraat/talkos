//! One word is no reason to act.
//!
//! "Put a star on my music folder" has a folder in it, and nobody wants to see
//! that folder open. Whichever step came to the idea, this is asked right
//! before something opens: whether the sentence that has its name wants it
//! open, or wants something else with it. Then nothing opens. The words that
//! speak against it go to the log, the sentence is read once more as a whole,
//! and when nothing here is for it, they are asked.

use super::desktop_words;
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use super::sense;
use super::slips;
use crate::t;
use std::path::Path;

impl Assistant {
    /// Asked right before `name` would open.
    pub(super) fn speaks_against(&mut self, name: &str, target: Option<&str>) -> bool {
        let Some(said) = &self.whole else {
            return false;
        };
        // What was just made may be shown, and a file has steps of its own.
        let a_file = target.is_some_and(|target| Path::new(target).is_file());
        if a_file || self.made.is_some() {
            return false;
        }
        let low = said.to_lowercase();
        let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
        let about = name.to_lowercase();
        let grabbed = about
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.len() > 2 && !["your", "the", "folder"].contains(word))
            .any(|word| words.contains(&word));
        if !grabbed {
            return false;
        }
        // Nobody looks up "firefox on my second desktop" on the web.
        let wants_a_search = [
            "search", "google", "look", "find", "web", "online", "internet",
        ];
        let searched =
            about.starts_with("a web search") && !words.iter().any(|w| wants_a_search.contains(w));
        let against = match words
            .iter()
            .find(|w| searched && desktop_words::is_space(w))
        {
            Some(space) => vec![space.to_string()],
            None => {
                // A slip like "plese" speaks against nothing.
                let mended = slips::likeliest(said);
                sense::against_opening(mended.as_deref().unwrap_or(said), name)
            }
        };
        if against.is_empty() {
            return false;
        }
        self.log(
            "INFO",
            &format!("{name} stays closed, left over: {}", against.join(" ")),
        );
        self.stays_closed = Some(name.to_string());
        true
    }

    /// Nothing opened, because they want something else with it.
    pub(super) fn wants_something_with_it(
        &mut self,
        session: &mut Session,
        text: &str,
        name: &str,
        progress: OnProgress,
    ) -> Reply {
        session.pending = None;
        self.hunch = None;
        self.acted = None;
        self.stood_for = None;
        self.ran.borrow_mut().clear();
        let read = self.as_understood_by_model(session, text, progress);
        if let (Some(reply), None) = (read, self.stays_closed.take()) {
            return reply;
        }
        session.pending = None;
        self.stood_for = None;
        let bare = name.strip_prefix("your ").unwrap_or(name);
        Reply::ask_back(t!("whole.what_with_it", name = name))
            .choice(t!("whole.open_it"), format!("open {bare}"))
    }
}
