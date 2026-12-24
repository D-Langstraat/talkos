//! What is on the dock and how it lies there: icons in the middle or at the
//! start, all along the side or only as long as they need, and which apps.

use super::engine::Assistant;
use super::pieces::Wish as Piece;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::pieces::{self, Side, Wish as Change};
use crate::core::desktop::preferences::{Ask, To};
use crate::core::exec::plan::quote;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    Change(Change),
    /// "The icons to the left": the start of a dock at the bottom, or the
    /// dock itself when they are there already.
    IconsLeft,
    /// Apps to keep on the dock, or to take off it, as they were said.
    Keep(Vec<String>, bool),
}

const DOCK: &[&str] = &["dock", "taskbar", "launcher", "sidebar"];
const MIDDLE: &[&str] = &[
    "center",
    "centre",
    "centered",
    "centred",
    "centering",
    "centring",
    "middle",
];
const NOT: &[&str] = &[
    "don't", "dont", "not", "stop", "no", "without", "hide", "never", "isn't", "uncenter",
    "uncentre",
];
/// Words that change nothing about what is wanted.
const SMALL: &[&str] = &[
    "the", "a", "an", "my", "to", "at", "on", "in", "of", "off", "please", "can", "could", "you",
    "i", "i'd", "like", "would", "it", "its", "screen", "desktop", "ubuntu", "ubuntu's", "me",
    "is", "are", "be", "all", "with", "and", "just", "now", "hey", "paco", "go", "for", "that",
    "so", "should", "instead", "bar", "along", "want", "need", "make", "put", "move", "set",
    "place", "have", "get", "show", "change", "keep", "side", "icons", "icon", "apps", "app",
    "programs", "them", "from", "again", "back", "align", "aligned", "line", "up", "bottom", "let",
    "this", "way", "whole", "entire", "as", "do", "turn", "switch", "over", "into", "bring",
    "items", "things", "stuff", "position", "located", "sit", "stay", "being",
];

/// `words` are lower case, and the dock is one word in them. `desktop` says
/// that the desktop was named too.
pub(super) fn understand(words: &[&str], desktop: bool) -> Option<Wish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let fits = |more: &[&[&str]]| {
        words.iter().all(|w| {
            SMALL.contains(w) || DOCK.contains(w) || more.iter().any(|list| list.contains(w))
        })
    };
    let icons = has(&["icons", "icon", "apps"]);
    let dock = has(DOCK);
    if has(MIDDLE) || has(&["uncenter", "uncentre"]) {
        // Icons without another word are those on the dock: the ones on the
        // desktop lie in a grid.
        let about = dock || (icons && !desktop);
        return (about && fits(&[MIDDLE, NOT])).then(|| Wish::Change(Change::Centered(!has(NOT))));
    }
    if !dock {
        return None;
    }
    if icons && has(&["left", "start", "beginning"]) && fits(&[&["left", "start", "beginning"]]) {
        return Some(match has(&["left"]) {
            true => Wish::IconsLeft,
            false => Wish::Change(Change::Centered(false)),
        });
    }
    const LONG: &[&str] = &[
        "stretch",
        "stretched",
        "stretches",
        "stretching",
        "full",
        "full-width",
        "width",
        "length",
        "height",
        "across",
        "edge",
        "longer",
        "long",
        "wider",
        "wide",
        "fill",
        "panel",
        "mode",
        "taller",
    ];
    const SHORT: &[&str] = &[
        "shorter", "short", "float", "floating", "shrink", "mac", "only", "long", "narrower",
        "fit", "than", "macbook", "wide", "their",
    ];
    let shorter = has(&["shorter", "float", "floating", "shrink", "narrower"])
        || has(&["mac"]) && has(&["like"]);
    if shorter && fits(&[SHORT]) {
        return Some(Wish::Change(Change::Long(false)));
    }
    let longer = has(&[
        "stretch",
        "stretched",
        "full",
        "full-width",
        "across",
        "longer",
        "wider",
        "edge",
        "fill",
    ]) || has(&["panel"]) && has(&["mode"]);
    if longer && fits(&[LONG, NOT]) {
        return Some(Wish::Change(Change::Long(!has(NOT))));
    }
    apps_to_keep(words)
}

