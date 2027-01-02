// ============================================================================
// File: talkos-core/src/core/assistant/own_calls.rs
// Module: Own Calls (what our code did, in the chat of the AI)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Some lines never reach the AI: a phrase they taught, a button, "undo that".
// Our code does those at once. In the chat they stand the same way as what the
// AI did itself: the tool, the blanks, and what came of it.
//
//   - Why: a chat that only says "open the notes" and "Opened." teaches a model
//     that saying so is all there is to it. Then it says "Closed." to the next
//     line and does nothing.
//   - How it fits in: `handle` in engine.rs asks here after each answer that no
//     AI gave, and the answer keeps the call like any other (`Reply::used`).
//   - Limit: only an order that one of the tools could have done the same way
//     has a call. For any other the chat has the words alone, as before.
// ============================================================================

use super::blanks::{LISTS, MUSIC, PLANS, UNDO, WINDOWS};
use super::by_name;
use super::desktop_words::{self, Deed, Which as Desk};
use super::engine::Assistant;
use super::everyday::{self, Everyday};
use super::intent::Intent;
use super::players::{self, OnTheLine};
use super::playing::{self, Wish as Plays};
use super::reply::Reply;
use super::schedule::{self, Asks, Which as Plan};
use super::suggest;
use super::timer::{self, Which as Timer, Wish as Timed};
use super::understand::exactly;
use super::windows::{Move, Order, Which as Window};
use super::with_tools::{Used, CHANGE_SETTING, DO_IT, OPEN};
use super::workspaces::{self, To};
use crate::core::desktop::{PowerAction, SystemAction};
use crate::core::timers::Kind;
use crate::core::undo::PutBack;
use crate::t;
use chrono::Duration;
use serde_json::{json, Value};

