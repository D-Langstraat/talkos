// ============================================================================
// File: talkos-core/src/core/assistant/chat_tool.rs
// Module: Chats (the folder for chats and what is kept)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Start a private chat", "ok go back to normal", "delete my data": the AI
// names what to do and maybe which chat, and this file turns that into the same
// wishes that the sentences give.
//
//   - Who does it: chats.rs opens, shows and deletes, private_chat.rs starts
//     and ends a private one, copying.rs copies, old_chats.rs imports.
//   - Another chat ends the turn. Whoever was asked sits in the old one, so the
//     words of the code are the answer and the AI adds nothing.
//   - "new" in a private chat ends it. That is how they get back to normal.
//   - Deleting asks first, always. For the data about them, this only opens the
//     page with the boxes. The ticks there are theirs.
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Stop, Takes, CHATS};
use super::chats::{self, Which, Wish};
use super::copying;
use super::engine::{Assistant, Session};
use super::everyday::day_before;
use super::intent::Intent;
use super::old_chats;
use super::private_chat;
use super::reply::Reply;
use super::understand::exactly;
use super::with_tools::Ran;
use super::your_boxes::Page;
use crate::t;
use chrono::Local;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const KEPT: &str = "show what is kept";
const DO: &[&str] = &[
    "new",
    "private",
    "show",
    "show all",
    "delete",
    "copy",
    "import",
    KEPT,
    "export",
    "delete data",
];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let which = Takes::Words(|| t!("folders.chats_which"));
    blanks::inputs(&[("do", Takes::OneOf(DO)), ("which", which)], &["do"])
}

// ============================================================================
// Reading the blanks
// ============================================================================

/// Returns which chat is meant: this one, the last one, all, a day, or one that
/// is about something.
fn which_in(input: &Value) -> Option<Which> {
    let said = text(input, "which")?;
    let low = said.to_lowercase();
    let low = low.trim_start_matches("the ").trim_end_matches(" chat");
    let digits: String = low.chars().filter(char::is_ascii_digit).collect();
    let is_a_number = low.trim_start_matches("chat ").parse::<i64>().is_ok();
    Some(match low {
        "this" | "current" | "this one" | "open" => Which::This,
        "last" | "previous" | "last one" | "one before" | "old" => Which::Last,
        "all" | "everything" | "all chats" | "chats" | "every" => Which::All,
        _ if is_a_number => Which::Id(digits.parse().ok()?),
        day => match day_before(day, Local::now().date_naive()) {
            Some(day) => Which::Day(day),
            None => Which::About(said.trim_start_matches("about ").to_string()),
        },
    })
}

/// Whether an order in words is one of the things of this folder. To rename a
/// chat or to open an old one has no blank here.
pub(super) fn is_its(order: &str) -> bool {
    let of_chats = matches!(
        chats::understand(order),
        Some(Wish::List(_) | Wish::Show(_) | Wish::Delete(_))
    );
    let private = matches!(
        private_chat::understand(order),
        Some(private_chat::Wish::Start | private_chat::Wish::End)
    );
    let kept = matches!(
        exactly(order),
        Some(Intent::NewChat | Intent::ShowStores | Intent::Boxes(_))
    );
    let imports = matches!(old_chats::understand(order), Some(old_chats::Wish::Read(_)));
    let copies = copying::understand(order) == Some(copying::Wish::Chat);
    of_chats || private || kept || imports || copies
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "chats".
    pub(super) fn in_chats(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.chats_by_blanks(session, input))
    }

    fn chats_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(CHATS, input, "do", DO)?, "do")?;
        let which = which_in(input);
        if !to_do.starts_with("show") {
            let of = text(input, "which").unwrap_or_default();
            let order = [to_do, " chat ", &of].concat();
            if let Some(waits) = self.waits_for_a_yes(order.trim()) {
                return waits;
            }
        }
        let this_chat = self.conversation;
        let was_private = self.is_private();
        let reply = match to_do {
            "new" if was_private => self.private_chat(private_chat::Wish::End),
            "new" => self.new_chat(),
            "private" => self.private_chat(private_chat::Wish::Start),
            "show all" => self.chats(session, Wish::List(0)),
            "show" => match which.unwrap_or(Which::This) {
                Which::All => self.chats(session, Wish::List(0)),
                which => {
                    self.is_there_such_a_chat(&which)?;
                    self.chats(session, Wish::Show(which))
                }
            },
            "delete" => {
                let which = needed(which, "which")?;
                self.is_there_such_a_chat(&which)?;
                self.chats(session, Wish::Delete(which))
            }
            "copy" => match which {
                None | Some(Which::This) => self.copy(copying::Wish::Chat),
                Some(_) => return Err(blanks::only_can("copy", &["this chat"])),
            },
            "import" => {
                let file = text(input, "which").filter(|name| name.contains('.'));
                let wish = old_chats::Wish::Read(file);
                self.old_chats(session, wish, &mut |_| {})
            }
            KEPT => {
                let kept = self.act(session, Intent::ShowStores, &mut |_| {});
                Reply {
                    menu: self.open_the_boxes(Page::Delete).menu,
                    ..kept
                }
            }
            "export" => self.open_the_boxes(Page::Export),
            _ => self.open_the_boxes(Page::Delete),
        };
        // Into a private chat or out of it is another chat too.
        if self.is_private() != was_private {
            return Ok(super::with_tools::Found::asks(reply));
        }
        self.came_of(session, reply, this_chat).map_err(Stop::Why)
    }

    /// Stops when no chat is like that, with what the newest ones are called.
    fn is_there_such_a_chat(&self, which: &Which) -> Result<(), Stop> {
        let Which::About(what) = which else {
            return Ok(());
        };
        if self.which_chats(which).is_ok() {
            return Ok(());
        }
        let all = self.all_chats();
        let names: Vec<String> = all.iter().map(|chat| self.line(chat).title).collect();
        Err(blanks::not_there(what, &names))
    }
}

// END OF FILE
