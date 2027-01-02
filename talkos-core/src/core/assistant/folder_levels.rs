//! What he may do in a folder: not even look, only read, or change things in
//! it too. The nearest folder with a level counts, for everything inside it.
//!
//! Three things hold him to it. What he does by a rule of his own asks here
//! first. A command that a model wrote, and this program itself, run with
//! rules of the system: see [`crate::core::exec::lock`]. What somebody types is
//! their own business.

use super::engine::{Assistant, Session};
use super::reply::Reply;
use crate::core::exec::lexer;
use crate::core::exec::lock;
use crate::core::exec::plan::Plan;
use crate::core::exec::safety::Risk;
use crate::core::files::find::{self, Hit, Query};
use crate::core::paths;
use crate::core::settings::{May, Settings};
use crate::t;
use std::path::{Path, PathBuf};

const NEVER: &str = "never touch my folder ";
const READ: &str = "only read my folder ";
const CHANGE: &str = "you may change my folder ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    pub folder: String,
    pub may: May,
}

/// What a button says for a level.
pub(super) fn said_for(may: May, folder: &str) -> String {
    let start = match may {
        May::Never => NEVER,
        May::Read => READ,
        May::Change => CHANGE,
    };
    [start, folder].concat()
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let text = text.trim();
    // A button names it by its whole path, which may have any word in it.
    for (start, may) in [
        (NEVER, May::Never),
        (READ, May::Read),
        (CHANGE, May::Change),
    ] {
        let begins = text
            .get(..start.len())
            .is_some_and(|begin| begin.eq_ignore_ascii_case(start));
        let rest = begins.then(|| text[start.len()..].trim());
        if let Some(rest) = rest.filter(|rest| rest.starts_with(['~', '/'])) {
            let folder = rest.to_string();
            return Some(Wish { folder, may });
        }
    }
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !"'/~_-".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = has(&["what", "which", "why", "how", "when", "who", "where"])
        || words
            .first()
            .is_some_and(|w| ["is", "are", "does", "do", "did", "should"].contains(w));
    if words.len() > 14 || asks || text.ends_with('?') {
        return None;
    }
    let folder = name_in(&words)?;
    let two = |a: &str, b: &str| words.windows(2).any(|w| w == [a, b]);
    let may = if two("read", "only")
        || has(&["read-only", "readonly"])
        || has(&["only", "just"]) && has(&["read", "look"])
    {
        May::Read
    } else if two("keep", "out")
        || two("stay", "out")
        || has(&["never", "don't", "not", "can't"])
            && has(&["touch", "look", "open", "read", "enter", "go"])
    {
        May::Never
    } else if has(&["may", "can", "allow", "let"])
        && has(&["change", "changing", "edit", "write", "changes"])
        && !has(&["not", "never", "don't", "can't"])
    {
        May::Change
    } else {
        return None;
    };
    Some(Wish { folder, may })
}

/// "in my old recipes folder", "my documents".
fn name_in(words: &[&str]) -> Option<String> {
    if let Some(path) = words.iter().find(|w| w.starts_with(['~', '/'])) {
        return Some((*path).to_string());
    }
    let my = words.iter().position(|w| ["my", "the"].contains(w))?;
    let rest = &words[my + 1..];
    match rest.iter().position(|w| *w == "folder") {
        Some(end) if (1..=4).contains(&end) => Some(rest[..end].join(" ")),
        Some(_) => None,
        // Without that word only one that everybody has.
        None => rest
            .iter()
            .find(|w| {
                [
                    "documents",
                    "downloads",
                    "desktop",
                    "pictures",
                    "music",
                    "videos",
                ]
                .contains(w)
            })
            .map(|w| (*w).to_string()),
    }
}

/// Each file and folder that a command names.
pub(super) fn named_in(commands: &[String], cwd: &Path) -> Vec<PathBuf> {
    let scripts = commands.iter().filter_map(|line| lexer::parse(line).ok());
    let words = scripts.flat_map(|script| script.commands.into_iter().flat_map(|one| one.words));
    let mut all: Vec<PathBuf> = words.filter_map(|word| at(&word.text, cwd)).collect();
    all.push(cwd.to_path_buf());
    all
}

fn at(said: &str, cwd: &Path) -> Option<PathBuf> {
    let looks_like_one = !said.is_empty() && !said.starts_with('-') && !said.contains("://");
    let said = said.strip_prefix("file://").unwrap_or(said);
    looks_like_one.then(|| cwd.join(paths::expand_home(said)))
}

