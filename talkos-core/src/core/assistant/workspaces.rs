// ============================================================================
// File: talkos-core/src/core/assistant/workspaces.rs
// Module: Windows to Workspaces (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Sends windows to another workspace: "move firefox to desktop 1", "bring the
// calculator over here", "send this to the other desktop".
//
//   - Words: people say desktop, desk, workspace or screen. With more than one
//     monitor a screen is a real one, and the extension knows how many there
//     are.
//   - Two halves: `understand` only reads the sentence, `send_window` does it
//     through the TalkOS extension.
//   - A browser never goes on Paco's own desktop. It has one for itself there,
//     so it stays where it is and the answer says why.
//   - Not here: going to a workspace oneself. A sentence that asks for that is
//     left alone.
// ============================================================================

use super::browser::is_browser;
use super::engine::Assistant;
use super::reply::Reply;
use super::so_now::Desktop;
use super::windows::{call, Window};
use crate::core::desktop::apps::App;
use crate::core::exec::plan::quote;
use crate::t;

/// Where a window is to go. `Number` counts from 1, `Here` is the workspace
/// that is on the screen now.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum To {
    Number(u32),
    Here,
    Other,
    Next,
    Previous,
    New,
}

/// One read request to move a window.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wish {
    /// `None` is the one that was used last.
    pub window: Option<String>,
    pub to: To,
    /// They said screen, which can be a monitor.
    pub a_screen: bool,
    /// The window of a folder, or the icon of something.
    pub what: What,
}

/// What the person named. The window of an app, the window of a folder, or an
/// icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Window,
    Folder,
    Icon,
}

/// The words that people use for a workspace or a monitor.
const PLACES: &[&str] = &[
    "workspace",
    "desktop",
    "desk",
    "screen",
    "monitor",
    "display",
];

/// Reads "two", "second", "2nd", "#2" or "2" as a number from 1 to 36. Returns
/// None for any other word.
fn number(word: &str) -> Option<u32> {
    Some(match word {
        "one" | "first" | "1st" => 1,
        "two" | "second" | "2nd" => 2,
        "three" | "third" | "3rd" => 3,
        "four" | "fourth" | "4th" => 4,
        "five" | "fifth" | "5th" => 5,
        "six" | "sixth" | "6th" => 6,
        word => word
            .trim_start_matches('#')
            .parse()
            .ok()
            .filter(|n| (1..=36).contains(n))?,
    })
}

// ============================================================================
// Public API: Reading the Sentence
// ============================================================================

