//! Next to "Open it" a file has two ways to be kept somewhere else: the usual
//! window that asks where and under which name, and one press into the folder
//! they like best. Both make a copy, so the file stays where it was, and
//! nothing that is already there is ever written over.

use super::engine::{pick, Assistant};
use super::reply::{Choice, Reply};
use super::the_file::Wanted;
use crate::core::exec::plan::quote;
use crate::core::files::find::Kind;
use crate::core::paths;
use crate::t;
use std::path::{Path, PathBuf};

/// Asks where with the desktop's own window, where there is one.
pub const WHERE: &str = " as…";
/// Lets them point at the folder for one press.
pub const CHOOSE: &str = "choose a folder for the save button";
/// What that window's answer is said with.
pub const ALWAYS: &str = "the save button saves to ";

const START: &str = "save a copy of ";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    /// One file into one folder, or under a name of its own there.
    Copy { what: String, to: String },
    /// Where to is still open.
    Where(String),
    /// Into which folder one press puts it from now on.
    Always(String),
    /// It reads like that, and only a folder that is there makes it so.
    Perhaps(String),
    /// They want to point at that one.
    Choose,
}

/// The words of the button that asks where, with the file in it.
pub fn asks_where(say: &str) -> Option<&str> {
    let what = say.strip_prefix(START)?.strip_suffix(WHERE)?;
    Some(what.trim().trim_matches('"'))
}

/// "2", or "save as", with that button in sight. The window that shows the
/// buttons opens the one that asks where, however the button is meant.
pub fn picks_where(said: &str, choices: &[Choice]) -> Option<String> {
    pick(said, choices).filter(|say| asks_where(say).is_some())
}

/// What is said once they chose.
pub fn put_there(what: &str, to: &str) -> String {
    [START, "\"", what, "\" to \"", to, "\""].concat()
}

/// `"~/two words.txt" to Documents` is one name and the rest.
fn first_name(text: &str) -> Option<(String, &str)> {
    if let Some(rest) = text.strip_prefix('"') {
        let (name, rest) = rest.split_once('"')?;
        return Some((name.to_string(), rest));
    }
    let low = text.to_lowercase();
    let end = [" to ", " in ", " into ", " on ", " onto "]
        .iter()
        .filter_map(|word| low.rfind(word))
        .max()?;
    // Not every letter is as long in lower case.
    let name = text.get(..end)?;
    Some((name.trim().to_string(), text.get(end..)?))
}

/// "To my downloads folder, please" is Downloads.
fn a_place(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let low = text.to_lowercase();
    let word = ["to ", "into ", "in ", "onto ", "on "]
        .iter()
        .find(|word| low.starts_with(**word))?;
    let mut place = text.get(word.len()..)?.trim();
    if let Some(quoted) = place.strip_prefix('"') {
        return quoted.split_once('"').map(|(name, _)| name.to_string());
    }
    for start in ["my ", "the "] {
        if place.to_lowercase().starts_with(start) {
            place = place.get(start.len()..)?.trim();
        }
    }
    for end in [", please", " please", " folder", " directory"] {
        if place.to_lowercase().ends_with(end) {
            place = place.get(..place.len() - end.len())?.trim();
        }
    }
    (!place.is_empty() && place.split_whitespace().count() <= 5).then(|| place.to_string())
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let text = text.trim();
    let low = text.to_lowercase().replace('\u{2019}', "'");
    if low == CHOOSE {
        return Some(Wish::Choose);
    }
    if low.starts_with(ALWAYS) {
        let place = text.get(ALWAYS.len() - "to ".len()..)?;
        return a_place(place).map(Wish::Always);
    }
    if let Some(what) = asks_where(text) {
        return Some(Wish::Where(what.to_string()));
    }
    if let Some(wish) = from_now_on(text, &low) {
        return Some(wish);
    }
    let polite = ["please ", "can you ", "could you ", "paco, ", "paco "];
    let mut rest = text;
    while let Some(word) = polite.iter().find(|p| rest.to_lowercase().starts_with(**p)) {
        rest = rest.get(word.len()..)?.trim_start();
    }
    let rest_low = rest.to_lowercase();
    let copy = ["save a copy of ", "keep a copy of ", "put a copy of "]
        .iter()
        .find(|start| rest_low.starts_with(**start));
    let what = match copy {
        Some(start) => rest.get(start.len()..)?,
        None => rest
            .get("save ".len()..)
            .filter(|_| rest_low.starts_with("save "))?,
    };
    // "Save that as a note" is about words, and "a copy of everything" is a
    // backup. A path is a file.
    let a_path = what.starts_with(['"', '~', '/']);
    let (what, place) = first_name(what)?;
    if !a_path && !(copy.is_some() && (at_hand(&what) || a_picture(&what))) {
        return None;
    }
    let to = a_place(place.trim())?;
    (!what.is_empty()).then_some(Wish::Copy { what, to })
}