/// Where a command writes, moves or deletes something. What one is only copied
/// from stays as it is. A model's command that does it in another way meets
/// the lock.
pub(super) fn changed_by(commands: &[String], cwd: &Path) -> Vec<PathBuf> {
    const ALL: &[&str] = &[
        "mv",
        "rm",
        "rmdir",
        "mkdir",
        "touch",
        "trash",
        "trash-put",
        "truncate",
        "shred",
        "chmod",
        "chown",
        "chgrp",
        "tee",
        "rename",
        "unlink",
        "setfacl",
    ];
    const THE_LAST: &[&str] = &["cp", "rsync", "install", "ln", "scp"];
    let mut all = Vec::new();
    let mut here = cwd.to_path_buf();
    for script in commands.iter().filter_map(|line| lexer::parse(line).ok()) {
        for one in script.commands {
            for to in &one.redirects {
                all.extend(at(&to.target.text, &here));
            }
            let words: Vec<&str> = one.words.iter().map(|word| word.text.as_str()).collect();
            let words = match words.first() {
                Some(&"sudo") => &words[1..],
                _ => &words[..],
            };
            let mut paths = words.iter().skip(1).filter_map(|word| at(word, &here));
            match words.first() {
                Some(&"cd") => {
                    if let Some(there) = words.get(1).and_then(|word| at(word, &here)) {
                        here = there;
                    }
                }
                Some(name) if ALL.contains(name) => all.extend(paths),
                Some(&"gio") if matches!(words.get(1), Some(&("trash" | "remove" | "move"))) => {
                    all.extend(paths);
                }
                Some(&"sed" | &"perl") if words.iter().any(|w| w.starts_with("-i")) => {
                    all.extend(paths);
                }
                Some(&"find") if words.iter().any(|w| ["-delete", "-exec"].contains(w)) => {
                    all.extend(paths);
                }
                Some(name) if THE_LAST.contains(name) => all.extend(paths.next_back()),
                Some(&"gio") if words.get(1) == Some(&"copy") => all.extend(paths.next_back()),
                _ => {}
            }
        }
    }
    all
}

/// Every folder with a level of its own. One that he may read and that has
/// none is from before there was a choice.
fn levels(settings: &Settings, home: &Path) -> Vec<(PathBuf, May)> {
    let files = &settings.files;
    let before = files
        .indexed_folders
        .iter()
        .filter(|folder| !files.may.contains_key(*folder))
        .map(|folder| (folder, May::Change));
    let mut all: Vec<(PathBuf, May)> = files
        .may
        .iter()
        .map(|(folder, may)| (folder, *may))
        .chain(before)
        .map(|(folder, may)| (where_it_is(&paths::expand_home(folder)), may))
        .collect();
    all.push((home.join(lock::PRIVATE), May::Never));
    all
}

/// Without links on the way. What isn't there yet is where its folder is.
fn where_it_is(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) if folder != path => where_it_is(folder).join(name),
        _ => path.to_path_buf(),
    }
}

/// For the rules that the system holds.
pub fn for_the_lock(settings: &Settings, home: &Path) -> lock::Folders {
    let home = where_it_is(home);
    let mut folders = lock::Folders::default();
    for (path, may) in levels(settings, &home) {
        match may {
            // That one is always in there.
            May::Never if path == home.join(lock::PRIVATE) => {}
            May::Never => folders.closed.push(path),
            May::Read => folders.read_only.push(path),
            May::Change => folders.open.push(path),
        }
    }
    // Only one inside of another needs a word.
    let read_only = folders.read_only.clone();
    let around = |open: &PathBuf| read_only.iter().any(|folder| open.starts_with(folder));
    folders.open.retain(around);
    folders
}

impl Assistant {
    /// The nearest folder around this with a level, and which one.
    pub(super) fn may_in(&self, path: &Path) -> Option<(PathBuf, May)> {
        let real = where_it_is(path);
        levels(&self.settings, &where_it_is(&self.parts.home))
            .into_iter()
            .filter(|(folder, _)| real.starts_with(folder))
            .max_by_key(|(folder, may)| {
                // Of two for the same place the stricter one.
                (folder.components().count(), std::cmp::Reverse(*may))
            })
    }

