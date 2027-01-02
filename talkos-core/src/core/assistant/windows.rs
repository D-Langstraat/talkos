// ============================================================================
// File: talkos-core/src/core/assistant/windows.rs
// Module: Open Windows (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works with open windows by name: show, minimize, maximize, close, stop by
// force and put them side by side.
//
//   - How: GNOME lets no program touch another's windows, so the TalkOS
//     extension does it, from a fixed list of actions. This file only builds
//     the D-Bus calls to it and reads its answers.
//   - Closing asks the app, which can still ask about unsaved work.
//   - Stopping an app by force is separate and always asks first.
//   - Limit: without the extension there is no list of windows, and the
//     reply says that they can not be reached.
// ============================================================================

use crate::t;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::open_parts;
use super::reply::Reply;
use super::voice;
use crate::core::desktop::apps::{self, Found};
use crate::core::desktop::spoken_key;
use crate::core::text::shorten;

/// What to do with a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Move {
    Minimize,
    Maximize,
    Left,
    Right,
    /// Where it was before it was maximized or moved.
    Back,
    Close,
    /// Stop an app that doesn't answer.
    Force,
}

impl Move {
    /// Returns the word that the extension knows this action by.
    fn name(self) -> &'static str {
        match self {
            Move::Minimize => "minimize",
            Move::Maximize => "maximize",
            Move::Left => "left",
            Move::Right => "right",
            Move::Back => "back",
            Move::Close => "close",
            Move::Force => "force",
        }
    }
}

/// Which windows someone means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Which {
    /// By app or title.
    Named(String),
    /// The one used last.
    This,
    All,
    AllBut(String),
}

/// What was asked for: one action on some windows, or two windows (left, right)
/// beside each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Order {
    Do(Move, Which),
    SideBySide(String, String),
}

/// One open window, as the extension lists it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Window {
    pub(super) id: u64,
    pub(super) app: String,
    pub(super) title: String,
    hidden: bool,
    /// On another desktop than the one they look at.
    elsewhere: bool,
}

impl Window {
    /// Returns true if the window is on the screen, so not minimized.
    pub(super) fn is_showing(&self) -> bool {
        !self.hidden
    }

    /// Before their eyes, as far as other windows let it.
    pub(super) fn is_in_sight(&self) -> bool {
        !self.hidden && !self.elsewhere
    }

    /// "Files: Home", without saying the app twice.
    pub(super) fn label(&self) -> String {
        if self.title.contains(&self.app) || self.app.is_empty() {
            shorten(&self.title, 60)
        } else {
            shorten(&format!("{}: {}", self.app, self.title), 60)
        }
    }
}

/// Builds the shell command that calls one method of the TalkOS extension over
/// D-Bus.
///
/// `method` is the name of the method. `rest` is added after the key as it is,
/// so it starts with a space, and text from a person has to be quoted by the
/// caller.
pub(super) fn call(method: &str, rest: &str) -> String {
    // The extension only listens to a caller that knows its key. The shell
    // reads the key from the file when the command runs, so the key itself is
    // never part of the command text.
    format!(
        "key=\"$(cat \"$XDG_RUNTIME_DIR/talkos-desktop-key\")\" && gdbus call --session \
         --timeout 5 --dest org.talkos.Desktop --object-path /org/talkos/Desktop \
         --method org.talkos.Desktop.{method} \"$key\"{rest}"
    )
}

/// A call to the desktop without the key, for showing. Everything else stays
/// as it ran.
pub(super) fn in_short(command: &str) -> String {
    match command.split_once("org.talkos.Desktop.") {
        Some((_, rest)) if command.starts_with("key=") => {
            format!("org.talkos.Desktop.{}", rest.replacen(" \"$key\"", "", 1))
        }
        _ => command.to_string(),
    }
}

/// Returns the command that brings the TalkOS window to the front. The
/// command answers true when the window wasn't there yet.
pub fn front_command() -> String {
    place_command("front")
}

/// Returns the command that does something with the window of TalkOS itself.
/// `how` is a word that the extension knows, like "front" or "settings".
pub fn place_command(how: &str) -> String {
    call("Place", &format!(" {how}"))
}

