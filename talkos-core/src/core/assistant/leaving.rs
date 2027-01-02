// ============================================================================
// File: talkos-core/src/core/assistant/leaving.rs
// Module: Deleted Chats on Their Way Out
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A chat that was deleted without asking first. For a few seconds it can
// still come back, and then it is gone from everywhere, also when TalkOS
// stops in between.
//
//   - How: the chat is only noted in leaving.json at first, and the list of
//     chats leaves out what is noted there. The service calls
//     `finish_leaving` every few seconds, and that deletes it for real.
//   - After a restart: the note is on the disk, so the service finishes the
//     job when it starts.
// ============================================================================

use super::chats::Doomed;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::{keep, stores};
use crate::t;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How many seconds "undo" works.
const SECONDS: i64 = 10;

/// One deleted chat that is not gone yet, as it is written in the file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Leaving {
    /// The number of the chat in the database.
    id: i64,
    /// When it was deleted, in seconds since 1970.
    since: i64,
    /// It was the one going on.
    open: bool,
}

/// Returns the path of the file that notes the leaving chats.
fn file() -> PathBuf {
    stores::at("leaving.json")
}

/// Returns the chats that are noted, the last deleted one at the end.
fn all() -> Vec<Leaving> {
    keep::read(&file())
}

/// Writes the list down, or removes the file when `all` is empty. A file that
/// is missing already counts as removed. Otherwise the error is returned as
/// text.
fn save(all: &[Leaving]) -> Result<(), String> {
    if all.is_empty() {
        return match std::fs::remove_file(file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let text = serde_json::to_string(all).map_err(|e| e.to_string())?;
    keep::write_ours(&file(), text)
}

/// Returns the numbers of the chats that are on their way out. No list shows
/// them any more.
pub(super) fn ids() -> Vec<i64> {
    all().iter().map(|chat| chat.id).collect()
}

impl Assistant {
    /// Takes the chat `id` out of sight at once. It is really gone a little
    /// later. Returns an answer with a button to bring it back, or what went
    /// wrong. If it was the open chat, a new one begins.
    pub(super) fn let_go(&mut self, id: i64) -> Reply {
        let open = self.conversation == Some(id);
        // Behind a private chat, there is nothing left to go back to.
        if let Some(before) = &mut self.private {
            before.forget(&[id]);
        }
        let mut leaving = all();
        leaving.push(Leaving {
            id,
            since: Local::now().timestamp(),
            open,
        });
        if let Err(e) = save(&leaving) {
            return Reply::sorry(t!("leaving.i_couldnt_delete_it", e = e));
        }
        if open {
            self.new_chat();
        }
        Reply::say(t!("leaving.deleted_you_have_a_few_seconds"))
            .choice(t!("leaving.undo"), "bring that chat back")
            .choice(t!("leaving.all_chats"), "show my chats")
            .choice(
                t!("leaving.ask_me_first_again"),
                "ask before deleting chats",
            )
    }

    /// Brings back the chat that was deleted last, for an "undo" in time.
    ///
    /// Returns None when no chat is waiting, so that "undo" can be about
    /// something else. The chat is opened again if it was open before and no
    /// private chat is going on. Otherwise it is only back in the list.
    pub(super) fn bring_back(&mut self) -> Option<Reply> {
        let mut leaving = all();
        let last = leaving.pop()?;
        if let Err(e) = save(&leaving) {
            return Some(Reply::sorry(t!("leaving.i_couldnt_bring_it_back", e = e)));
        }
        if last.open
            && !self.is_private()
            && self.parts.memory.switch_to_conversation(last.id).is_ok()
        {
            self.conversation = Some(last.id);
            self.load_conversation();
            let mut reply = Reply::say(t!("leaving.here_it_is_again"));
            reply.talk = Some(self.this_chat());
            return Some(reply);
        }
        Some(
            Reply::say(t!("leaving.its_back_in_the_list"))
                .choice(t!("leaving.all_chats"), "show my chats"),
        )
    }

    /// Deletes for real what has waited long enough. With `now` nothing has to
    /// wait: after a restart nobody sees the undo button any more. If deleting
    /// fails, the chats stay noted and the next call tries again.
    pub fn finish_leaving(&mut self, now: bool) {
        let waiting = all();
        if waiting.is_empty() {
            return;
        }
        let clock = Local::now().timestamp();
        // A time before `since` means that the clock was set back. Then the
        // chat goes too, or it could wait for hours.
        let (go, stay): (Vec<Leaving>, Vec<Leaving>) = waiting
            .into_iter()
            .partition(|chat| now || !(0..SECONDS).contains(&(clock - chat.since)));
        if go.is_empty() {
            return;
        }
        let doomed = Doomed::of(go.iter().map(|chat| chat.id).collect());
        match self.really_delete(&doomed, false) {
            Ok(()) => {
                if let Err(e) = save(&stay) {
                    self.log("WARN", &format!("a deleted chat is still noted: {e}"));
                }
            }
            Err(e) => self.log("WARN", &format!("a chat isn't deleted yet: {e}")),
        }
    }
}

// END OF FILE
