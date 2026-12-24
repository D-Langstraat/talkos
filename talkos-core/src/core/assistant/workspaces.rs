//! Windows go to another workspace: "move firefox to desktop 1", "bring the
//! calculator over here", "send this to the other desktop".
//!
//! People say desktop, desk, workspace or screen. With more than one monitor a
//! screen is a real one, and the extension knows how many there are.

use crate::t;

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::call;
use crate::core::exec::plan::quote;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum To {
    Number(u32),
    Here,
    Other,
    Next,
    Previous,
    New,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wish {
    /// `None` is the one that was used last.
    pub window: Option<String>,
    pub to: To,
    /// They said screen, which can be a monitor.
    pub a_screen: bool,
}

const PLACES: &[&str] = &[
    "workspace",
    "desktop",
    "desk",
    "screen",
    "monitor",
    "display",
];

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

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split_whitespace()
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
    // Files and icons go to the desktop, which is a folder.
    let not_a_window = [
        "icon",
        "icons",
        "file",
        "folder",
        "shortcut",
        "dock",
        "clock",
        "bar",
        "photo",
        "photos",
        "picture",
        "pictures",
        "wallpaper",
        "background",
        "document",
        "documents",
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
    })
}

/// Where the words for the place begin, and which one it is.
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

impl Assistant {
    pub(super) fn send_window(&mut self, wish: &Wish) -> Reply {
        let open = self.windows();
        let window = match &wish.window {
            Some(said) => self.named(&open, said).into_iter().next(),
            None => open.first(),
        };
        let Some(window) = window else {
            return Reply::sorry(match &wish.window {
                Some(said) => t!("windows.i_see_no_open_window_for", said = said),
                None => t!("windows.no_windows_are_open").to_string(),
            });
        };
        let (id, name) = (window.id, window.app.clone());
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
            .split(|c: char| !c.is_ascii_digit())
            .filter(|n| !n.is_empty() && *n != "32")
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn windows_go_to_another_desktop() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/to_a_workspace.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!(
            "../../../tests/people/to_a_workspace_unseen.tsv"
        ));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }
}
