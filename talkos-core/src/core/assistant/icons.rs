//! Icons on the desktop: the home folder, the trash and drives, which are
//! settings of Ubuntu's desktop, and a shortcut to any app, file or folder.

use std::path::{Path, PathBuf};

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::preferences::{Ask, To};
use crate::core::exec::plan::quote;
use crate::core::paths;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wish {
    /// What the icon is for, as it was said.
    pub what: String,
    pub on: bool,
    /// They said icon or shortcut, so a file itself stays where it is.
    pub shortcut: bool,
}

const ICON: &[&str] = &["icon", "icons", "shortcut", "shortcuts", "link", "launcher"];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let words: Vec<&str> = low.split_whitespace().filter(|w| *w != "please").collect();
    let (first, rest) = words.split_first()?;
    let on = match *first {
        "put" | "add" | "make" | "create" | "show" | "place" | "pin" | "get" | "give" => true,
        "remove" | "take" | "hide" | "delete" => false,
        _ => return None,
    };
    // "… on my desktop", also in the middle: "an icon on the desktop for home"
    let at = rest.iter().position(|w| *w == "desktop")?;
    let mut start = at;
    while start > 0
        && ["on", "onto", "to", "from", "off", "the", "my", "of"].contains(&rest[start - 1])
    {
        start -= 1;
    }
    if start == at {
        return None;
    }
    let mut left: Vec<&str> = rest[..start].to_vec();
    left.extend(&rest[at + 1..]);
    let shortcut = left.iter().any(|w| ICON.contains(w));
    left.retain(|w| {
        !ICON.contains(w)
            && ![
                "a", "an", "the", "my", "for", "to", "me", "off", "desktop", "app", "of", "it",
            ]
            .contains(w)
    });
    // "Desktop icons" as such, or a sentence about something else.
    if left.is_empty() || left.len() > 6 {
        return None;
    }
    let what = left.join(" ");
    // The user's own spelling, for names of files.
    let what = text
        .to_lowercase()
        .find(&what)
        .and_then(|i| text.get(i..i + what.len()))
        .map_or(what.clone(), str::to_string);
    Some(Wish { what, on, shortcut })
}

/// The setting that shows it, for what Ubuntu can put there itself.
fn setting_for(what: &str) -> Option<&'static str> {
    Some(match what.to_lowercase().as_str() {
        "home" | "home folder" | "home directory" | "directory" | "user folder"
        | "personal folder" | "files" => "home icon",
        "trash" | "trash can" | "bin" | "recycle bin" | "wastebasket" => "trash icon",
        "drives" | "drive" | "disks" | "usb" | "usb drives" | "usb sticks" | "volumes" => {
            "drive icons"
        }
        _ => return None,
    })
}

impl Assistant {
    /// `None` when it isn't about an icon after all: "put notes.txt on the
    /// desktop" moves the file.
    pub(super) fn icon(&mut self, wish: &Wish) -> Option<Reply> {
        if let Some(setting) = setting_for(&wish.what) {
            return Some(self.change_setting(&Ask {
                setting: setting.into(),
                to: if wish.on { To::On } else { To::Off },
            }));
        }
        let desktop = self.known_folder("desktop")?;
        if !wish.on {
            return self.take_off(&wish.what, &desktop);
        }
        if let Found::One(app) = apps::find(&(self.parts.apps)(), &wish.what) {
            return Some(self.app_icon(&app, &desktop));
        }
        if !wish.shortcut {
            return None;
        }
        let target = self.thing(&wish.what)?;
        let name = target.file_name()?.to_string_lossy().into_owned();
        let place = desktop.join(&name);
        if place.symlink_metadata().is_ok() {
            return Some(Reply::say(format!("{name} is on the desktop already.")));
        }
        let made = self.run_quietly(&format!(
            "ln -s -- {} {}",
            quote(&target.to_string_lossy()),
            quote(&place.to_string_lossy())
        ));
        Some(if made.success() {
            self.icon_made(&name, &place)
        } else {
            Reply::sorry(format!("I couldn't put {name} there.")).details(made.stderr)
        })
    }