/// A tool and what stands in its blanks.
type Call = (&'static str, Value);

/// Reads an order in words into the blanks of one folder.
type Blanks = fn(&str) -> Option<Value>;

// ============================================================================
// Internal Helpers: One for Each Tool
// ============================================================================

/// "Close firefox", "go to desktop 2", "move my mail to desktop 3".
fn of_windows(order: &str) -> Option<Value> {
    let window = |which: &Window| match which {
        Window::Named(name) => Some(name.clone()),
        Window::This => Some(String::new()),
        _ => None,
    };
    let blanks = |to_do: &str, what: &str| match what.is_empty() {
        true => json!({ "do": to_do }),
        false => json!({ "do": to_do, "what": what }),
    };
    match exactly(order) {
        Some(Intent::Power(PowerAction::Lock)) => return Some(json!({ "do": "lock screen" })),
        Some(Intent::ShowWindows) => return Some(json!({ "do": "show" })),
        Some(Intent::ToWindow(name)) => return Some(blanks("go to", &name)),
        Some(Intent::Windows(Order::Do(action, which))) => {
            let to_do = match action {
                Move::Close => "close",
                Move::Left => "left half",
                Move::Right => "right half",
                Move::Maximize => "full screen",
                _ => return None,
            };
            return Some(blanks(to_do, &window(&which)?));
        }
        _ => {}
    }
    if let Some(wish) = workspaces::understand(order) {
        let to = match wish.to {
            To::Number(number) => number.to_string(),
            To::Here => "here".to_string(),
            To::Other => "other".to_string(),
            To::Next => "next".to_string(),
            To::Previous => "previous".to_string(),
            To::New => "new".to_string(),
        };
        let mut all = blanks("move to desktop", &wish.window.unwrap_or_default());
        all["to"] = json!(to);
        return Some(all);
    }
    let desk = |which: Desk| match which {
        Desk::Number(number) => Some(["desktop ", &number.to_string()].concat()),
        Desk::Named(name) => Some(name),
        _ => None,
    };
    match desktop_words::understand(order, &[])? {
        Deed::List => Some(json!({ "do": "show" })),
        Deed::Go(which) => Some(blanks("go to", &desk(which)?)),
        Deed::Open { what, on, .. } => {
            let [what] = what.as_slice() else {
                return None;
            };
            Some(json!({ "do": "open on desktop", "what": what, "to": desk(on)? }))
        }
        _ => None,
    }
}

/// "Next song", "pause the music", "play the harbor song".
fn of_music(order: &str) -> Option<Value> {
    let to_do = match (exactly(order), players::on_the_line(order)) {
        (Some(Intent::System(SystemAction::Playing(true))), _) => "go on",
        (Some(Intent::System(SystemAction::Playing(false))), _) => "pause",
        (Some(Intent::System(SystemAction::NextTrack)), _) => "next",
        (_, Some(OnTheLine::Mute(true))) => "mute",
        (_, Some(OnTheLine::Mute(false))) => "unmute",
        _ if matches!(players::understand(order), Some((players::Wish::Close, _))) => {
            "close player"
        }
        _ => "play",
    };
    if to_do != "play" {
        return Some(json!({ "do": to_do }));
    }
    let what = match playing::understand(order) {
        Some(Plays::Play(play)) if play.sure => play.name,
        _ if suggest::any_of(order).is_some() => "random".to_string(),
        _ => return None,
    };
    Some(json!({ "do": "play", "what": what }))
}

/// "Cancel plan 3", "set a rice timer for 10 minutes".
fn of_plans(order: &str) -> Option<Value> {
    match schedule::about_plans(order) {
        Some(Asks::Show) => return Some(json!({ "do": "show" })),
        Some(Asks::Cancel(Plan::Number(id))) => {
            let number = t!("folders.plan_number", id = id);
            return Some(json!({ "do": "cancel", "number": number }));
        }
        _ => {}
    }
    match timer::understand(order, &[], false)? {
        Timed::Stop(Timer::Number(id)) => {
            let number = t!("folders.timer_number", id = id);
            Some(json!({ "do": "cancel", "number": number }))
        }
        Timed::Start {
            kind: Kind::Timer,
            length: Some(length),
            name,
        } => {
            let when = timer::in_words(Duration::seconds(length));
            let mut all = json!({ "do": "new", "what": "timer", "when": when });
            if !name.is_empty() {
                all["about"] = json!(name);
            }
            Some(all)
        }
        _ => None,
    }
}

/// "Add milk to my shopping list", "show my party list".
fn of_lists(order: &str) -> Option<Value> {
    match everyday::understand(order)? {
        Everyday::AddToList {
            list, items, new, ..
        } => {
            let to_do = if new { "new list" } else { "add" };
            Some(json!({ "do": to_do, "list": list, "items": items.join(", ") }))
        }
        Everyday::OffTheList { list, item } => {
            Some(json!({ "do": "take off", "list": list, "items": item }))
        }
        Everyday::ShowList(list) => Some(json!({ "do": "show", "list": list })),
        _ => None,
    }
}

/// "Undo that", "put the wallpaper back".
fn of_undo(order: &str) -> Option<Value> {
    match exactly(order)? {
        Intent::PutBack(PutBack::Last) => Some(json!({ "what": "" })),
        Intent::PutBack(PutBack::About(what)) => Some(json!({ "what": what })),
        _ => None,
    }
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Returns what the AI would have called for an order that our code did, or
    /// None when no tool does it the same way.
    fn as_a_call(&self, order: &str) -> Option<Call> {
        let folders: [(&str, Blanks); 5] = [
            (UNDO, of_undo),
            (PLANS, of_plans),
            (MUSIC, of_music),
            (LISTS, of_lists),
            (WINDOWS, of_windows),
        ];
        let folder = self.folder_by_its_words(order);
        if let Some(name) = folder {
            let (name, blanks) = folders.into_iter().find(|(one, _)| *one == name)?;
            return Some((name, blanks(order)?));
        }
        match exactly(order) {
            Some(Intent::Open(what)) => return Some((OPEN, json!({ "what": what }))),
            // A sum is no deed.
            Some(Intent::Calculate(_)) => return None,
            // What is forgotten would stand here again.
            Some(Intent::Forget(_) | Intent::ForgetFolder(_)) => return None,
            Some(intent) => {
                if let Some(input) = by_name::as_a_setting(&intent, order) {
                    return Some((CHANGE_SETTING, input));
                }
            }
            None => {}
        }
        let known = self.knows(order);
        known.then(|| (DO_IT, json!({ "order": order })))
    }

    /// Returns what our code just did without the AI, the way a call of the AI is
    /// kept. Empty when it only said something, or asks first.
    pub(super) fn done_by_our_code(&self, order: &str, reply: &Reply) -> Vec<Used> {
        if reply.asks || reply.missed || reply.text.trim().is_empty() {
            return Vec::new();
        }
        let Some((name, input)) = self.as_a_call(order) else {
            return Vec::new();
        };
        let result = match reply.ok {
            true => t!("tools.done", said = reply.text),
            false => t!("tools.cant", why = reply.text),
        };
        vec![Used {
            name: name.to_string(),
            input,
            result,
            went_well: reply.ok,
            pages: Vec::new(),
        }]
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Each order in words comes out as the blanks that the AI would fill in.
    #[test]
    fn an_order_has_its_blanks() {
        for (read, order, is) in [
            (
                of_windows as fn(&str) -> Option<Value>,
                "close firefox",
                json!({ "do": "close", "what": "firefox" }),
            ),
            (
                of_windows,
                "move firefox to desktop 3",
                json!({ "do": "move to desktop", "what": "firefox", "to": "3" }),
            ),
            (
                of_windows,
                "lock the screen",
                json!({ "do": "lock screen" }),
            ),
            (of_music, "next song", json!({ "do": "next" })),
            (of_music, "pause the music", json!({ "do": "pause" })),
            (
                of_plans,
                "cancel plan 3",
                json!({ "do": "cancel", "number": "plan 3" }),
            ),
            (
                of_plans,
                "set a rice timer for 10 minutes",
                json!({ "do": "new", "what": "timer", "when": "10 minutes", "about": "rice" }),
            ),
            (
                of_lists,
                "add milk to my shopping list",
                json!({ "do": "add", "list": "shopping", "items": "milk" }),
            ),
            (of_undo, "undo that", json!({ "what": "" })),
        ] {
            assert_eq!(read(order), Some(is), "{order}");
        }
        let louder = exactly("set the volume to 40%").unwrap();
        let input = by_name::as_a_setting(&louder, "set the volume to 40%");
        assert_eq!(input, Some(json!({ "setting": "volume", "to": "40" })));
    }
}

// END OF FILE