/// "The barn picture".
fn a_picture(what: &str) -> bool {
    Wanted::read(what, &|_| None).kind() == Some(Kind::Picture)
}

/// The file that was just dropped or shown.
fn at_hand(what: &str) -> bool {
    ["it", "that", "this", "that file", "this file"].contains(&what.to_lowercase().as_str())
}

/// "Make the save button put things in Documents", "one click save to
/// ~/Music from now on".
fn from_now_on(text: &str, low: &str) -> Option<Wish> {
    let has = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let about_it = has(&[
        "save button",
        "one click",
        "one-click",
        "1 click",
        "1-click",
    ]) && has(&["save", "saves", "saving", "download"]);
    // "Save what you download to my desktop", "your download folder should be
    // ~/stuff". What the browser downloads is the browser's.
    let word = |any: &[&str]| {
        low.split(|c: char| !c.is_alphanumeric() && c != '\'')
            .any(|w| any.contains(&w))
    };
    // "Downloads folder is messy, you should sort it" says how one is, and
    // puts nothing anywhere.
    let puts = word(&["save", "saves", "put", "puts", "fetch", "get", "store"])
        || has(&["you download", "always download", "paco download"]);
    let names_it = has(&["folder should be ", "folder to be "]);
    let lasts = has(&["from now on", "always", "by default"]);
    let his = word(&["you", "your", "yours", "paco", "paco's", "talkos"])
        && word(&["save", "saves", "download", "downloads", "fetch", "get"])
        && (puts && has(&[" to ", " in ", " into "]) || names_it || lasts && has(&["folder is "]))
        && has(&[
            "from now on",
            "always",
            "should",
            "by default",
            "you download",
            "you get",
            "you fetch",
            "you save",
            "you bring",
            "your download folder",
            "your downloads folder",
            "your save folder",
        ])
        && !word(&[
            "browser", "firefox", "chrome", "chromium", "icon", "window", "yourself",
        ]);
    let asks = [
        "what's", "what is", "what are", "what do", "why", "how", "where", "does", "is ", "which",
        "can ", "do ",
    ];
    if !(about_it || his) || asks.iter().any(|word| low.starts_with(word)) || low.len() > 160 {
        return None;
    }
    let mut end = text.len();
    for after in [
        " from now on",
        " instead",
        " by default",
        " every time",
        " always",
        ", please",
    ] {
        if let Some(at) = low.rfind(after).filter(|at| *at > 12) {
            end = end.min(at);
        }
    }
    let (said, low) = (text.get(..end)?, low.get(..end)?);
    let used = low
        .strip_prefix("use ")
        .and_then(|rest| rest.find(" for ").map(|at| (4, 4 + at)));
    if let Some((from, to)) = used {
        return a_place(&format!("to {}", said.get(from..to)?)).map(Wish::Always);
    }
    let at = [" to ", " in ", " into ", " on ", " is ", " be "]
        .iter()
        .filter_map(|word| low.rfind(word))
        .max()?;
    let place = said.get(at + 1..)?;
    // Where another sentence starts is no name of a folder.
    if place.contains([';', '?', '!']) || place.contains(", ") || place.contains(". ") {
        return None;
    }
    let place = match place
        .strip_prefix("is ")
        .or_else(|| place.strip_prefix("be "))
    {
        Some(place) => a_place(&format!("to {place}")),
        None => a_place(place),
    }?;
    Some(match about_it || names_it {
        true => Wish::Always(place),
        false => Wish::Perhaps(place),
    })
}