    /// What he read in a folder that is closed now, or taken off, goes. When
    /// that fails it is tried again with the next question and the next start.
    pub(super) fn drop_what_is_closed(&mut self) -> Result<(), String> {
        self.brain.forget_answers();
        if self.parts.files.is_none() {
            return Ok(());
        }
        let dropped = self.update_files().and_then(|_| {
            self.parts
                .files
                .as_ref()
                .map_or(Ok(()), |index| index.wipe())
        });
        if dropped.is_err() {
            self.has_to_read = true;
        }
        dropped
    }

    /// The folders that he stays out of.
    pub(super) fn closed_ones(&self) -> Vec<PathBuf> {
        levels(&self.settings, &where_it_is(&self.parts.home))
            .into_iter()
            .filter(|(_, may)| *may == May::Never)
            .map(|(folder, _)| folder)
            .collect()
    }

    /// Files by name, and none that lies in a closed folder.
    pub(super) fn files_in(&self, root: &Path, query: &Query, limit: usize) -> Vec<Hit> {
        self.first_files_in(root, std::slice::from_ref(query), limit)
    }

    pub(super) fn first_files_in(&self, root: &Path, all: &[Query], limit: usize) -> Vec<Hit> {
        find::first_outside(root, all, limit, &self.closed_ones())
    }

    /// What to say instead, when this would change something where he may not.
    pub(super) fn kept_out(&self, session: &Session, plan: &Plan) -> Option<Reply> {
        if plan.typed || plan.by_enter {
            return None;
        }
        // Looking is fine where he may read.
        let looks = plan.assess().risk <= Risk::ReadOnly;
        let touched = match looks {
            true => named_in(&plan.commands, &self.cwd(session)),
            false => changed_by(&plan.commands, &self.cwd(session)),
        };
        touched.iter().find_map(|path| self.shut_out(path, looks))
    }

    /// The same for one place, before he looks or changes something there
    /// himself.
    pub(super) fn shut_out(&self, path: &Path, looks: bool) -> Option<Reply> {
        let (folder, may) = self.may_in(path).filter(|(_, may)| match looks {
            true => *may == May::Never,
            false => *may != May::Change,
        })?;
        let shown = paths::friendly(&folder);
        let name = folder
            .file_name()
            .map_or(shown.clone(), |name| name.to_string_lossy().into_owned());
        if folder == where_it_is(&self.parts.home).join(lock::PRIVATE) {
            return Some(Reply::sorry(t!("folder_levels.its_private")));
        }
        Some(match may {
            May::Never => Reply::sorry(t!("folder_levels.i_stay_out", name = name)),
            _ => Reply::sorry(t!("folder_levels.i_only_read_there", name = name)).choice(
                t!("folder_levels.you_may_change_it"),
                said_for(May::Change, &folder.to_string_lossy()),
            ),
        })
    }

    /// "What's in my Private folder?" No model and no command could look, and
    /// the rules know that without trying.
    pub(super) fn asks_into_a_closed_one(&self, text: &str) -> Option<Reply> {
        let low = text.to_lowercase();
        let words: Vec<&str> = low
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        let looks = [
            "what's", "whats", "what", "list", "show", "look", "read", "search", "see",
        ];
        if words.len() > 12 || !words.iter().any(|word| looks.contains(word)) {
            return None;
        }
        let closed = levels(&self.settings, &where_it_is(&self.parts.home));
        let folder = closed
            .into_iter()
            .filter(|(_, may)| *may == May::Never)
            .find_map(|(folder, _)| {
                let name = folder.file_name()?.to_string_lossy().to_lowercase();
                let at = words.iter().position(|word| *word == name)?;
                let before = words[..at].iter().rev().take(2);
                let inside = before.clone().any(|w| ["in", "into", "inside"].contains(w));
                let is_one = words.get(at + 1) == Some(&"folder");
                // "In a private window" is about a window.
                let ends = at + 1 == words.len();
                (inside && ends || is_one).then_some(folder)
            })?;
        let mut reply = self.shut_out(&folder, true)?;
        // A question got its answer. "Read it" is an order that isn't done.
        reply.ok = words[0].starts_with("what");
        let name = folder.file_name()?.to_string_lossy().into_owned();
        Some(reply.choice(
            t!("folder_levels.open_it", name = name),
            format!("open {}", paths::friendly(&folder)),
        ))
    }

    /// That folder, or anything in it.
    pub(super) fn is_the_private_one(&self, path: &Path) -> bool {
        where_it_is(path).starts_with(where_it_is(&self.parts.home).join(lock::PRIVATE))
    }