/// Returns whether the TalkOS extension runs. Its key file is there for as
/// long as it does.
pub fn extension_runs() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| {
        std::path::Path::new(&dir)
            .join("talkos-desktop-key")
            .exists()
    })
}

/// Returns the command that lists the open windows. When it works, that also
/// shows that the extension runs.
pub fn list_command() -> String {
    call("Windows", "")
}

/// Returns the command that does `action` with the window `id`. `action` is a
/// name from `Move::name`, or "show".
pub(super) fn act_command(id: u64, action: &str) -> String {
    call("Act", &format!(" {id} {action}"))
}

// ============================================================================
// Public API: Orders for Windows
// ============================================================================

impl Assistant {
    /// Open windows, the last used first. Empty when the desktop won't say.
    pub(super) fn windows(&self) -> Vec<Window> {
        if !self.parts.desktop.has_preferences() {
            return Vec::new();
        }
        let outcome = self.look_up(&list_command());
        if !outcome.success() {
            return Vec::new();
        }
        read_windows(&outcome.stdout)
    }

    /// Does `action` with the window `id` and returns whether the extension did
    /// it. It answers "false" when it could not.
    pub(super) fn act_on(&self, id: u64, action: &str) -> bool {
        let outcome = self.run_quietly(&act_command(id, action));
        outcome.success() && !outcome.stdout.contains("false")
    }

    /// Answers "which windows are open?" with a button for each, or says that
    /// there are none.
    pub(super) fn show_windows(&mut self) -> Reply {
        let open = self.windows();
        if open.is_empty() {
            return Reply::say(t!("windows.i_see_no_open_windows"));
        }
        which_one(&open, |id| format!("show window {id}"))
    }

    /// Brings the window that `said` means to the front. Returns None if there
    /// is no such window or it didn't listen, so the caller can try something
    /// else.
    pub(super) fn switch_window(&mut self, said: &str) -> Option<Reply> {
        let open = self.windows();
        let window = self.named(&open, said).into_iter().next()?;
        self.act_on(window.id, "show")
            .then(|| Reply::say(t!("windows.heres", app = window.app)).stepping_aside())
    }