/// "Pin Firefox and Files to the taskbar", "take the help icon off the dock".
fn apps_to_keep(words: &[&str]) -> Option<Wish> {
    const BEFORE: &[&str] = &[
        "please", "hey", "paco", "can", "could", "would", "you", "i", "want", "to", "i'd", "like",
        "just", "now", "and", "need",
    ];
    let start = words.iter().position(|w| !BEFORE.contains(w))?;
    let words = &words[start..];
    let on = match words[0] {
        "pin" | "add" | "put" | "keep" | "stick" | "place" | "show" | "attach" => true,
        "unpin" | "remove" | "take" | "delete" | "hide" | "detach" | "lose" | "kick" => false,
        _ => return None,
    };
    let at = words.iter().position(|w| DOCK.contains(w))?;
    // Nothing but politeness may follow.
    let after = &words[at + 1..];
    if !after
        .iter()
        .all(|w| ["please", "for", "me", "too", "again", "now"].contains(w))
    {
        return None;
    }
    let mut end = at;
    let mut joined = false;
    while end > 1
        && [
            "to", "on", "onto", "in", "into", "from", "off", "of", "out", "the", "my", "ubuntu",
        ]
        .contains(&words[end - 1])
    {
        end -= 1;
        joined |= !["the", "my", "ubuntu"].contains(&words[end]);
    }
    if !joined {
        return None;
    }
    let mut names = vec![Vec::new()];
    for word in &words[1..end] {
        match *word {
            "and" | "&" => names.push(Vec::new()),
            "the" | "my" | "a" | "an" | "icon" | "icons" | "app" | "shortcut" | "for" | "down"
            | "back" | "of" | "logo" => {}
            word => names.last_mut()?.push(word),
        }
    }
    let names: Vec<String> = names
        .iter()
        .filter(|name| !name.is_empty())
        .map(|name| name.join(" "))
        .collect();
    let sides = ["left", "right", "top", "bottom", "it", "them", "this"];
    (!names.is_empty() && !names.iter().any(|name| sides.contains(&name.as_str())))
        .then_some(Wish::Keep(names, on))
}

/// What lies on the dock without being an app someone put there.
fn part_of_the_dock(name: &str) -> Option<&'static str> {
    Some(match name {
        "trash" | "trash can" | "bin" | "recycle bin" | "wastebasket" => "trash in the dock",
        "cd" | "dvd" | "cd drive" | "dvd drive" | "disc" | "disk" | "disks" | "drive"
        | "drives" | "usb" | "usb drive" | "usb drives" | "usb stick" | "volumes" | "cdrom" => {
            "drives in the dock"
        }
        "show apps" | "show apps button" | "apps button" | "app grid" | "app menu" | "ubuntu"
        | "ubuntu button" | "start button" => "apps button in the dock",
        _ => return None,
    })
}