/// Beside what is there already, never over it: "photo (2).jpg".
fn a_free_name(folder: &Path, name: &Path) -> Option<PathBuf> {
    let whole = folder.join(name);
    if whole.symlink_metadata().is_err() {
        return Some(whole);
    }
    let stem = name.file_stem()?.to_string_lossy();
    let ending = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    let ending = ending.unwrap_or_default();
    (2..1000)
        .map(|n| folder.join(format!("{stem} ({n}){ending}")))
        .find(|path| path.symlink_metadata().is_err())
}

/// Someone else may put a file there at the same moment, so making it and
/// looking whether it is there are one step.
fn copy_to(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut read = std::fs::File::open(from)?;
    let mut write = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let done = std::io::copy(&mut read, &mut write)
        .and_then(|_| write.sync_all())
        .and_then(|()| std::fs::set_permissions(to, read.metadata()?.permissions()));
    if done.is_err() {
        // Half a file is none. It was made a moment ago, here.
        let _ = std::fs::remove_file(to);
    }
    done
}

/// Under its own name, or beside one that has it already.
pub(super) fn copy_into(from: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    let name = Path::new(from.file_name().unwrap_or_default());
    let copy = a_free_name(folder, name).ok_or(std::io::ErrorKind::AlreadyExists)?;
    copy_to(from, &copy)?;
    Ok(copy)
}

impl Assistant {
    pub(super) fn save_a_copy(&mut self, wish: Wish) -> Option<Reply> {
        let (what, to) = match wish {
            Wish::Always(place) => return Some(self.saves_there_from_now_on(&place)),
            // "You should put my downloads in order" names no folder.
            Wish::Perhaps(place) => {
                self.a_folder_to_save_in(&place)?;
                return Some(self.saves_there_from_now_on(&place));
            }
            Wish::Choose => return Some(Reply::say(t!("save_it.which_folder"))),
            Wish::Where(what) => {
                return Some(Reply::say(t!("save_it.where_to", what = what)));
            }
            Wish::Copy { what, to } => (what, to),
        };
        let from = self.the_one_meant(&what)?;
        // A folder, or a name of its own in one.
        let (folder, name) = match self.a_folder_to_save_in(&to) {
            Some(folder) => (folder, PathBuf::from(from.file_name()?)),
            None => {
                let whole = paths::expand_home(&to);
                let folder = whole.parent().filter(|f| whole.is_absolute() && f.is_dir());
                match folder.zip(whole.file_name()) {
                    Some((folder, name)) => (folder.to_path_buf(), PathBuf::from(name)),
                    None => {
                        return Some(Reply::sorry(t!("save_it.no_such_folder", folder = to)));
                    }
                }
            }
        };
        // A whole path is what they picked in the window for it. An AI can
        // write one as well, so for it the same goes as for a command.
        let picked = to.starts_with('/') && !self.by_an_ai;
        if let Some(no) = self.shut_out(&folder, false).filter(|_| !picked) {
            return Some(no);
        }
        if self.by_an_ai {
            if let Some(no) = self.shut_out(&from, true) {
                return Some(no);
            }
            let hidden = |path: &Path| {
                let below = path.strip_prefix(&self.parts.home).unwrap_or(path);
                below.components().any(|part| {
                    let name = part.as_os_str().to_string_lossy();
                    name.starts_with('.') && name != ".." && name != "."
                })
            };
            if hidden(&folder.join(&name)) || hidden(&from) {
                return Some(Reply::sorry(t!("tools.a_hidden_place")));
            }
        }
        let copy = a_free_name(&folder, &name)?;
        if let Err(e) = copy_to(&from, &copy) {
            self.log("WARN", &format!("couldn't save a copy: {e}"));
            return Some(Reply::sorry(t!("save_it.it_didnt_work", why = e)));
        }
        self.at_hand.note(&copy);
        let called = copy.file_name()?.to_string_lossy().into_owned();
        let place = self.what_it_is_called(&folder);
        let says = match copy.file_name() == Some(name.as_os_str()) {
            true => t!("save_it.saved", name = called, folder = place),
            false => t!("save_it.saved_beside", name = called, folder = place),
        };
        let undo = format!(
            "if [ -e {0} ]; then gio trash -- {0}; fi",
            quote(&copy.to_string_lossy())
        );
        let about = t!("save_it.about", path = paths::friendly(&copy));
        Some(self.remember_change(&says, about, Vec::new(), vec![undo]))
    }