    pub(super) fn set_level(&mut self, wish: Wish) -> Reply {
        let Some(path) = self.folder(&wish.folder) else {
            let said = wish.folder;
            return Reply::missed(t!("engine.i_cant_find_a_folder_called_2", said = said));
        };
        if self.is_the_whole_home(&path) {
            return Reply::sorry(t!("engine.thats_your_whole_home_folder_pick"));
        }
        if self.is_the_private_one(&path) {
            return Reply::sorry(t!("folder_levels.its_private"));
        }
        let shown = paths::friendly(&path);
        let name = path
            .file_name()
            .map_or(shown.clone(), |name| name.to_string_lossy().into_owned());
        let was_read = self.settings.files.indexed_folders.contains(&shown);
        let mut goes = false;
        match wish.may {
            May::Never if was_read => {
                let gone = self.forget_folder_at(&shown);
                if !gone.ok {
                    return gone;
                }
            }
            // One around it may be read, and with it what is in here. That
            // goes at once, and not with the next look.
            May::Never => goes = true,
            _ if was_read => {}
            may => {
                if let Err(reply) = self.put_on_the_list(&path, may) {
                    return *reply;
                }
                self.has_to_read = true;
            }
        }
        let before = self.settings.files.may.insert(shown.clone(), wish.may);
        if let Err(e) = self.settings.save() {
            match before {
                Some(before) => self.settings.files.may.insert(shown, before),
                None => self.settings.files.may.remove(&shown),
            };
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        if goes {
            if let Err(e) = self.drop_what_is_closed() {
                return Reply::sorry(t!("engine.i_couldnt_drop_what_i_had", e = e));
            }
        }
        let holds = self.hold_to_the_levels();
        let mut says = match wish.may {
            May::Never => t!("folder_levels.never", name = name),
            May::Read => t!("folder_levels.only_read", name = name),
            May::Change => t!("folder_levels.change_too", name = name),
        };
        if !holds && wish.may != May::Change {
            says.push(' ');
            says.push_str(t!("folder_levels.nothing_holds_me_to_it"));
        }
        Reply::say(says)
    }

    /// The system gets to know them, so that it's more than a promise.
    pub(super) fn hold_to_the_levels(&self) -> bool {
        let folders = for_the_lock(&self.settings, &self.parts.home);
        match lock::set(&folders) {
            Ok(()) => true,
            Err(e) => {
                self.log("WARN", &format!("the levels of folders aren't held: {e}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_told_from_talk_about_folders() {
        let wish = |folder: &str, may| {
            let folder = folder.to_string();
            Some(Wish { folder, may })
        };
        for (said, meant) in [
            (
                "never touch my folder ~/a b/read only",
                wish("~/a b/read only", May::Never),
            ),
            ("only read my folder /srv/x", wish("/srv/x", May::Read)),
            (
                "you may change my folder ~/Docs",
                wish("~/Docs", May::Change),
            ),
            (
                "make my old letters folder read only",
                wish("old letters", May::Read),
            ),
            (
                "just read in my documents, nothing else",
                wish("documents", May::Read),
            ),
            ("stay out of my diary folder", wish("diary", May::Never)),
            ("don't look in my pictures", wish("pictures", May::Never)),
            (
                "you can change things in my downloads folder",
                wish("downloads", May::Change),
            ),
            ("which of my folders are read only?", None),
            ("open my documents folder", None),
            ("can you change my documents folder?", None),
            ("change my picture", None),
            ("read my recipes folder", None),
        ] {
            assert_eq!(understand(said), meant, "{said}");
        }
    }

    #[test]
    fn what_was_there_before_the_choice_stays_as_it_was() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        for folder in ["Docs/new", "Taxes"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        let mut settings = Settings::default();
        let at = |folder: &str| home.join(folder).to_string_lossy().into_owned();
        settings.files.indexed_folders = vec![at("Docs"), at("Docs/new")];
        assert_eq!(for_the_lock(&settings, home), lock::Folders::default());
        settings.files.may.insert(at("Docs"), May::Read);
        settings.files.may.insert(at("Taxes"), May::Never);
        let real = home.canonicalize().unwrap();
        let folders = for_the_lock(&settings, home);
        assert_eq!(folders.read_only, vec![real.join("Docs")]);
        assert_eq!(folders.open, vec![real.join("Docs/new")]);
        assert_eq!(folders.closed, vec![real.join("Taxes")]);
    }
}