/// "['a.desktop', 'b.desktop']" as names.
fn read_list(value: &str) -> Vec<String> {
    value
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn write_list(ids: &[String]) -> String {
    let ids: Vec<String> = ids.iter().map(|id| format!("'{id}'")).collect();
    match ids.is_empty() {
        true => "@as []".into(),
        false => format!("[{}]", ids.join(", ")),
    }
}

impl Assistant {
    pub(super) fn on_the_dock(&mut self, wish: Wish) -> Reply {
        match wish {
            Wish::Change(change) => self.pieces(Piece::Change(change)),
            Wish::IconsLeft => {
                let now = pieces::now(&|c| self.look_up(c));
                let at_the_bottom = now.dock.is_some_and(|(_, side)| side == Side::Bottom);
                self.pieces(Piece::Change(if at_the_bottom && now.centered {
                    Change::Centered(false)
                } else {
                    Change::DockAt(Side::Left)
                }))
            }
            Wish::Keep(names, on) => self.keep_on_the_dock(&names, on),
        }
    }

    fn keep_on_the_dock(&mut self, names: &[String], on: bool) -> Reply {
        if let [name] = names {
            if let Some(setting) = part_of_the_dock(name) {
                return self.change_setting(&Ask {
                    setting: setting.into(),
                    to: if on { To::On } else { To::Off },
                });
            }
        }
        let get = "gsettings get org.gnome.shell favorite-apps";
        let before = self.look_up(get);
        if !before.success() {
            return Reply::sorry("This desktop has no dock that I know.");
        }
        let before = before.stdout.trim().to_string();
        let mut ids = read_list(&before);
        let file = |app: &App| format!("{}.desktop", app.id);
        // Only what is there can be taken off.
        let installed: Vec<App> = (self.parts.apps)()
            .into_iter()
            .filter(|app| on || ids.contains(&file(app)))
            .collect();
        let (mut done, mut already) = (Vec::new(), Vec::new());
        for name in names {
            let app = match apps::find(&installed, name) {
                Found::One(app) => app,
                Found::Several(options) => {
                    let to = if on { "to" } else { "from" };
                    let verb = if on { "add" } else { "remove" };
                    return options.into_iter().take(4).fold(
                        Reply::ask_back(format!("Which {name} do you mean?")),
                        |reply, app| {
                            let say = format!("{verb} {} {to} the dock", app.name);
                            reply.choice(app.name, say)
                        },
                    );
                }
                Found::Nothing if on => {
                    return Reply::sorry(format!(
                        "I can't find an app called {name}, so nothing has changed."
                    ))
                }
                Found::Nothing => {
                    return Reply::sorry(format!(
                        "There's no {name} pinned to the dock. An app that's only running leaves \
                         it when you close it."
                    ))
                }
            };
            let id = file(&app);
            match (on, ids.contains(&id)) {
                (true, true) => already.push(app.name),
                (true, false) => {
                    ids.push(id);
                    done.push(app.name);
                }
                _ => {
                    ids.retain(|there| *there != id);
                    done.push(app.name);
                }
            }
        }
        if done.is_empty() {
            return Reply::say(format!("{} is on the dock already.", already.join(" and ")));
        }
        let set = |value: &str| {
            format!(
                "gsettings set org.gnome.shell favorite-apps {}",
                quote(value)
            )
        };
        let outcome = self.run_quietly(&set(&write_list(&ids)));
        if !outcome.success() {
            return Reply::sorry("That didn't change.").details(outcome.stderr);
        }
        let which = done.join(" and ");
        let are = if done.len() == 1 { "is" } else { "are" };
        let says = match on {
            true => format!("{which} {are} on the dock now."),
            false => format!("{which} {are} off the dock. What's running still shows there."),
        };
        self.remember_change(&says, "the dock".into(), Vec::new(), vec![set(&before)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::pieces;

    fn said(text: &str) -> Option<Wish> {
        match pieces::understand(text)? {
            Piece::OnTheDock(wish) => Some(wish),
            _ => None,
        }
    }

    #[test]
    fn icons_in_the_middle_in_many_words() {
        for text in [
            "make icons in taskbar centered",
            "center the taskbar icons",
            "center the icons in the task bar",
            "centre the dock",
            "put the icons in the middle of the dock",
            "i want the taskbar icons in the middle",
            "can you center my taskbar",
            "taskbar icons centered",
            "center the icons",
            "make the ubuntu bar centered",
            "move the apps to the center of the taskbar",
            "put my apps in the middle of the task bar please",
        ] {
            let wish = Some(Wish::Change(Change::Centered(true)));
            assert_eq!(said(text), wish, "{text}");
        }
        for text in [
            "don't center the taskbar icons",
            "stop centering the taskbar",
            "uncenter the dock icons",
            "put the dock icons at the start",
        ] {
            let wish = Some(Wish::Change(Change::Centered(false)));
            assert_eq!(said(text), wish, "{text}");
        }
        assert_eq!(
            said("move the taskbar icons to the left"),
            Some(Wish::IconsLeft)
        );
    }

    #[test]
    fn as_long_as_the_screen_or_as_its_icons() {
        for (text, long) in [
            ("make the taskbar stretch all the way across", true),
            ("make the dock full width", true),
            ("make the taskbar longer", true),
            ("don't stretch the dock", false),
            ("make the dock shorter", false),
            ("make the dock float like a mac", false),
        ] {
            let wish = Some(Wish::Change(Change::Long(long)));
            assert_eq!(said(text), wish, "{text}");
        }
    }

    #[test]
    fn apps_go_on_and_off_the_dock() {
        let keep = |names: &[&str], on| {
            let names = names.iter().map(|n| n.to_string()).collect();
            Some(Wish::Keep(names, on))
        };
        for (text, wish) in [
            ("pin firefox to the taskbar", keep(&["firefox"], true)),
            ("add text editor to the dock", keep(&["text editor"], true)),
            (
                "please put firefox and files on the dock",
                keep(&["firefox", "files"], true),
            ),
            ("remove the help icon from the dock", keep(&["help"], false)),
            ("take help off the taskbar", keep(&["help"], false)),
            ("get rid of the cd in the dock", keep(&["cd"], false)),
            ("unpin files from my task bar", keep(&["files"], false)),
        ] {
            assert_eq!(said(text), wish, "{text}");
        }
    }

    #[test]
    fn other_sentences_are_left_alone() {
        for text in [
            "center the title in my document",
            "center the picture",
            "put the window in the middle",
            "center the icons on the desktop",
            "what is in the middle of the dock",
            "remove the dock",
            "add the dock at the bottom",
            "how do i center the dock icons",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn the_list_of_the_desktop_is_read_and_written() {
        let ids = read_list("['a_b.desktop', 'org.gnome.Nautilus.desktop']");
        assert_eq!(ids, ["a_b.desktop", "org.gnome.Nautilus.desktop"]);
        assert_eq!(
            write_list(&ids),
            "['a_b.desktop', 'org.gnome.Nautilus.desktop']"
        );
        assert_eq!(read_list("@as []").len(), 0);
        assert_eq!(write_list(&[]), "@as []");
    }
}
