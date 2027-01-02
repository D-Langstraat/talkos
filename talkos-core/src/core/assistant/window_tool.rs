// ============================================================================
// File: talkos-core/src/core/assistant/window_tool.rs
// Module: Windows (the folder for windows, desktops and the lock)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Move firefox to desktop 2", "close it": the AI names what to do, the window
// or the desktop and where to, and this file turns that into the same orders
// that the sentences give.
//
//   - Who does it: windows.rs moves and closes windows, workspaces.rs sends one
//     to another desktop, desktops.rs makes and names desktops. This file only
//     fills in their orders.
//   - A name in "what" can be a program or a desktop. "desktop 2" and the name
//     of a desktop are one, and everything else is a window.
//   - Looked at: windows.rs looks whether a closed window is gone. The add-on in
//     the desktop answers where a window is after it was sent.
//   - Unsaved work: a program asks by itself before it closes, and then its
//     window is shown.
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Takes, WINDOWS};
use super::desktop_words::{self, Deed, Spot, Which as Desk};
use super::engine::{Assistant, Session};
use super::intent::Intent;
use super::players;
use super::reply::Reply;
use super::understand::exactly;
use super::windows::{Move, Order, Which};
use super::with_tools::{Found, Ran};
use super::workspaces::{self, To, What, Wish};
use crate::core::desktop::PowerAction;
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &[
    "show",
    "go to",
    "close",
    "left half",
    "right half",
    "full screen",
    "move to desktop",
    "open on desktop",
    "new desktop",
    "rename desktop",
    "lock screen",
];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let words = Takes::Words;
    blanks::inputs(
        &[
            ("do", Takes::OneOf(DO)),
            ("what", words(|| t!("folders.windows_what"))),
            ("to", words(|| t!("folders.windows_to"))),
        ],
        &["do"],
    )
}

// ============================================================================
// Reading the blanks
// ============================================================================

/// Returns which desktop a blank names. "2", "desktop 2" and "the second one"
/// are its number, and anything else is its name.
fn desk(said: &str) -> Desk {
    let low = said.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty() && !desktop_words::is_space(w))
        .filter(|w| !["the", "my", "to", "one", "number"].contains(w))
        .collect();
    match words.as_slice() {
        ["new"] | ["a", "new"] => Desk::New,
        ["here"] | ["this"] | ["current"] => Desk::Here,
        ["next"] => Desk::Next,
        ["previous"] => Desk::Previous,
        ["other"] => Desk::Other,
        ["last"] => Desk::Last,
        [word] if desktop_words::number(word).is_some() => {
            Desk::Number(desktop_words::number(word).unwrap_or(1))
        }
        // "The one", with nothing else left.
        [] => Desk::Number(1),
        words => Desk::Named(words.join(" ")),
    }
}

/// Whether this names a desktop and not a window.
fn is_a_desk(said: &str) -> bool {
    let low = said.to_lowercase();
    low.split_whitespace().any(desktop_words::is_space)
}

/// Whether this means the window that is in front.
fn is_this_one(said: &str) -> bool {
    let low = said.to_lowercase();
    [
        "",
        "it",
        "this",
        "that",
        "this window",
        "the window",
        "window",
    ]
    .contains(&low.as_str())
}

/// Whether the answer says that a browser doesn't go on Paco's desktop. They
/// get that sentence as it is.
fn says_why_it_stays(reply: &Reply) -> bool {
    reply
        .text
        .ends_with(&t!("own_desktop.not_on_mine", browser = ""))
}

