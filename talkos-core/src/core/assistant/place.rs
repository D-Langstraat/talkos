//! Where the TalkOS window is: against a side, bigger or smaller, on top.
//!
//! On Wayland only the desktop may place a window, so the TalkOS extension
//! does it, and remembers it. Dragging and resizing work without it.

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::call;
use crate::core::desktop::pieces::{self, Side};
use crate::t;

/// What the window should do. The words are what the extension knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// All windows at once, the way Ubuntu shows them.
    Overview,
    /// Only asks what there is.
    Options,
    To(&'static str),
    /// "next", "previous", "new" or a number: another workspace.
    Workspace(&'static str),
    WorkspaceNumber(u32),
    /// So many percent of the screen, along a side if one was named.
    Size(Option<&'static str>, u32),
    /// Against the same edge as the dock, right beside it.
    AlongTheDock,
    /// On the other side of the screen.
    OppositeTheDock,
}

pub(super) fn understand(text: &str) -> Option<Place> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let words: Vec<&str> = low
        .split_whitespace()
        .filter(|w| !["please", "the", "to", "of", "at", "just", "it", "now"].contains(w))
        .collect();
    let said = words.join(" ");
    match said.as_str() {
        "show my windows"
        | "show my open windows"
        | "show open windows"
        | "show windows"
        | "show all windows"
        | "show all my windows"
        | "show me my windows"
        | "all windows"
        | "all my windows"
        | "show overview"
        | "overview"
        | "open overview"
        | "activities"
        | "show activities"
        | "open activities"
        | "show me all my windows" => return Some(Place::Overview),
        "window options" | "window" | "window settings" | "move window" | "move this window"
        | "move yourself" | "where can you be" => return Some(Place::Options),
        "stay on top"
        | "always on top"
        | "keep window on top"
        | "always stay on top"
        | "keep yourself on top"
        | "stay on top always"
        | "be on top"
        | "always on top on"
        | "stay in front"
        | "keep this window on top" => return Some(Place::To("above")),
        "don't stay on top"
        | "dont stay on top"
        | "not always on top"
        | "always on top off"
        | "stop staying on top"
        | "turn off always on top"
        | "turn always on top off"
        | "let other windows on top"
        | "don't stay in front"
        | "never on top" => return Some(Place::To("not-above")),
        _ => {}
    }
    if let Some(place) = beside_the_dock(&words) {
        return Some(place);
    }
    if let Some(place) = another_workspace(&words) {
        return Some(place);
    }
    if let Some(place) = as_big_as(&words) {
        return Some(place);
    }
    // Its own window, by any of its names. Another app has a name of its own.
    let own = |rest: &[&str]| {
        rest.iter().all(|w| {
            [
                "yourself", "window", "this", "your", "talkos", "smart", "terminal", "here", "box",
                "paco", "screen", "my",
            ]
            .contains(w)
        })
    };
    let named = |rest: &[&str]| {
        rest.iter()
            .any(|w| ["yourself", "window", "talkos", "terminal", "box", "paco"].contains(w))
    };
    let side = |w: &str| match w {
        "top" | "up" | "above" => Some("top"),
        "bottom" | "down" => Some("bottom"),
        "left" => Some("left"),
        "right" => Some("right"),
        "middle" | "center" | "centre" => Some("middle"),
        _ => None,
    };
    // "Smart terminal on the top half", and "half terminal, half desktop",
    // which is the upper half as long as nobody says otherwise.
    let bare: Vec<&str> = words
        .iter()
        .map(|w| w.trim_matches(','))
        .filter(|w| !["on", "in", "side", "edge", "half", "and", "desktop", "with"].contains(w))
        .collect();
    let calls_itself = bare
        .iter()
        .any(|w| ["terminal", "talkos", "yourself", "paco"].contains(w));
    if calls_itself && own(&bare[..1]) {
        let halves = words.iter().filter(|w| **w == "half").count();
        let sides: Vec<&str> = bare.iter().copied().filter_map(side).collect();
        let others: Vec<&str> = bare.iter().copied().filter(|w| side(w).is_none()).collect();
        match sides.as_slice() {
            [one] if own(&others) => return Some(Place::To(one)),
            [] if halves == 2 && own(&others) => return Some(Place::To("top")),
            _ => {}
        }
    }
    let (first, rest) = words.split_first()?;
    match *first {
        "snap" | "dock" | "move" | "go" | "put" | "stick" | "place" | "sit" => {
            if ["back", "free", "loose"].iter().any(|w| rest.contains(w))
                && own(&rest
                    .iter()
                    .copied()
                    .filter(|w| !["back", "free", "loose"].contains(w))
                    .collect::<Vec<_>>())
                && *first != "go"
            {
                return Some(Place::To("free"));
            }
            let at = rest.iter().position(|w| side(w).is_some())?;
            let others: Vec<&str> = rest
                .iter()
                .enumerate()
                .filter(|(i, w)| *i != at && !["side", "edge", "half", "on"].contains(w))
                .map(|(_, w)| *w)
                .collect();
            // "Go left" and "move down" on their own say too little.
            let enough = ["snap", "dock", "stick"].contains(first) || named(&others);
            (enough && own(&others)).then(|| Place::To(side(rest[at]).unwrap_or("free")))
        }
        "unsnap" | "undock" => own(rest).then_some(Place::To("free")),
        "make" => {
            let (last, rest) = rest.split_last()?;
            let how = match *last {
                "bigger" | "larger" | "taller" | "wider" => "bigger",
                "smaller" | "shorter" | "narrower" => "smaller",
                _ => return None,
            };
            let screen = rest.contains(&"screen");
            (own(rest) && !screen && (rest.is_empty() || named(rest))).then_some(Place::To(how))
        }
        "bigger" | "larger" if own(rest) && named(rest) => Some(Place::To("bigger")),
        "smaller" if own(rest) && named(rest) => Some(Place::To("smaller")),
        _ => None,
    }
}

/// "The next desktop", "desk 2": one of several, and not the folder.
fn which_desktop(words: &[&str]) -> bool {
    let before = [
        "next", "previous", "last", "other", "another", "new", "empty", "first", "second", "third",
        "fourth",
    ];
    let a_number = |w: &&str| {
        ["one", "two", "three", "four"].contains(w)
            || w.parse::<u32>().is_ok_and(|n| (1..=36).contains(&n))
    };
    words.iter().enumerate().any(|(at, w)| {
        ["desktop", "desk"].contains(w)
            && (at > 0 && before.contains(&words[at - 1])
                || words.get(at + 1).is_some_and(a_number))
    })
}

/// "Next workspace", "go to workspace 2", "a new virtual desktop".
fn another_workspace(words: &[&str]) -> Option<Place> {
    let about = words
        .iter()
        .any(|w| ["workspace", "workspaces"].contains(w))
        || words.contains(&"virtual") && words.iter().any(|w| w.starts_with("desktop"))
        || which_desktop(words);
    // "Give me 6 workspaces" is about how many there are.
    let how_many = words.iter().any(|w| ["workspaces", "desktops"].contains(w));
    if !about || words.len() > 7 {
        return None;
    }
    let mut place = None;
    for word in words {
        place = Some(match *word {
            "next" | "right" | "forward" => Place::Workspace("next"),
            "previous" | "last" | "left" | "back" => Place::Workspace("previous"),
            "new" | "another" | "empty" | "fresh" => Place::Workspace("new"),
            "first" | "one" => Place::WorkspaceNumber(1),
            "second" | "two" => Place::WorkspaceNumber(2),
            "third" | "three" => Place::WorkspaceNumber(3),
            "fourth" | "four" => Place::WorkspaceNumber(4),
            "other" => Place::Workspace("other"),
            "workspace" | "workspaces" | "virtual" | "desktop" | "desktops" | "desk" | "go"
            | "switch" | "jump" | "flip" | "bring" | "us" | "over" | "let's" | "lets"
            | "change" | "move" | "me" | "open" | "show" | "take" | "a" | "an" | "my"
            | "number" | "on" | "make" | "give" | "start" | "i" | "want" => continue,
            number => Place::WorkspaceNumber(number.parse().ok().filter(|n| (1..=36).contains(n))?),
        });
    }
    place.filter(|place| !(how_many && matches!(place, Place::WorkspaceNumber(_))))
}

/// "Smart terminal 40% of the screen", "take up the top third", "be a slim
/// line", "your usual size".
fn as_big_as(words: &[&str]) -> Option<Place> {
    let words: Vec<&str> = words.iter().map(|w| w.trim_matches(',')).collect();
    let itself = words.iter().any(|w| {
        [
            "terminal", "talkos", "yourself", "paco", "you", "your", "window", "box",
        ]
        .contains(w)
    }) || words.starts_with(&["take", "up"])
        || words.starts_with(&["be"]);
    let known = |w: &&str| {
        [
            "terminal", "smart", "talkos", "yourself", "paco", "you", "your", "window", "this",
            "box", "make", "be", "take", "up", "set", "keep", "want", "i", "a", "an", "as", "use",
            "with", "and", "on", "in", "my", "screen", "desktop", "height", "size", "tall", "high",
            "wide", "big", "about", "only", "back", "can", "should", "go", "get", "shrink", "down",
            "resize",
        ]
        .contains(w)
    };
    if !itself {
        return None;
    }
    let (mut side, mut size) = (None, None);
    let mut rest = words.iter().peekable();
    let mut halves = 0;
    while let Some(word) = rest.next() {
        let number = word.trim_end_matches('%').parse::<u32>().ok();
        match (*word, number) {
            ("top" | "bottom" | "left" | "right", _) => {
                side = ["top", "bottom", "left", "right"]
                    .into_iter()
                    .find(|s| s == word);
            }
            ("slim" | "thin" | "slimmest" | "thinnest", _) => size = Some(Place::To("slim")),
            ("line" | "bar" | "strip" | "just", _) => {}
            ("usual" | "normal" | "default", _) => size = Some(Place::To("usual")),
            ("half", _) => {
                halves += 1;
                size = Some(Place::Size(None, 50));
            }
            ("third", _) => size = Some(Place::Size(None, 33)),
            ("quarter", _) => size = Some(Place::Size(None, 25)),
            ("two" | "2", _) if rest.next_if(|w| **w == "thirds").is_some() => {
                size = Some(Place::Size(None, 67));
            }
            ("three" | "3", _) if rest.next_if(|w| **w == "quarters").is_some() => {
                size = Some(Place::Size(None, 75));
            }
            (_, Some(number)) if number <= 100 => {
                if !word.ends_with('%') && rest.next_if(|w| **w == "percent").is_none() {
                    return None;
                }
                size = Some(Place::Size(None, number));
            }
            _ if known(word) => {}
            _ => return None,
        }
    }
    Some(match size? {
        Place::Size(_, _) if halves == 1 && side.is_none() => Place::Size(None, 50),
        Place::Size(_, percent) if halves == 2 => Place::Size(side.or(Some("top")), percent),
        Place::Size(_, percent) => Place::Size(side, percent),
        to => to,
    })
}

/// "Put it along the bar", "smart terminal opposite the bar".
fn beside_the_dock(words: &[&str]) -> Option<Place> {
    if !words.iter().any(|w| ["bar", "dock", "taskbar"].contains(w))
        || words.iter().any(|w| ["top", "bottom", "left"].contains(w))
    {
        return None;
    }
    let mut place = None;
    for word in words {
        match *word {
            "opposite" | "across" | "away" | "other" => place = Some(Place::OppositeTheDock),
            "along" | "alongside" | "beside" | "next" | "against" | "near" => {
                place = place.or(Some(Place::AlongTheDock));
            }
            "put" | "snap" | "move" | "place" | "stick" | "dock" | "sit" | "go" | "bar"
            | "taskbar" | "task" | "ubuntu" | "smart" | "terminal" | "talkos" | "yourself"
            | "window" | "this" | "your" | "paco" | "from" | "side" | "right" | "on" | "screen"
            | "half" | "with" | "and" | "i" | "want" => {}
            _ => return None,
        }
    }
    place
}

impl Assistant {
    fn switch_workspace(&mut self, place: Place) -> Reply {
        let which = match place {
            Place::WorkspaceNumber(number) => number.to_string(),
            Place::Workspace(which) => which.to_string(),
            _ => return Reply::sorry(t!("place.i_dont_know_that_workspace")),
        };
        let outcome = self.run_quietly(&call("Workspace", &format!(" {which}")));
        // "(uint32 2,)"
        let now = outcome
            .stdout
            .rsplit(|c: char| !c.is_ascii_digit())
            .find(|n| !n.is_empty());
        match now {
            _ if !outcome.success() => Reply::sorry(t!("place.thats_up_to_the_desktop_and")),
            None | Some("0") => Reply::sorry(match which.as_str() {
                "previous" => t!("place.this_is_the_first_workspace").to_string(),
                "next" => t!("place.this_is_the_last_workspace_theres").to_string(),
                number => t!("place.theres_no_workspace_yet", number = number),
            }),
            Some(now) => Reply::say(t!("place.workspace", now = now)),
        }
    }

    pub(super) fn place(&mut self, place: Place) -> Reply {
        let percents;
        let mut first = None;
        let how: &str = match place {
            Place::Options => {
                return Reply::say(t!("place.drag_me_by_the_top_line"))
                    .choice(t!("place.top"), "snap to the top")
                    .choice(t!("place.bottom"), "snap to the bottom")
                    .choice(t!("place.left"), "snap to the left")
                    .choice(t!("place.right"), "snap to the right")
                    .choice(t!("place.loose_where_i_put_you"), "unsnap")
                    .choice(t!("place.bigger"), "make this window bigger")
                    .choice(t!("place.smaller"), "make this window smaller")
                    .choice(t!("place.a_slim_line"), "make this window a slim line")
                    .choice(
                        t!("place.the_usual_size"),
                        "make this window the usual size",
                    )
                    .choice(t!("place.always_on_top"), "stay on top")
                    .choice(t!("place.not_always_on_top"), "don't stay on top")
            }
            Place::Overview => {
                return match self.run_quietly(&call("Place", " overview")).success() {
                    true => Reply::say(t!("place.all_your_windows")).stepping_aside(),
                    false => self.show_windows(),
                }
            }
            Place::Workspace(_) | Place::WorkspaceNumber(_) => return self.switch_workspace(place),
            Place::Size(side, percent) => {
                percents = percent.to_string();
                first = side;
                &percents
            }
            Place::To(how) => how,
            Place::AlongTheDock | Place::OppositeTheDock => {
                let along = place == Place::AlongTheDock;
                match (pieces::now(&|c| self.look_up(c)).dock, along) {
                    (Some((true, Side::Bottom)), true) => "bottom",
                    (Some((true, Side::Left)), true) | (Some((true, Side::Right)), false) => "left",
                    (Some((true, Side::Right)), true) | (Some((true, Side::Left)), false) => {
                        "right"
                    }
                    (Some((true, _)), _) => "top",
                    _ => {
                        return Reply::say(t!("place.the_dock_is_out_of_sight"))
                            .choice(t!("place.top"), "snap to the top")
                            .choice(t!("place.bottom"), "snap to the bottom")
                            .choice(t!("place.left"), "snap to the left")
                            .choice(t!("place.right"), "snap to the right")
                    }
                }
            }
        };
        let was = self.look_up("gsettings get org.talkos.desktop window-place");
        let above = self.look_up("gsettings get org.talkos.desktop window-above");
        let rect = self.look_up("gsettings get org.talkos.desktop window-rect");
        let shares = ["height-share", "width-share"].map(|key| {
            let now = self.look_up(&format!("gsettings get org.talkos.desktop {key}"));
            (key, now.stdout.trim().to_string())
        });
        if let Some(side) = first {
            self.run_quietly(&call("Place", &format!(" {side}")));
        }
        let outcome = self.run_quietly(&call("Place", &format!(" {how}")));
        let sized = matches!(place, Place::Size(..) | Place::To("slim" | "usual"));
        if outcome.success() && sized && outcome.stdout.contains("false") {
            return Reply::sorry(t!("place.the_desktop_still_runs_an_older"));
        }
        if !outcome.success() {
            return Reply::sorry(t!("place.thats_up_to_the_desktop_and_2"));
        }
        let was = was.stdout.trim().trim_matches('\'').to_string();
        let back = match how {
            "above" | "not-above" => match above.stdout.trim() {
                "true" => call("Place", " above"),
                _ => call("Place", " not-above"),
            },
            _ if ["top", "bottom", "left", "right"].contains(&was.as_str()) => {
                let mut back = String::new();
                for (key, share) in shares.iter().filter(|(_, share)| !share.is_empty()) {
                    back.push_str(&format!("gsettings set org.talkos.desktop {key} {share}; "));
                }
                back + &call("Place", &format!(" {was}"))
            }
            _ => format!(
                "gsettings set org.talkos.desktop window-place free; \
                 gsettings set org.talkos.desktop window-rect '{}'; {}",
                rect.stdout.trim().replace('\'', ""),
                call("Place", " free")
            ),
        };
        let says = match how {
            "above" => t!("place.i_stay_on_top_of_other"),
            "not-above" => t!("place.other_windows_can_cover_me_now"),
            "free" => t!("place.loose_again_drag_me_where_you"),
            "bigger" => t!("place.bigger_ill_remember_it"),
            "smaller" => t!("place.smaller_ill_remember_it"),
            "slim" => match was.as_str() {
                "top" => t!("place.just_a_line_now_i_open"),
                "bottom" => t!("place.just_a_line_pull_the_top"),
                // At a side there is no such edge to pull.
                _ => t!("place.just_a_line_say_it"),
            },
            "usual" => t!("place.my_usual_size_again"),
            _ if sized => t!("place.that_big_and_next_time_too"),
            _ => t!("place.here_and_next_time_too_unsnap"),
        };
        self.remember_change(says, "where I am".into(), Vec::new(), vec![back])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_window_and_no_other() {
        for (said, place) in [
            ("snap to the top", Some("top")),
            ("snap to the bottom.", Some("bottom")),
            ("snap left", Some("left")),
            ("snap yourself to the right side", Some("right")),
            ("dock the smart terminal at the bottom", Some("bottom")),
            ("move this window to the top", Some("top")),
            ("put the talkos window on the left", Some("left")),
            ("unsnap", Some("free")),
            ("make this window bigger", Some("bigger")),
            ("make it bigger", Some("bigger")),
            ("make the smart terminal smaller", Some("smaller")),
            ("stay on top", Some("above")),
            ("don't stay on top", Some("not-above")),
            ("make the screen bigger", None),
            ("make the text bigger", None),
            ("move firefox to the left", None),
            ("snap firefox to the left", None),
            ("move the report to documents", None),
            ("go to the top", None),
            ("make a folder", None),
            ("make the text 40% bigger", None),
            ("set the volume to 40%", None),
            ("make a slim folder", None),
            ("terminal on the right", Some("right")),
            ("make this window a slim line", Some("slim")),
            ("be a slim line at the top", Some("slim")),
            ("make this window the usual size", Some("usual")),
            ("terminal on top", Some("top")),
            ("open the terminal", None),
            ("terminal", None),
        ] {
            let want = place.map(Place::To);
            assert_eq!(understand(said), want, "{said}");
        }
        assert_eq!(understand("window options"), Some(Place::Options));
        for (said, place) in [
            ("put it along the bar", Some(Place::AlongTheDock)),
            (
                "smart terminal right along the bar",
                Some(Place::AlongTheDock),
            ),
            (
                "smart terminal opposite the bar",
                Some(Place::OppositeTheDock),
            ),
            (
                "put the terminal opposite the dock",
                Some(Place::OppositeTheDock),
            ),
            ("snap next to the dock", Some(Place::AlongTheDock)),
            ("put firefox next to the dock", None),
            ("next workspace", Some(Place::Workspace("next"))),
            ("switch to workspace 2", Some(Place::WorkspaceNumber(2))),
            ("give me 6 workspaces", None),
            ("open a new virtual desktop", Some(Place::Workspace("new"))),
            ("go to the next desktop", Some(Place::Workspace("next"))),
            ("take me to desk 2", Some(Place::WorkspaceNumber(2))),
            (
                "switch to the other desktop",
                Some(Place::Workspace("other")),
            ),
            ("back to desktop 1", Some(Place::WorkspaceNumber(1))),
            ("open the desktop", None),
            ("go to the desktop", None),
            ("go to my desktop folder", None),
            ("what is a workspace", None),
            (
                "half smart terminal half desktop",
                Some(Place::Size(Some("top"), 50)),
            ),
            (
                "smart terminal on the top half",
                Some(Place::Size(Some("top"), 50)),
            ),
            (
                "make the smart terminal 40% of the screen",
                Some(Place::Size(None, 40)),
            ),
            (
                "take up the bottom third",
                Some(Place::Size(Some("bottom"), 33)),
            ),
            ("add the bar", None),
        ] {
            assert_eq!(understand(said), place, "{said}");
        }
    }
}