/// Reads a sentence as a request to send a window somewhere. Returns None if it
/// isn't one, or if it could be about something else, like a file or the dock.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    // They want to be there themselves.
    if super::place::goes_to_a_desktop(&low).is_some_and(|(_, sure)| sure) {
        return None;
    }
    // "Desktop2" is a desktop with a number too.
    let apart: Vec<String> = low.split_whitespace().map(with_its_number).collect();
    let words: Vec<&str> = apart
        .iter()
        .flat_map(|w| w.split(' '))
        .map(|w| w.trim_matches([',', '.', '!', '?']))
        .filter(|w| !["", "please", "just", "number", "virtual"].contains(w))
        .collect();
    let polite = [
        "can", "could", "would", "will", "you", "i", "i'd", "id", "want", "like", "need", "to",
        "let's", "lets", "ok", "okay", "hey", "paco",
    ];
    let start = words.iter().take_while(|w| polite.contains(w)).count();
    let wants = words[..start]
        .iter()
        .any(|w| ["want", "like", "need"].contains(w));
    let verbs = [
        "move", "send", "bring", "put", "throw", "get", "drag", "shift", "pull", "push", "take",
        "drop", "place", "stick", "toss", "slide",
    ];
    let first = words.get(start)?;
    let rest = match (verbs.contains(first), wants) {
        (true, _) => &words[start + 1..],
        (false, true) => &words[start..],
        _ => return None,
    };
    // The last place that was named is where it goes. "From desktop 2" isn't.
    let from = rest.iter().position(|w| *w == "from");
    let (at, to, a_screen) = where_to(rest, from)?;
    let what = &rest[..from.filter(|from| *from < at).unwrap_or(at)];
    let what: Vec<&str> = what
        .iter()
        .copied()
        .filter(|w| !["window", "windows", "app", "the", "my", "over", "back"].contains(w))
        .collect();
    // A desktop with a number is a workspace, and never the name of something.
    // What goes there is the window of a folder. "Here" can be a folder.
    let has = |any: &[&str]| what.iter().any(|w| any.contains(w));
    let kind = match () {
        () if has(&["icon", "icons", "shortcut"]) => What::Icon,
        () if has(&["folder", "folders", "directory"]) => What::Folder,
        () => What::Window,
    };
    if kind != What::Window && to == To::Here {
        return None;
    }
    let what: Vec<&str> = what
        .iter()
        .copied()
        .filter(|w| {
            ![
                "icon",
                "icons",
                "shortcut",
                "folder",
                "folders",
                "directory",
            ]
            .contains(w)
        })
        .collect();
    let not_a_window = [
        "file",
        "dock",
        "taskbar",
        "clock",
        "bar",
        "wallpaper",
        "background",
        "yourself",
        "talkos",
    ];
    if what.len() > 4
        || what
            .iter()
            .any(|w| not_a_window.contains(w) || w.contains('.'))
    {
        return None;
    }
    let window = match what[..] {
        [] | ["this"] | ["that"] | ["it"] | ["current"] | ["this", "one"] | ["that", "one"] => None,
        _ => Some(what.join(" ")),
    };
    // "Put it here" says nothing about a window.
    let said_window = rest.iter().any(|w| ["window", "app"].contains(w));
    if to == To::Here
        && window.is_none()
        && !said_window
        && !low.contains("over here")
        && at + 1 == rest.len()
    {
        return None;
    }
    Some(Wish {
        window,
        to,
        a_screen,
        what: kind,
    })
}

/// Puts a space between a place and its number: "desktop2" becomes "desktop 2".
/// Every other word comes back as it is.
fn with_its_number(word: &str) -> String {
    let at = word.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    match PLACES.contains(&&word[..at]) {
        true => format!("{} {}", &word[..at], &word[at..]),
        false => word.to_string(),
    }
}