    /// A file they named in full, or the one that was dropped or shown.
    fn the_one_meant(&self, what: &str) -> Option<PathBuf> {
        let path = match at_hand(what) {
            true => self.the_file_at_hand()?,
            false if a_picture(what) => self.picture_called(what)?,
            false => paths::expand_home(what),
        };
        (path.is_absolute() && path.is_file()).then_some(path)
    }

    fn a_folder_to_save_in(&self, said: &str) -> Option<PathBuf> {
        let path = paths::expand_home(said);
        if path.is_absolute() {
            return path.is_dir().then_some(path);
        }
        // Not made yet, and still a place everyone knows.
        let usual = ["Desktop", "Downloads", "Documents", "Pictures", "Music"];
        let usual = usual.iter().find(|name| name.eq_ignore_ascii_case(said));
        if let (Some(name), None) = (usual, self.known_folder(&said.to_lowercase())) {
            let made = self.parts.home.join(name);
            return std::fs::create_dir(&made).ok().map(|()| made);
        }
        self.folder(said)
    }

    /// "Downloads" for the ones everybody has, and the last part of any other.
    fn what_it_is_called(&self, folder: &Path) -> String {
        match folder == self.parts.home {
            true => t!("save_it.home").to_string(),
            false => folder.file_name().map_or_else(
                || folder.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
        }
    }

    fn saves_there_from_now_on(&mut self, said: &str) -> Reply {
        let Some(folder) = self.a_folder_to_save_in(said) else {
            return Reply::sorry(t!("save_it.no_such_folder", folder = said));
        };
        let mut settings = self.settings.clone();
        settings.files.save_to = paths::friendly(&folder);
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(t!(
            "save_it.from_now_on",
            folder = self.what_it_is_called(&folder)
        ))
    }

    /// The folder for one press. One that went away since is the desktop again.
    pub(super) fn save_button(&self) -> Option<(String, PathBuf)> {
        let kept = &self.settings.files.save_to;
        let folder = (!kept.is_empty())
            .then(|| paths::expand_home(kept))
            .filter(|folder| folder.is_dir())
            .or_else(|| self.known_folder("desktop"))
            .or_else(|| self.known_folder("downloads"))?;
        Some((self.what_it_is_called(&folder), folder))
    }

    /// Wherever a file can be opened, it can be kept somewhere else too.
    pub(super) fn with_ways_to_save(&self, mut reply: Reply) -> Reply {
        let opens = |choice: &Choice| {
            let what = choice.say.strip_prefix("open ")?;
            let what = what.trim().trim_matches(['"', '\'']);
            // "Open it" is a file. The name of an app or a site isn't.
            let path = match what {
                "it" => self.the_file_at_hand()?,
                _ if what.starts_with(['~', '/']) => paths::expand_home(what),
                _ => return None,
            };
            path.is_file().then_some(path)
        };
        let mut found = reply
            .choices
            .iter()
            .enumerate()
            .filter_map(|(at, choice)| opens(choice).map(|path| (at, path)));
        // More of them are a list to pick from.
        let (Some((at, file)), None) = (found.next(), found.next()) else {
            return reply;
        };
        let shown = paths::friendly(&file);
        if shown.contains('"') {
            return reply;
        }
        let mut ways = vec![Choice::new(
            t!("save_it.save_as"),
            format!("{START}\"{shown}\"{WHERE}"),
        )];
        if let Some((name, folder)) = self.save_button() {
            // It is there already.
            if file.parent() != Some(folder.as_path()) {
                ways.push(Choice::new(
                    t!("save_it.save_to", folder = name),
                    put_there(&shown, &paths::friendly(&folder)),
                ));
            }
        }
        reply.choices.splice(at + 1..at + 1, ways);
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_where_they_say() {
        let copy = |what: &str, to: &str| {
            Some(Wish::Copy {
                what: what.into(),
                to: to.into(),
            })
        };
        let always = |to: &str| Some(Wish::Always(to.into()));
        let perhaps = |to: &str| Some(Wish::Perhaps(to.into()));
        for (said, wish) in [
            (
                "save a copy of \"~/Pictures/red barn.jpg\" to \"~/Desktop\"",
                copy("~/Pictures/red barn.jpg", "~/Desktop"),
            ),
            (
                "save a copy of ~/Pictures/red barn.jpg to my downloads folder",
                copy("~/Pictures/red barn.jpg", "downloads"),
            ),
            (
                "please save ~/notes.txt in Documents",
                copy("~/notes.txt", "Documents"),
            ),
            ("put a copy of it on my desktop", copy("it", "desktop")),
            (
                "save a copy of \"~/a.txt\" as…",
                Some(Wish::Where("~/a.txt".into())),
            ),
            (
                "the save button saves to /data/My Pictures",
                always("/data/My Pictures"),
            ),
            (
                "make the save button save to Downloads",
                always("Downloads"),
            ),
            (
                "one click save should go to my documents folder instead",
                always("documents"),
            ),
            ("use ~/Music for the one-click save", always("~/Music")),
            (
                "save with one click to downloads from now on",
                always("downloads"),
            ),
            (
                "save whatever you download to my desktop",
                perhaps("desktop"),
            ),
            (
                "put the files you get me in ~/stuff from now on",
                perhaps("~/stuff"),
            ),
            (
                "your download folder should be Documents",
                always("Documents"),
            ),
            // About something else.
            ("you should put firefox on the left", None),
            ("you should put the dock on the left from now on", None),
            ("always put yourself on the right", None),
            ("what you said, save it to my notes", None),
            ("my browser should save to the desktop", None),
            ("save this as a note", None),
            ("save a copy of everything to my usb stick", None),
            ("save that command to my notes", None),
            ("save downloads to my desktop", None),
            ("where does the save button save to?", None),
            ("save our chat to Documents", None),
            ("the downloads folder is full, you should empty it", None),
            ("you should tidy downloads; it is a mess", None),
            ("your downloads folder is a mess", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }

    #[test]
    fn the_button_that_asks_where_can_be_named_too() {
        let choices = [
            Choice::new("Open it", "open ~/plum.txt"),
            Choice::new("Save as…", format!("{START}\"~/plum.txt\"{WHERE}")),
        ];
        for said in ["2", "the second one", "save as…"] {
            let picked = picks_where(said, &choices);
            assert_eq!(picked.as_deref().and_then(asks_where), Some("~/plum.txt"));
        }
        assert_eq!(picks_where("1", &choices), None);
        assert_eq!(picks_where("where is it", &choices), None);
    }

    #[test]
    fn nothing_that_is_there_is_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("from.tar.gz");
        std::fs::write(&from, "new").unwrap();
        let there = folder.path().join("a.txt");
        std::fs::write(&there, "old").unwrap();
        assert!(copy_to(&from, &there).is_err());
        assert_eq!(std::fs::read_to_string(&there).unwrap(), "old");
        let free = a_free_name(folder.path(), Path::new("a.txt")).unwrap();
        assert!(free.ends_with("a (2).txt"));
        copy_to(&from, &free).unwrap();
        assert_eq!(std::fs::read_to_string(&free).unwrap(), "new");
        // A link that leads nowhere is something that is there, too.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/nowhere", folder.path().join("b")).unwrap();
            let free = a_free_name(folder.path(), Path::new("b")).unwrap();
            assert!(free.ends_with("b (2)"));
        }
    }
}