    /// The windows someone means by a name: a number from a list, an app, an
    /// app by its everyday name ("the browser"), or words in a title.
    ///
    /// The four ways are tried in this order, and the first that finds anything
    /// wins. The list is empty when nothing fits.
    pub(super) fn named<'w>(&self, open: &'w [Window], said: &str) -> Vec<&'w Window> {
        let lower = said.to_lowercase();
        let fits = |test: &dyn Fn(&Window) -> bool| -> Vec<&'w Window> {
            open.iter().filter(|w| test(w)).collect()
        };
        let mut found = fits(&|w| lower == format!("window {}", w.id));
        if found.is_empty() {
            found = fits(&|w| w.app.to_lowercase().contains(&lower));
        }
        if found.is_empty() {
            if let Found::One(app) = apps::find(&(self.parts.apps)(), said) {
                found = fits(&|w| w.app == app.name);
            }
        }
        if found.is_empty() {
            found = fits(&|w| w.title.to_lowercase().contains(&lower));
        }
        found
    }

    /// Carries out an order for windows and returns what to tell the person.
    ///
    /// Special cases come first: a media player, the window of TalkOS itself,
    /// and an app that isn't open yet. Closing several windows and stopping by
    /// force don't happen here. They leave a question in `session.pending`, and
    /// the action follows after a yes.
    pub(super) fn order_windows(
        &mut self,
        session: &mut Session,
        order: Order,
        progress: OnProgress,
    ) -> Reply {
        // A player goes on without its window, so it is asked to leave.
        if let Order::Do(Move::Close | Move::Force, Which::Named(said)) = &order {
            if let Some(reply) = self.close_player(said) {
                return reply;
            }
        }
        let open = self.windows();
        if let Order::Do(action, which) = &order {
            if self.is_my_window(which, &open) {
                return self.with_my_window(*action);
            }
        }
        if let Order::Do(Move::Close | Move::Force, Which::Named(said)) = &order {
            if self.named(&open, said).is_empty() {
                if let Some(reply) = self.quit_without_a_window(session, said, progress) {
                    return reply;
                }
            }
        }
        // It has to be open before it can go somewhere.
        if let Order::Do(to @ (Move::Left | Move::Right | Move::Maximize), Which::Named(said)) =
            &order
        {
            if self.named(&open, said).is_empty() {
                if let Some(reply) = self.open_it_there(said, *to) {
                    return reply;
                }
            }
        }
        if open.is_empty() {
            let all = matches!(&order, Order::Do(_, Which::All | Which::AllBut(_)));
            return if self.look_up(&list_command()).success() && all {
                Reply::say(t!("windows.theres_nothing_else_open"))
            } else if self.look_up(&list_command()).success() {
                Reply::say(t!("windows.only_me"))
                    .choice(t!("windows.as_big_as_it_goes"), "maximize yourself")
                    .choice(t!("windows.to_the_left"), "snap to the left")
                    .choice(t!("windows.out_of_the_way"), "minimize yourself")
            } else {
                Reply::sorry(t!("windows.i_cant_reach_the_windows_on"))
            };
        }
        let (action, which) = match order {
            Order::Do(action, which) => (action, which),
            Order::SideBySide(left, right) => return self.side_by_side(&open, &left, &right),
        };
        let chosen: Vec<&Window> = match &which {
            Which::Named(said) => self.named(&open, said),
            Which::This => open.iter().find(|w| !w.hidden).into_iter().collect(),
            Which::All => open.iter().collect(),
            Which::AllBut(said) => {
                let keep: Vec<u64> = self.named(&open, said).iter().map(|w| w.id).collect();
                if keep.is_empty() {
                    return Reply::sorry(t!("windows.i_see_no_window_for_so", said = said));
                }
                open.iter().filter(|w| !keep.contains(&w.id)).collect()
            }
        };
        if chosen.is_empty() {
            return match which {
                Which::Named(said) => {
                    Reply::sorry(t!("windows.i_see_no_open_window_for", said = said))
                }
                _ => Reply::say(t!("windows.theres_nothing_else_open")),
            };
        }
        let several = chosen.len() > 1;
        let named = matches!(which, Which::Named(_));
        let ids: Vec<u64> = chosen.iter().map(|w| w.id).collect();
        match action {
            Move::Close if several && named => {
                let mut reply =
                    which_one(chosen.iter().copied(), |id| format!("close window {id}"));
                session.pending = Some(Pending::Windows { ids, action });
                reply.text = t!(
                    "windows.there_are_of_those_which_one",
                    chosen = chosen.len()
                );
                reply.choice(t!("windows.all_of_them"), "yes")
            }
            Move::Close if several => {
                let list: Vec<String> = chosen.iter().map(|w| w.label()).collect();
                let count = chosen.len();
                session.pending = Some(Pending::Windows { ids, action });
                Reply::ask(
                    t!("windows.close_these_an_app_with_unsaved", count = count),
                    "yes",
                )
                .details(list.join("\n"))
            }
            Move::Force => {
                let name = chosen[0].app.clone();
                session.pending = Some(Pending::Windows { ids, action });
                Reply::ask(
                    t!("windows.stop_by_force_anything_you_havent", name = name),
                    "yes",
                )
            }
            Move::Close => self.finish_windows(&ids, action),
            // One window can only be in one place.
            Move::Left | Move::Right | Move::Maximize | Move::Back => {
                self.finish_windows(&ids[..1], action)
            }
            Move::Minimize => {
                let shown: Vec<u64> = chosen.iter().filter(|w| !w.hidden).map(|w| w.id).collect();
                self.finish_windows(&shown, action)
            }
        }
    }

    /// Returns whether the order is about the window of TalkOS itself.
    ///
    /// "This window", typed here, is the one it is typed in. "The terminal" is
    /// this one when no other is open.
    fn is_my_window(&self, which: &Which, open: &[Window]) -> bool {
        match which {
            Which::This => true,
            Which::Named(said) if ["terminal", "the terminal"].contains(&said.as_str()) => {
                self.named(open, "terminal").is_empty()
            }
            Which::Named(said) => super::place::is_itself(said),
            Which::All | Which::AllBut(_) => false,
        }
    }

    /// Does `action` with the window of TalkOS itself and returns the reply. To
    /// close it only hides it, so the reply names the key that brings it back.
    pub(super) fn with_my_window(&mut self, action: Move) -> Reply {
        let how = match action {
            Move::Maximize => "whole",
            Move::Left => "left",
            Move::Right => "right",
            Move::Back => "as-it-was",
            // It goes on working, and the key brings it back.
            Move::Minimize | Move::Close | Move::Force => {
                // On a desktop of its own "away" goes to another one. Here
                // they want it down. An older part only knows the first.
                let mut gone = self.run_quietly(&call("Place", " down"));
                if gone.success() && gone.stdout.contains("false") {
                    gone = self.run_quietly(&call("Place", " away"));
                }
                let goes = gone.success() && !gone.stdout.contains("false");
                if !goes {
                    return Reply::sorry(t!("place.the_desktop_still_runs_an_older"));
                }
                let key = match self.key_is_ours("super-key") {
                    true => "Super".to_string(),
                    false => spoken_key(&self.settings.desktop.hotkey),
                };
                return Reply::say(t!("windows.the_key_brings_me_back", key = key));
            }
        };
        self.place(super::place::Place::To(how))
    }

    /// An app, folder or site that isn't open yet, opened where it was asked to
    /// be. `None` when nothing here is called that.
    fn open_it_there(&mut self, said: &str, to: Move) -> Option<Reply> {
        let place = match to {
            Move::Left => "on the left",
            Move::Right => "on the right",
            _ => "full screen",
        };
        let is_app = matches!(apps::find(&(self.parts.apps)(), said), Found::One(_));
        let is_browser = ["browser", "web browser", "internet"].contains(&said);
        if !is_app && !is_browser && self.known_folder(said).is_none() {
            return None;
        }
        // "On the right" is used, and isn't left over.
        let parts = open_parts::read(&format!("open {said} {place}"), &(self.parts.apps)())?;
        self.open_in_parts(&parts)
    }

    /// Does `action` with every window in `ids` and returns the reply, with a
    /// way to undo it where there is one.
    ///
    /// Also called after a yes to a question that `order_windows` left open.
    pub(super) fn finish_windows(&mut self, ids: &[u64], action: Move) -> Reply {
        let before = self.windows();
        let done: Vec<u64> = ids
            .iter()
            .copied()
            .filter(|id| self.act_on(*id, action.name()))
            .collect();
        if done.is_empty() && !ids.is_empty() {
            return Reply::sorry(match action {
                Move::Back => t!("windows.i_dont_know_where_that_window"),
                _ => t!("windows.that_window_didnt_listen"),
            });
        }
        if matches!(action, Move::Close | Move::Force) {
            return self.see_what_closed(&before, &done);
        }
        if action == Move::Back {
            return Reply::say(voice::done());
        }
        let way_back = if action == Move::Minimize {
            "show"
        } else {
            "back"
        };
        // Undone in the reverse order, so the windows end up stacked as they
        // were.
        let undo = done.iter().rev().map(|id| act_command(*id, way_back));
        self.remember_change(
            voice::done(),
            "the windows".into(),
            Vec::new(),
            undo.collect(),
        )
    }

    /// Looks for up to 1.2 seconds whether the windows in `ids` are gone, and
    /// returns the reply that fits.
    ///
    /// Asked to close is not closed yet: an app may want to know what to do with
    /// unsaved work. Then its window is shown. `before` holds the windows from
    /// before, because a closed one can't be asked for its name any more.
    fn see_what_closed(&self, before: &[Window], ids: &[u64]) -> Reply {
        let mut left = Vec::new();
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(150));
            left = self.windows();
            left.retain(|w| ids.contains(&w.id));
            if left.is_empty() {
                break;
            }
        }
        let name = |id: u64| before.iter().find(|w| w.id == id).map(|w| w.app.clone());
        match left.as_slice() {
            [] => Reply::say(match ids {
                [one] => t!("windows.closed", one = name(*one).unwrap_or_default()),
                many => t!("windows.closed_windows", count = many.len()),
            }),
            [one, ..] => {
                self.act_on(one.id, "show");
                Reply::say(t!("windows.is_still_open_it_probably_wants", app = one.app))
                    .stepping_aside()
            }
        }
    }

    /// Puts two windows next to each other. `left` and `right` are the names
    /// that were said. The second has to be another window than the first, so
    /// "terminal and terminal" takes two of them.
    fn side_by_side(&mut self, open: &[Window], left: &str, right: &str) -> Reply {
        let Some(first) = self.named(open, left).first().map(|w| w.id) else {
            return Reply::sorry(t!("windows.i_see_no_open_window_for_2", left = left));
        };
        let second = self
            .named(open, right)
            .iter()
            .map(|w| w.id)
            .find(|id| *id != first);
        let Some(second) = second else {
            return Reply::sorry(t!("windows.i_see_no_open_window_for_3", right = right));
        };
        if !(self.act_on(first, "left") && self.act_on(second, "right")) {
            return Reply::sorry(t!("windows.those_windows_didnt_listen"));
        }
        let undo = vec![act_command(second, "back"), act_command(first, "back")];
        self.remember_change(voice::done(), "the windows".into(), Vec::new(), undo)
            .stepping_aside()
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns a question with a button for each of the first nine windows. `say`
/// makes the sentence that a button sends, from the id of its window.
fn which_one<'w>(
    windows: impl IntoIterator<Item = &'w Window>,
    say: impl Fn(u64) -> String,
) -> Reply {
    windows
        .into_iter()
        .take(9)
        .fold(Reply::say(t!("windows.which_one")), |reply, window| {
            reply.choice(window.label(), say(window.id))
        })
}

