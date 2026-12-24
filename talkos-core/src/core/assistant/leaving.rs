//! A chat that was deleted without asking first. For a few seconds it can
//! still come back, and then it is gone from everywhere, also when TalkOS
//! stops in between.

use crate::t;
use std::path::PathBuf;

use chrono::Local;
use serde::{Deserialize, Serialize};

use super::chats::Doomed;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::stores;

/// How long "undo" works.
const SECONDS: i64 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Leaving {
    id: i64,
    since: i64,
    /// It was the one going on.
    open: bool,
}

fn file() -> PathBuf {
    stores::at("leaving.json")
}

fn all() -> Vec<Leaving> {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(all: &[Leaving]) -> Result<(), String> {
    if all.is_empty() {
        return match std::fs::remove_file(file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let text = serde_json::to_string(all).map_err(|e| e.to_string())?;
    std::fs::write(file(), text).map_err(|e| e.to_string())
}

/// The chats that are on their way out, which no list shows any more.
pub(super) fn ids() -> Vec<i64> {
    all().iter().map(|chat| chat.id).collect()
}

impl Assistant {
    /// Out of sight at once, and really gone a little later.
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

    /// "Undo", in time.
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

    /// Delete for real what has waited long enough. `now` doesn't wait: after
    /// a restart nobody sees the undo button any more.
    pub fn finish_leaving(&mut self, now: bool) {
        let waiting = all();
        if waiting.is_empty() {
            return;
        }
        let clock = Local::now().timestamp();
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
