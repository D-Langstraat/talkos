// ============================================================================
// File: talkos-core/src/core/assistant/layouts.rs
// Module: Layouts (the whole screen at once)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Ready-made ways to put the whole screen together, one sentence or one
// press each, so that two can be compared: "use the side layout", "put the
// other layout on".
//
//   - How it works: `understand` reads the sentence, and `layouts` calls the
//     abilities that already move the window, the dock, the icons and the
//     wallpaper. Nothing on the desktop is changed here directly.
//   - One undo: what the Top and Side layouts change becomes a single entry
//     in the undo list, however many pieces there are.
//   - Limit: only the words listed in `understand` may be in the sentence.
//     Any other word means that it is about something else, like the layout
//     of a keyboard.
// ============================================================================

use super::engine::Assistant;
use super::icons;
use super::place::Place;
use super::reply::Reply;
use crate::core::desktop::pieces::{Side, Wish as Piece};
use crate::core::undo::{Change, NEWEST};
use crate::t;
use std::path::PathBuf;

/// The three layouts that can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    /// How TalkOS comes: across the top, with a short dock below it.
    Top,
    /// A desktop of its own, the web beside it and the rest on a usual one.
    Own,
    /// Along the left and as high as the screen, the line to type in at the
    /// bottom, and the dock and icons at the right.
    Side,
}