/// Returns whether `place` is only the name of a workspace: "Desktop 2", "the
/// other workspace". That is a place for windows, and for nothing that is on
/// the disk.
pub(super) fn is_one(place: &str) -> bool {
    let low = place.trim().to_lowercase();
    let apart: Vec<String> = low.split_whitespace().map(with_its_number).collect();
    let words: Vec<&str> = apart.iter().flat_map(|w| w.split(' ')).collect();
    let words: Vec<&str> = words.into_iter().filter(|w| *w != "number").collect();
    where_to(&words, None).is_some_and(|(at, to, _)| at == 0 && to != To::Here)
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Finds the place at the end of a sentence.
///
/// `rest` holds the words after the verb, and `from` is where "from" stands
/// in it. Returns the position where the words for the place begin, which
/// place it is, and whether they said screen or monitor. None if the
/// sentence doesn't end with a place.
fn where_to(rest: &[&str], from: Option<usize>) -> Option<(usize, To, bool)> {
    let last = rest.last()?;
    // "Over here"
    if *last == "here" {
        let at = rest.len() - 1 - usize::from(rest.len() > 1 && rest[rest.len() - 2] == "over");
        return Some((at, To::Here, false));
    }
    // "One desktop back", "a desktop further"
    if let [.., one, place, way] = rest {
        let step = match *way {
            "back" | "left" | "up" => Some(To::Previous),
            "further" | "right" | "down" | "forward" | "on" => Some(To::Next),
            _ => None,
        };
        if let (Some(step), true, true) = (step, ["one", "a"].contains(one), PLACES.contains(place))
        {
            return Some((rest.len() - 3, step, false));
        }
    }
    // "From desktop 2 to 1"
    if let (Some(from), [.., "to", n]) = (from, rest) {
        let named = rest[from..].iter().any(|w| PLACES.contains(w));
        if let (Some(n), true) = (number(n), named) {
            return Some((rest.len() - 2, To::Number(n), false));
        }
    }
    let place = rest.iter().rposition(|w| PLACES.contains(w))?;
    let a_screen = ["screen", "monitor", "display"].contains(&rest[place]);
    let (which, end) = match rest.get(place + 1) {
        Some(n) => (To::Number(number(n)?), place + 2),
        None => {
            let which = match *rest.get(place.checked_sub(1)?)? {
                "this" => To::Here,
                "other" => To::Other,
                "next" => To::Next,
                "previous" | "last" => To::Previous,
                "new" | "another" | "empty" => To::New,
                word => To::Number(number(word)?),
            };
            (which, place + 1)
        }
    };
    if end != rest.len() {
        return None;
    }
    // Walk back over the small words before the place, so that "to the other
    // desktop" is all place and none of it lands in the name of the window. A
    // number right before it ("the second desktop") belongs to it too.
    let mut at = place;
    while at > 0
        && [
            "the", "a", "an", "my", "to", "on", "onto", "over", "in", "into", "this", "other",
            "next", "previous", "last", "new", "another", "empty",
        ]
        .contains(&rest[at - 1])
        || at > 0 && at == place && number(rest[at - 1]).is_some()
    {
        at -= 1;
    }
    Some((at, which, a_screen))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Sends a window to where `wish` says and returns the reply, with a way to
    /// undo it.
    ///
    /// If the window of a folder isn't open, the reply offers to open the
    /// folder on that workspace.
    pub(super) fn send_window(&mut self, wish: &Wish) -> Reply {
        let open = self.windows();
        let window = match &wish.window {
            Some(said) if wish.what != What::Window => {
                // The window of a folder has its name, and nothing else.
                let own = |w: &&Window| w.title.trim().eq_ignore_ascii_case(said);
                open.iter().find(own)
            }
            Some(said) => self.named(&open, said).into_iter().next(),
            None => open.first(),
        };
        let Some(window) = window else {
            if let (Some(said), To::Number(n), false) = (&wish.window, &wish.to, wish.a_screen) {
                if let Some(folder) = self.folder(said) {
                    let shown = crate::core::paths::friendly(&folder);
                    let text = match wish.what {
                        What::Icon => t!("workspaces.icons_are_on_all", n = n),
                        _ => t!("workspaces.not_open_yet", said = said),
                    };
                    return Reply::sorry(text).choice(
                        t!("workspaces.open_it_there", n = n),
                        format!("go to workspace {n} and open {shown}"),
                    );
                }
            }
            return Reply::sorry(match &wish.window {
                Some(said) => t!("windows.i_see_no_open_window_for", said = said),
                None => t!("windows.no_windows_are_open").to_string(),
            });
        };
        let (id, name) = (window.id, window.app.clone());
        if let Some(says) = self.stays_off_his(&name, |now| lands_on(now, id, wish)) {
            return Reply::sorry(says);
        }
        let to = match &wish.to {
            To::Number(n) if wish.a_screen => format!("screen {n}"),
            To::Number(n) => n.to_string(),
            To::Here => "here".into(),
            To::Other => "other".into(),
            To::Next => "next".into(),
            To::Previous => "previous".into(),
            To::New => "new".into(),
        };
        let sent = self.run_quietly(&call("Send", &format!(" {id} {}", quote(&to))));
        // "(uint32 1, uint32 2, uint32 3)": where it was, where it is, and
        // where we are. A monitor is counted from 101.
        let numbers: Vec<u32> = sent
            .stdout
            .replace("uint32", "")
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let [was, now, here] = numbers[..] else {
            return Reply::sorry(t!("workspaces.needs_the_new_part"));
        };
        if now == 0 {
            return Reply::sorry(t!("workspaces.no_such_one", to = to));
        }
        if was == now {
            return Reply::say(t!("workspaces.is_there_already", name = name));
        }
        let back = match was {
            100.. => format!("screen {}", was - 100),
            _ => was.to_string(),
        };
        let says = match now {
            100.. => t!("workspaces.is_on_a_screen", name = name, number = now - 100),
            _ if now == here => t!("workspaces.is_here", name = name),
            _ => t!("workspaces.is_on", name = name, number = now),
        };
        let reply = self.remember_change(
            &says,
            "the windows".into(),
            Vec::new(),
            vec![call("Send", &format!(" {id} {}", quote(&back)))],
        );
        match now < 100 && now != here {
            true => reply.choice(
                t!("workspaces.go_there", number = now),
                format!("go to workspace {now}"),
            ),
            false => reply,
        }
    }
}

/// Returns the number of the desktop that a window would go to, counted from
/// where it is, or None for a monitor and for one that isn't there.
fn lands_on(now: &Desktop, id: u64, wish: &Wish) -> Option<u32> {
    if wish.a_screen && now.has_more_screens() {
        return None;
    }
    let at = |number: u32| now.spaces.iter().position(|space| space.number == number);
    let is_on = now.windows.iter().find(|one| one.id == id)?.desktop;
    let (is_at, here) = (at(is_on)?, at(now.here)?);
    let there = match wish.to {
        To::Number(number) => return Some(number),
        To::New => return None,
        To::Here => here,
        To::Next => is_at + 1,
        To::Previous => is_at.checked_sub(1)?,
        // The same as in extension.js.
        To::Other if is_at != here => here,
        To::Other if is_at > 0 => is_at - 1,
        To::Other => is_at + 1,
    };
    now.spaces.get(there).map(|space| space.number)
}

impl Assistant {
    /// Returns what Paco says when the program called `app` is a browser and is
    /// to go on his own desktop. None when it may go there, also where he has no
    /// desktop of his own.
    pub(super) fn stays_off_his(
        &self,
        app: &str,
        to: impl Fn(&Desktop) -> Option<u32>,
    ) -> Option<String> {
        let installed = (self.parts.apps)();
        let is_it = |one: &&App| one.name.eq_ignore_ascii_case(app);
        installed.iter().find(is_it).filter(|one| is_browser(one))?;
        let now = self.desktop_now().filter(|now| now.own)?;
        let number = to(&now)?;
        let space = now.spaces.iter().find(|space| space.number == number)?;
        (space.role == "paco").then(|| t!("own_desktop.not_on_mine", browser = app))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a table of cases (sentence, window, place, with tabs between) and
    /// returns how many there are and which of them were read wrong.
    fn right_of(cases: &str) -> (usize, Vec<String>) {
        let cases: Vec<&str> = cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        let mut wrong = Vec::new();
        for case in &cases {
            let mut parts = case.split('\t');
            let mut next = || parts.next().unwrap_or("").trim().to_string();
            let (said, window, to) = (next(), next(), next());
            let got = match understand(&said) {
                None => ("NONE".to_string(), String::new()),
                Some(wish) => (
                    wish.window.unwrap_or("THIS".into()),
                    match wish.to {
                        To::Number(n) => n.to_string(),
                        to => format!("{to:?}").to_lowercase(),
                    },
                ),
            };
            if got != (window, to) {
                wrong.push(format!("{said}: {got:?}"));
            }
        }
        (cases.len(), wrong)
    }

    /// Every known case is read right, and at least three of four of those that
    /// nobody tuned the rules for.
    #[test]
    fn windows_go_to_another_desktop() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/to_a_workspace.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!(
            "../../../tests/people/to_a_workspace_unseen.tsv"
        ));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        let (files, off) = right_of(include_str!(
            "../../../tests/people/folders_and_desktops_unseen.tsv"
        ));
        println!("{} of {files} with folders", files - off.len());
        assert!((files - off.len()) * 4 >= files * 3);
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }
}

// END OF FILE