    fn app_icon(&mut self, app: &App, desktop: &Path) -> Reply {
        let Some(file) = app.file.file_name() else {
            return Reply::sorry(format!("I can't find where {} starts from.", app.name));
        };
        let place = desktop.join(file);
        if place.exists() {
            return Reply::say(format!("{} is on the desktop already.", app.name));
        }
        let to = quote(&place.to_string_lossy());
        // Ubuntu starts one from the desktop only when it is marked as
        // trusted, and it is: this is the file that the menu uses.
        let made = self.run_quietly(&format!(
            "cp -- {} {to} && chmod u+x -- {to} && gio set -- {to} metadata::trusted true",
            quote(&app.file.to_string_lossy())
        ));
        if made.success() {
            self.icon_made(&app.name, &place)
        } else {
            Reply::sorry(format!("I couldn't put {} there.", app.name)).details(made.stderr)
        }
    }

    fn icon_made(&mut self, name: &str, place: &Path) -> Reply {
        self.remember_change(
            &format!("{name} is on the desktop."),
            format!("{name} on the desktop"),
            Vec::new(),
            vec![format!("gio trash -- {}", quote(&place.to_string_lossy()))],
        )
    }

    /// Only shortcuts go this way. A real file on the desktop is a file.
    fn take_off(&mut self, what: &str, desktop: &Path) -> Option<Reply> {
        let wanted = what.to_lowercase();
        let app = match apps::find(&(self.parts.apps)(), what) {
            Found::One(app) => app.file.file_name().map(|f| f.to_os_string()),
            _ => None,
        };
        let entry = std::fs::read_dir(desktop).ok()?.flatten().find(|entry| {
            let name = entry.file_name();
            let is_link = entry.file_type().is_ok_and(|t| t.is_symlink());
            app.as_ref() == Some(&name)
                || (is_link && name.to_string_lossy().to_lowercase().contains(&wanted))
        })?;
        let path = entry.path();
        let gone = self.run_quietly(&format!("gio trash -- {}", quote(&path.to_string_lossy())));
        Some(if gone.success() {
            Reply::say("Off the desktop. What it points at stays where it is.")
        } else {
            Reply::sorry("I couldn't take that off.").details(gone.stderr)
        })
    }

    /// A folder or file by everyday name, path, or a name under home.
    fn thing(&self, said: &str) -> Option<PathBuf> {
        let bare = said
            .trim_end_matches(" folder")
            .trim_end_matches(" file")
            .trim_end_matches(" document");
        let direct = self.parts.home.join(paths::expand_home(bare));
        if direct.exists() && !bare.is_empty() {
            return Some(direct);
        }
        if let Some(folder) = self.known_folder(&bare.to_lowercase()) {
            return Some(folder);
        }
        let query = crate::core::files::find::Query {
            words: bare.split_whitespace().map(str::to_string).collect(),
            ..Default::default()
        };
        crate::core::files::find::search(&self.parts.home, &query, 1)
            .pop()
            .map(|hit| hit.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked_for_in_plain_words() {
        for (said, wish) in [
            (
                "put a icon on the desktop for home",
                Some(("home", true, true)),
            ),
            ("put a home icon on my desktop", Some(("home", true, true))),
            ("put Firefox on the desktop", Some(("Firefox", true, false))),
            (
                "add a shortcut to Firefox on my desktop",
                Some(("Firefox", true, true)),
            ),
            ("make a desktop shortcut for the calculator", None),
            (
                "add an icon for my downloads folder to the desktop",
                Some(("downloads folder", true, true)),
            ),
            (
                "show the trash on the desktop",
                Some(("trash", true, false)),
            ),
            (
                "take the trash off the desktop",
                Some(("trash", false, false)),
            ),
            (
                "remove the home icon from my desktop",
                Some(("home", false, true)),
            ),
            ("show me the desktop", None),
            ("put the dock on the left", None),
            ("make a folder called trips", None),
        ] {
            let want = wish.map(|(what, on, shortcut)| Wish {
                what: what.into(),
                on,
                shortcut,
            });
            assert_eq!(understand(said), want, "{said}");
        }
    }
}
