//! Open windows by name: show, minimize, close and put them side by side.
//!
//! GNOME lets no program touch another's windows, so the TalkOS extension does
//! it, from a fixed list of actions. Closing asks the app, which can still ask
//! about unsaved work. Stopping one by force is separate and always asks.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::engine::{Assistant, Pending, Session};
use super::intent::Zoom;
use super::reply::Reply;
use super::voice;
use crate::core::text::shorten;

use crate::core::desktop::apps::{self, Found};
use crate::core::desktop::preferences::{Ask, To};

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Order {
    Do(Move, Which),
    SideBySide(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Window {
    pub(super) id: u64,
    pub(super) app: String,
    pub(super) title: String,
    hidden: bool,
}

impl Window {
    pub(super) fn is_showing(&self) -> bool {
        !self.hidden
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

pub(super) fn call(method: &str, rest: &str) -> String {
    format!(
        "key=\"$(cat \"$XDG_RUNTIME_DIR/talkos-desktop-key\")\" && gdbus call --session \
         --timeout 2 --dest org.talkos.Desktop --object-path /org/talkos/Desktop \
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

/// Brings the TalkOS window to the front. Says true when it wasn't there yet.
pub fn front_command() -> String {
    place_command("front")
}

/// Something for the window of TalkOS itself, in a word that the extension
/// knows.
pub fn place_command(how: &str) -> String {
    call("Place", &format!(" {how}"))
}

/// Its key is there for as long as it runs.
pub fn extension_runs() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| {
        std::path::Path::new(&dir)
            .join("talkos-desktop-key")
            .exists()
    })
}

/// Lists the open windows, and shows that the extension runs.
pub fn list_command() -> String {
    call("Windows", "")
}

pub(super) fn act_command(id: u64, action: &str) -> String {
    call("Act", &format!(" {id} {action}"))
}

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

    pub(super) fn act_on(&self, id: u64, action: &str) -> bool {
        let outcome = self.run_quietly(&act_command(id, action));
        outcome.success() && !outcome.stdout.contains("false")
    }

    pub(super) fn show_windows(&mut self) -> Reply {
        let open = self.windows();
        if open.is_empty() {
            return Reply::say("I see no open windows.");
        }
        which_one(&open, |id| format!("show window {id}"))
    }

    pub(super) fn switch_window(&mut self, said: &str) -> Option<Reply> {
        let open = self.windows();
        let window = self.named(&open, said).into_iter().next()?;
        self.act_on(window.id, "show")
            .then(|| Reply::say(format!("Here's {}.", window.app)).stepping_aside())
    }

    /// The windows someone means by a name: a number from a list, an app, an
    /// app by its everyday name ("the browser"), or words in a title.
    fn named<'w>(&self, open: &'w [Window], said: &str) -> Vec<&'w Window> {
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

    pub(super) fn order_windows(&mut self, session: &mut Session, order: Order) -> Reply {
        let open = self.windows();
        if open.is_empty() {
            return if self.look_up(&list_command()).success() {
                Reply::say("No windows are open.")
            } else {
                Reply::sorry(
                    "I can't reach the windows on this desktop. If TalkOS was just installed, \
                     that works from your next login.",
                )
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
                    return Reply::sorry(format!(
                        "I see no window for {said}, so I left them all."
                    ));
                }
                open.iter().filter(|w| !keep.contains(&w.id)).collect()
            }
        };
        if chosen.is_empty() {
            return match which {
                Which::Named(said) => Reply::sorry(format!("I see no open window for {said}.")),
                _ => Reply::say("There's nothing else open."),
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
                reply.text = format!("There are {} of those. Which one?", chosen.len());
                reply.choice("All of them", "yes")
            }
            Move::Close if several => {
                let list: Vec<String> = chosen.iter().map(|w| w.label()).collect();
                let count = chosen.len();
                session.pending = Some(Pending::Windows { ids, action });
                Reply::ask(
                    format!("Close these {count}? An app with unsaved work will ask you first."),
                    "yes",
                )
                .details(list.join("\n"))
            }
            Move::Force => {
                let name = chosen[0].app.clone();
                session.pending = Some(Pending::Windows { ids, action });
                Reply::ask(
                    format!("Stop {name} by force? Anything you haven't saved in it is lost."),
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

    pub(super) fn finish_windows(&mut self, ids: &[u64], action: Move) -> Reply {
        let before = self.windows();
        let done: Vec<u64> = ids
            .iter()
            .copied()
            .filter(|id| self.act_on(*id, action.name()))
            .collect();
        if done.is_empty() && !ids.is_empty() {
            return Reply::sorry(match action {
                Move::Back => "I don't know where that window was before.",
                _ => "That window didn't listen.",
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
        let undo = done.iter().rev().map(|id| act_command(*id, way_back));
        self.remember_change(
            voice::done(),
            "the windows".into(),
            Vec::new(),
            undo.collect(),
        )
    }

    /// Asked to close is not closed yet: an app may want to know what to do
    /// with unsaved work.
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
                [one] => format!("Closed {}.", name(*one).unwrap_or_default()),
                many => format!("Closed {} windows.", many.len()),
            }),
            [one, ..] => {
                self.act_on(one.id, "show");
                Reply::say(format!(
                    "{} is still open. It probably wants to know about unsaved work, so have a look.",
                    one.app
                ))
                .stepping_aside()
            }
        }
    }

    /// Make everything on the screen bigger or smaller. GNOME then asks
    /// whether to keep it, and goes back by itself without an answer.
    pub(super) fn scale(&mut self, zoom: Zoom) -> Reply {
        let wish = match zoom {
            Zoom::More => "bigger".to_string(),
            Zoom::Less => "smaller".to_string(),
            Zoom::Percent(percent) => percent.to_string(),
        };
        let outcome = self.run_quietly(&call("Scale", &format!(" {wish}")));
        // "(uint32 125, uint32 100)": how big it is now, and how big it was.
        let numbers: Vec<u32> = outcome
            .stdout
            .replace("uint32", "")
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let (now, was) = match numbers.as_slice() {
            [now, was] if outcome.success() => (*now, *was),
            _ => {
                return self.change_setting(&Ask {
                    setting: "text size".to_string(),
                    to: if zoom == Zoom::Less {
                        To::Less
                    } else {
                        To::More
                    },
                })
            }
        };
        if now == was {
            let end = if zoom == Zoom::Less {
                "smaller"
            } else {
                "bigger"
            };
            return Reply::say(format!(
                "This screen is at {was}% and doesn't go any {end}. The text still can."
            ))
            .choice("Bigger text", "make the text bigger");
        }
        let undo = vec![call("Scale", &format!(" {was}"))];
        self.remember_change(
            &format!(
                "The screen is at {now}% now. Tell it to keep that, or it goes back by itself."
            ),
            "screen size".into(),
            Vec::new(),
            undo,
        )
        .choice("Bigger", "make the screen bigger")
        .choice("Smaller", "make the screen smaller")
        .stepping_aside()
    }

    fn side_by_side(&mut self, open: &[Window], left: &str, right: &str) -> Reply {
        let Some(first) = self.named(open, left).first().map(|w| w.id) else {
            return Reply::sorry(format!("I see no open window for {left}."));
        };
        let second = self
            .named(open, right)
            .iter()
            .map(|w| w.id)
            .find(|id| *id != first);
        let Some(second) = second else {
            return Reply::sorry(format!("I see no open window for {right}."));
        };
        if !(self.act_on(first, "left") && self.act_on(second, "right")) {
            return Reply::sorry("Those windows didn't listen.");
        }
        let undo = vec![act_command(second, "back"), act_command(first, "back")];
        self.remember_change(voice::done(), "the windows".into(), Vec::new(), undo)
            .stepping_aside()
    }
}

fn which_one<'w>(
    windows: impl IntoIterator<Item = &'w Window>,
    say: impl Fn(u64) -> String,
) -> Reply {
    windows
        .into_iter()
        .take(9)
        .fold(Reply::say("Which one?"), |reply, window| {
            reply.choice(window.label(), say(window.id))
        })
}

/// Read `([(uint64 7, 'Files', 'Home', ''), (9, "it's", 'x', 'hidden')],)`.
pub(super) fn read_windows(text: &str) -> Vec<Window> {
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
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