/// Whether an order in words is one of the things of this folder. Minimizing,
/// two side by side and closing a desktop have no blank here.
pub(super) fn is_its(order: &str) -> bool {
    let known = match exactly(order) {
        Some(Intent::Power(PowerAction::Lock) | Intent::ShowWindows) => true,
        Some(Intent::ToWindow(said)) => !players::means_the_player(&said),
        Some(Intent::Windows(Order::Do(
            Move::Close | Move::Left | Move::Right | Move::Maximize,
            Which::Named(_) | Which::This,
        ))) => true,
        _ => false,
    };
    let desk = matches!(
        desktop_words::understand(order, &[]),
        Some(
            Deed::List
                | Deed::Go(_)
                | Deed::Make { .. }
                | Deed::Rename(..)
                | Deed::Open { .. }
                | Deed::WhatIsOn(_)
        )
    );
    known || desk || workspaces::understand(order).is_some()
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "windows".
    pub(super) fn in_windows(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.windows_by_blanks(session, input))
    }

    fn windows_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(WINDOWS, input, "do", DO)?, "do")?;
        let (what, to) = (text(input, "what"), text(input, "to"));
        if to_do == "show" {
            return self.what_is_open();
        }
        let (named, where_to) = (
            what.clone().unwrap_or_default(),
            to.clone().unwrap_or_default(),
        );
        let order = [to_do, " ", &named, " ", &where_to].concat();
        if let Some(waits) = self.waits_for_a_yes(order.trim()) {
            return waits;
        }
        let quietly = &mut |_| {};
        match to_do {
            "lock screen" => {
                let reply = self.act(session, Intent::Power(PowerAction::Lock), quietly);
                self.hands_on(session, reply)
            }
            "go to" => {
                let what = needed(what.or(to), "what")?;
                self.goes_to(session, &what)
            }
            "new desktop" => {
                let called = to.or(what).filter(|name| desk(name) != Desk::New);
                self.with_a_desktop(
                    session,
                    Deed::Make {
                        spot: Spot::End,
                        name: called.filter(|name| !is_a_desk(name)),
                        count: 1,
                        go: None,
                    },
                )
            }
            "rename desktop" => {
                let name = needed(to, "to")?;
                let which = what.map_or(Desk::Here, |what| desk(&what));
                self.with_a_desktop(session, Deed::Rename(which, Some(name)))
            }
            "open on desktop" => {
                let (what, to) = (needed(what, "what")?, needed(to, "to")?);
                let deed = Deed::Open {
                    what: vec![what],
                    on: desk(&to),
                    half: None,
                    go: None,
                };
                self.with_a_desktop(session, deed)
            }
            "move to desktop" => {
                let to = needed(to, "to")?;
                self.sends_to_a_desktop(session, what, &to)
            }
            _ => {
                let action = match to_do {
                    "left half" => Move::Left,
                    "right half" => Move::Right,
                    "full screen" => Move::Maximize,
                    _ => Move::Close,
                };
                self.moves_a_window(session, action, &named)
            }
        }
    }

    // -- show -------------------------------------------------------------------

    /// The desktops with what is on each, or the open windows where there are no
    /// desktops to tell apart.
    fn what_is_open(&mut self) -> Did {
        if let Some(now) = self.desktops_now() {
            let each = now.in_use().map(|space| {
                let number = t!("desktops.by_number", number = space.number);
                let name = match space.name.is_empty() {
                    true => number,
                    false => [&number, " (", &space.name, ")"].concat(),
                };
                [&name, ": ", &now.what_is_on(space)].concat()
            });
            let each: Vec<String> = each.collect();
            return Ok(Found::facts(each.join("\n")));
        }
        let open = self.windows();
        if open.is_empty() {
            return Ok(Found::facts(t!("windows.i_see_no_open_windows")));
        }
        let all: Vec<String> = open.iter().map(|window| window.label()).collect();
        Ok(Found::facts(t!(
            "folders.open_windows",
            all = all.join(", ")
        )))
    }

    // -- windows ----------------------------------------------------------------

    /// The names of what is open, for the AI.
    fn names_of_open(&self) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for window in self.windows() {
            if !all.contains(&window.app) {
                all.push(window.app);
            }
        }
        all
    }

    fn goes_to(&mut self, session: &mut Session, what: &str) -> Did {
        let by_name = self.desktops_now().is_some_and(|now| {
            let mut all = now.in_use();
            all.any(|space| space.name.eq_ignore_ascii_case(what))
        });
        if is_a_desk(what) || by_name {
            return self.with_a_desktop(session, Deed::Go(desk(what)));
        }
        match self.switch_window(what) {
            Some(reply) => self.hands_on(session, reply),
            None => Err(blanks::not_there(what, &self.names_of_open())),
        }
    }

    /// Closes a window or gives it a part of the screen.
    fn moves_a_window(&mut self, session: &mut Session, action: Move, what: &str) -> Did {
        let which = match is_this_one(what) {
            true => self.the_one_in_front()?,
            false => Which::Named(what.to_lowercase()),
        };
        let reply = self.order_windows(session, Order::Do(action, which), &mut |_| {});
        let none = !reply.ok && !reply.asks && self.named(&self.windows(), what).is_empty();
        if none {
            return Err(blanks::not_there(what, &self.names_of_open()));
        }
        self.hands_on(session, reply)
    }

    /// "Close it" is never about the window that they type in.
    fn the_one_in_front(&self) -> Result<Which, blanks::Stop> {
        let open = self.windows();
        let first = open.iter().find(|window| window.is_in_sight());
        let first = first.or(open.first());
        match first {
            Some(window) => Ok(Which::Named(["window ", &window.id.to_string()].concat())),
            None => Err(blanks::missing("what")),
        }
    }

    fn sends_to_a_desktop(&mut self, session: &mut Session, what: Option<String>, to: &str) -> Did {
        let number = |this: &Self, desk: Desk| match desk {
            Desk::Number(n) => Some(To::Number(n)),
            Desk::New => Some(To::New),
            Desk::Here => Some(To::Here),
            Desk::Next => Some(To::Next),
            Desk::Previous => Some(To::Previous),
            Desk::Other => Some(To::Other),
            Desk::Named(name) => {
                let now = this.desktop_now()?;
                let mut all = now.in_use();
                let space = all.find(|space| space.name.eq_ignore_ascii_case(&name));
                space.map(|space| To::Number(space.number))
            }
            _ => None,
        };
        let Some(to_there) = number(self, desk(to)) else {
            return Err(blanks::not_there(to, &self.desks_by_name()));
        };
        let window = what.filter(|what| !is_this_one(what));
        let wish = Wish {
            window: window.clone(),
            to: to_there,
            a_screen: false,
            what: What::Window,
        };
        let reply = self.send_window(&wish);
        if says_why_it_stays(&reply) {
            return Ok(Found::word_for_word(reply));
        }
        if let Some(what) = window.filter(|_| !reply.ok) {
            if self.named(&self.windows(), &what).is_empty() {
                return Err(blanks::not_there(&what, &self.names_of_open()));
            }
        }
        self.with_undo_below(session, reply)
    }

    // -- desktops ---------------------------------------------------------------

    fn desks_by_name(&self) -> Vec<String> {
        let Some(now) = self.desktop_now() else {
            return Vec::new();
        };
        let all = now.in_use().map(|space| now.called(space.number));
        all.collect()
    }

    /// Does something with the desktops, the same way as a sentence does.
    fn with_a_desktop(&mut self, session: &mut Session, deed: Deed) -> Did {
        let goes = matches!(deed, Deed::Go(_));
        let Some(now) = self.desktops_now() else {
            return Err(blanks::Stop::Why(
                t!("desktops.needs_the_new_part").to_string(),
            ));
        };
        let reply = match self.with_desktops(session, &now, deed, &mut |_| {}) {
            Ok(reply) => reply,
            Err(instead) => *instead,
        };
        match goes {
            _ if says_why_it_stays(&reply) => Ok(Found::word_for_word(reply)),
            true => self.hands_on(session, reply),
            false => self.with_undo_below(session, reply),
        }
    }

    /// What was moved or renamed has its line with Undo under the answer.
    pub(super) fn with_undo_below(&mut self, session: &mut Session, reply: Reply) -> Did {
        let has_undo = reply.choices.iter().any(|one| one.say == "undo that");
        match reply.ok && !reply.asks && has_undo {
            true => {
                let line = reply.text.clone();
                Ok(blanks::changed(reply, line))
            }
            false => self.hands_on(session, reply),
        }
    }
}

// END OF FILE