/// What someone wants done with layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// Put this one on.
    Use(Layout),
    /// The one that isn't on.
    Other,
    /// Show which ones there are, to choose from.
    Which,
}

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a sentence about layouts and returns what is wanted, or None if it is
/// about something else. It has to say "layout", have at most 14 words, and
/// hold no word that is missing from the lists below.
pub(super) fn understand(text: &str) -> Option<Wish> {
    const AROUND: &[&str] = &[
        "the",
        "a",
        "an",
        "my",
        "your",
        "this",
        "that",
        "please",
        "can",
        "could",
        "you",
        "i",
        "want",
        "i'd",
        "like",
        "to",
        "use",
        "put",
        "on",
        "switch",
        "change",
        "swap",
        "go",
        "give",
        "me",
        "set",
        "try",
        "let",
        "let's",
        "lets",
        "back",
        "make",
        "turn",
        "show",
        "apply",
        "load",
        "layout",
        "layouts",
        "screen",
        "desktop",
        "talkos",
        "one",
        "with",
        "of",
        "for",
        "it",
        "in",
        "is",
        "are",
        "there",
        "which",
        "what",
        "do",
        "have",
        "now",
        "ready",
        "ready-made",
        "made",
        "have",
        "pick",
        "choose",
        "list",
        "see",
        "again",
        "and",
        "called",
        "named",
        "bring",
        "same",
        "available",
        "3",
        "three",
        "desktops",
        "system",
        "own",
    ];
    const SIDE: &[&str] = &[
        "left", "side", "sideways", "tall", "starry", "night", "column",
    ];
    const TOP: &[&str] = &[
        "top", "default", "usual", "normal", "standard", "original", "first", "old", "classic",
        "regular", "wide",
    ];
    const OTHER: &[&str] = &[
        "other",
        "second",
        "another",
        "different",
        "next",
        "new",
        "previous",
    ];
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.!?;:".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |some: &[&str]| words.iter().any(|w| some.contains(w));
    let known = |w: &&str| [AROUND, SIDE, TOP, OTHER].iter().any(|all| all.contains(w));
    if !has(&["layout", "layouts"]) || words.len() > 14 || !words.iter().all(known) {
        return None;
    }
    // These words name the layout of the three desktops, whatever else is said
    // with them.
    if has(&["three", "3", "own"]) {
        return Some(Wish::Use(Layout::Own));
    }
    Some(match (has(SIDE), has(TOP), has(OTHER)) {
        (true, false, _) => Wish::Use(Layout::Side),
        (false, true, _) => Wish::Use(Layout::Top),
        (false, false, true) => Wish::Other,
        // "Switch layouts" goes to the other one, "layouts" only asks.
        (false, false, false) if has(&["switch", "swap", "change"]) => Wish::Other,
        _ => Wish::Which,
    })
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Pictures of the night sky that Ubuntu brings, the best one first.
const STARRY: &[&str] = &["Winter_Grand_Triangle", "Big_Dipper", "Milky_Way", "stars"];

/// Returns the best night sky picture directly in `folder`, or None if there is
/// no such folder or no such picture in it.
fn starry(folder: &str) -> Option<PathBuf> {
    let all: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    STARRY.iter().find_map(|name| {
        all.iter()
            .find(|path| path.to_string_lossy().contains(name))
            .cloned()
    })
}

// ============================================================================
// Integration Points: Changing the Desktop
// ============================================================================

impl Assistant {
    /// Returns the layout that is on, going by where the window is. None means
    /// that the window is at a place which no layout uses.
    pub(super) fn layout_now(&self) -> Option<Layout> {
        if self.has_its_own_desktop() == Some(true) {
            return Some(Layout::Own);
        }
        let place = self.look_up("gsettings get org.talkos.desktop window-place");
        match place.stdout.trim().trim_matches('\'') {
            "top" => Some(Layout::Top),
            "left" => Some(Layout::Side),
            _ => None,
        }
    }

    /// Puts a layout on, or shows the three to choose from, and returns the
    /// answer with buttons to undo it or to try another one. What could not be
    /// changed is said in the answer, and the rest is still done.
    pub(super) fn layouts(&mut self, wish: Wish) -> Reply {
        let layout = match wish {
            Wish::Use(layout) => layout,
            Wish::Other => match self.layout_now() {
                Some(Layout::Side) => Layout::Top,
                _ => Layout::Side,
            },
            Wish::Which => {
                return Reply::say(t!("layouts.there_are_three"))
                    .choice(t!("own_desktop.name"), super::own_desktop::TAKE)
                    .choice(t!("layouts.top"), "use the top layout")
                    .choice(t!("layouts.side"), "use the side layout")
            }
        };
        if layout == Layout::Own {
            return self.own_desktop(true);
        }
        // The time is noted before the first change, so `as_one_change` can
        // find all of them afterwards.
        let since = chrono::Local::now();
        // The other two are about a window among the others.
        let was_own = self.has_its_own_desktop() == Some(true);
        if was_own {
            self.own_desktop(false);
        }
        let steps = match layout {
            Layout::Own => Vec::new(),
            Layout::Top => vec![
                self.pieces(super::pieces::Wish::Change(Piece::Ours)),
                self.place(Place::To("top")),
                self.place(Place::Size(Some("top"), 60)),
                self.newest_goes(false),
            ],
            Layout::Side => {
                let mut steps = vec![
                    self.place(Place::To("left")),
                    self.place(Place::Size(Some("left"), 80)),
                    self.newest_goes(true),
                    self.pieces(super::pieces::Wish::Change(Piece::DockAt(Side::Right))),
                    self.pieces(super::pieces::Wish::Change(Piece::DockOpposite)),
                    self.pieces(super::pieces::Wish::Change(Piece::Long(false))),
                    self.pieces(super::pieces::Wish::Change(Piece::NoClock)),
                ];
                let home = icons::Wish {
                    what: "home".into(),
                    on: true,
                    place: "top right".into(),
                    ..icons::Wish::default()
                };
                steps.extend(self.icon(&home));
                if let Some(picture) = starry("/usr/share/backgrounds") {
                    steps.push(self.use_picture(&picture));
                }
                steps
            }
        };
        let name = match layout {
            Layout::Own => t!("own_desktop.name"),
            Layout::Top => t!("layouts.top"),
            Layout::Side => t!("layouts.side"),
        };
        let missed: Vec<String> = steps
            .into_iter()
            .filter(|reply| !reply.ok)
            .map(|reply| reply.text)
            .collect();
        self.as_one_change(since, t!("layouts.the_layout"));
        let mut says = t!("layouts.is_on", name = name);
        for why in missed {
            says.push(' ');
            says.push_str(&why);
        }
        let reply = Reply::say(says).choice(t!("engine.undo"), "undo that");
        match layout {
            Layout::Own => reply,
            Layout::Top => reply.choice(t!("layouts.side"), "use the side layout"),
            Layout::Side => reply.choice(t!("layouts.top"), "use the top layout"),
        }
    }

    /// The newest message and the line to type in, with a way back.
    ///
    /// `at_bottom` says where they should be. The answer is empty when they are
    /// there already.
    fn newest_goes(&mut self, at_bottom: bool) -> Reply {
        let was = self.settings.window.newest_at_bottom;
        if was == at_bottom {
            return Reply::say("");
        }
        let reply = self.put_newest(!at_bottom);
        if reply.ok {
            let back = format!("{}{was}", NEWEST);
            self.remember_change("", "the newest message".into(), Vec::new(), vec![back]);
        }
        reply
    }

    /// Joins every change made at or after `since` to one entry in the undo
    /// list, named `about`. Without such a change nothing happens.
    fn as_one_change(&mut self, since: chrono::DateTime<chrono::Local>, about: &str) {
        let mut all = self.parts.undo.all();
        let at = all.iter().position(|change| change.when >= since);
        let Some(at) = at else {
            return;
        };
        let new: Vec<Change> = all.split_off(at);
        let Some(last) = new.last() else {
            return;
        };
        let mut one = Change {
            about: about.to_string(),
            set: Vec::new(),
            undo: Vec::new(),
            ..last.clone()
        };
        one.set = new.iter().flat_map(|c| c.set.clone()).collect();
        // Undone in reverse order: what was changed last goes back first.
        one.undo = new.iter().rev().flat_map(|c| c.undo.clone()).collect();
        all.push(one);
        if let Err(e) = self.parts.undo.save(all) {
            self.log("WARN", &format!("changes not put together: {e}"));
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Sentences with their layout, and some about other kinds of layouts that
    /// have to be left alone.
    #[test]
    fn a_layout_is_asked_for_by_what_it_looks_like() {
        for (said, wish) in [
            ("use the side layout", Some(Wish::Use(Layout::Side))),
            (
                "put the left layout on please",
                Some(Wish::Use(Layout::Side)),
            ),
            (
                "go back to the default layout",
                Some(Wish::Use(Layout::Top)),
            ),
            (
                "I want the original layout back",
                Some(Wish::Use(Layout::Top)),
            ),
            ("switch to the other layout", Some(Wish::Other)),
            ("swap layouts", Some(Wish::Other)),
            ("what layouts are there", Some(Wish::Which)),
            ("change my keyboard layout", None),
            ("fix the layout of my letter", None),
            ("put yourself on the left", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }
}

// END OF FILE