/// Reads the list of windows as `gdbus` prints it:
/// `([(uint64 7, 'Files', 'Home', ''), (9, "it's", 'x', 'hidden')],)`.
///
/// Each window has four values: id, app, title and "hidden" or nothing. A
/// group that doesn't look like that is left out.
pub(super) fn read_windows(text: &str) -> Vec<Window> {
    // Every value is kept with a mark in front, "=" for a text and "#" for a
    // number. So a title like "12" is never taken for an id.
    let mut words: Vec<String> = Vec::new();
    // The type stands in front of the first number, as in "uint64 7".
    let text = text.replace("uint64 ", "");
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                let mut word = String::from("=");
                while let Some(next) = chars.next() {
                    match next {
                        '\\' => word.extend(chars.next()),
                        end if end == c => break,
                        other => word.push(other),
                    }
                }
                words.push(word);
            }
            c if c.is_ascii_digit() => match words.last_mut() {
                Some(number) if number.starts_with('#') => number.push(c),
                _ => words.push(format!("#{c}")),
            },
            _ => {}
        }
    }
    // `as_chunks` cuts the list into groups of exactly four. `.0` are the whole
    // groups, `.1` would be what is left at the end.
    words
        .as_chunks::<4>()
        .0
        .iter()
        .filter_map(|four| {
            Some(Window {
                id: four[0].strip_prefix('#')?.parse().ok()?,
                app: four[1].strip_prefix('=')?.to_string(),
                title: four[2].strip_prefix('=')?.to_string(),
                hidden: four[3] == "=hidden",
                elsewhere: four[3] == "=elsewhere",
            })
        })
        .collect()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Quotes, brackets and escapes in a title are read right, and an empty
    /// list gives no windows.
    #[test]
    fn reads_the_windows_the_desktop_lists() {
        let text = r#"([(uint64 64, 'Files', 'Home', ''), (9, 'Text Editor', "it's \"x\" (1).txt", 'hidden'), (12, '', '', '')],)"#;
        let windows = read_windows(text);
        assert_eq!(windows.len(), 3);
        assert_eq!((windows[0].id, windows[0].app.as_str()), (64, "Files"));
        assert_eq!(windows[1].title, r#"it's "x" (1).txt"#);
        assert!(windows[1].hidden && !windows[0].hidden);
        assert!(read_windows("(@a(tsss) [],)").is_empty());
    }
}

// END OF FILE
