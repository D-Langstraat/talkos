//! Pictures that are said something with: they stand above the typing line,
//! and stay in the chat beside the words.

use super::dropped::{self, place_of};
use super::engine::{looks_secret, Assistant, OnProgress, Session};
use super::pictures;
use super::reply::{InSight, Reply};
use crate::core::chat_pictures;
use crate::t;
use std::path::PathBuf;

/// More than these, and each of them gets too little of a look.
pub const AT_MOST: usize = 4;

impl Assistant {
    /// Something said with pictures beside it. Without words he asks what to
    /// do with them.
    pub fn handle_with(
        &mut self,
        session: &mut Session,
        brought: &[String],
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let is_a_picture = |path: &PathBuf| pictures::is_one(path) && path.is_file();
        let found = brought.iter().filter_map(|one| place_of(one));
        let mut found: Vec<PathBuf> = found.filter(|path| path.exists()).collect();
        // Other files come along from the taco, and those are only named.
        found.truncate(match found.iter().all(is_a_picture) {
            true => AT_MOST,
            false => dropped::AT_MOST,
        });
        if found.is_empty() {
            return self.handle(session, text, progress);
        }
        let pictures: Vec<PathBuf> = found
            .iter()
            .filter(|one| is_a_picture(one))
            .cloned()
            .collect();
        self.brought = self.to_stay_in_the_chat(&pictures[..pictures.len().min(AT_MOST)]);
        if text.trim().is_empty() {
            let all = found.iter().map(|one| one.to_string_lossy().into_owned());
            let reply = self.is_here(session, &all.collect::<Vec<_>>());
            self.brought.clear();
            return reply;
        }
        // The words are about these, and no answer to what was asked before.
        session.pending = None;
        session.choices.clear();
        session.asked_to_pick = false;
        for path in found.iter().rev() {
            self.at_hand.note(path);
        }
        self.at_hand.is_new();
        self.lies_here(found, self.asked_so_far + 1);
        self.with_words = true;
        let reply = self.handle(session, text, progress);
        self.with_words = false;
        self.brought.clear();
        reply
    }

    /// The copies that belong to the chat. A private chat writes nothing down,
    /// and what is closed to him isn't copied either.
    fn to_stay_in_the_chat(&self, found: &[PathBuf]) -> Vec<InSight> {
        let open = |path: &&PathBuf| self.shut_out(path, true).is_none() && !looks_secret(path);
        let kept = |path: &PathBuf| {
            let copy = (!self.is_private())
                .then(|| pictures::small_file(path, chat_pictures::WIDE))
                .flatten();
            match copy.map(|copy| chat_pictures::keep(&copy)) {
                Some(Ok(copy)) => copy,
                Some(Err(e)) => {
                    self.log("WARN", &format!("a picture isn't kept: {e}"));
                    path.clone()
                }
                None => path.clone(),
            }
        };
        let all = found.iter().filter(open).map(|path| InSight {
            path: kept(path).to_string_lossy().into_owned(),
            what: t!("pictures.you_showed").to_string(),
        });
        all.collect()
    }

    /// Copies that no chat has any more go, once at the start.
    pub fn sweep_pictures(&self) {
        match self.parts.memory.chat_pictures(None) {
            Ok(all) => chat_pictures::sweep(&all.into_iter().collect()),
            Err(e) => self.log("WARN", &format!("the pictures weren't looked through: {e}")),
        }
    }

    /// The last ones in this chat, for "the picture" long after.
    pub(super) fn last_brought(&self) -> Vec<PathBuf> {
        let mut turns = self.turns.iter().rev();
        let last = turns.find(|turn| turn.role == "user" && !turn.things.pictures.is_empty());
        let pictures = last.map_or(&[][..], |turn| &turn.things.pictures[..]);
        let paths = pictures.iter().map(|one| PathBuf::from(&one.path));
        paths.filter(|path| path.is_file()).collect()
    }
}
