//! One journal for everything that can be taken back.
//!
//! TalkOS can misunderstand, so whatever it changes and can restore is written
//! here first or right after: settings, files moved, copied or thrown away, and
//! changes to its own code. "Undo that" reads this journal and nothing else, and
//! only what has a tested way back may be in it. What can't be undone, like
//! most commands, is never listed, and TalkOS says so before it runs.
//!
//! The file is plain JSON a person can read: what was asked, what was set, and
//! what was there before.

use crate::core::keep;
use crate::core::stores::Went;
use crate::t;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::core::exec::copies::Copies;
use crate::core::exec::floor;
use crate::core::exec::lexer;
use crate::core::exec::plan::quote;
use crate::core::exec::runner::Runner;
use crate::core::theme::Theme;
use crate::core::todos::{Back, Todos};

/// A step of the way back that isn't a command: files come back from their
/// copy. The name of the copy follows.
pub const COPY: &str = "put back copy ";

/// Followed by whether the newest message was at the bottom.
pub const NEWEST: &str = "newest at the bottom ";
/// Before a list of TalkOS's own settings, each with what it was.
pub const OWN: &str = "talkos settings ";

/// Another one: the Smart Terminal looks as it did. The look itself follows.
pub const LOOK: &str = "put back look ";

/// And another one: rows of to-dos. What to do with them follows.
pub const TODOS: &str = "put back to-dos ";

/// What came of putting something back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Changed by someone else since, so it was left alone.
    pub left: Vec<String>,
    /// Newer versions of files, which were kept.
    pub beside: Vec<PathBuf>,
}

/// What to put back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PutBack {
    /// "undo that"
    Last,
    /// "undo the dark mode"
    About(String),
    /// "put all my settings back"
    Everything,
}

/// Where a setting is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Setting {
        schema: String,
        key: String,
    },
    /// A line in an app's own JSON settings file, under the home folder.
    File {
        file: PathBuf,
        key: String,
    },
}

/// One value that was changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub what: String,
    #[serde(flatten)]
    pub place: Place,
    /// `None` when nothing was set there.
    pub before: Option<String>,
    pub after: String,
}

/// One request and everything it changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub asked: String,
    pub when: chrono::DateTime<chrono::Local>,
    /// What it was about, to find it again.
    pub about: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<Set>,
    /// For something other than a setting: the commands that take it back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo: Vec<String>,
    /// Everything that was done for one ask has the same number here, and goes
    /// back with one press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<i64>,
    /// A change to TalkOS's own code, which has a history of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_code: bool,
    #[serde(default)]
    pub undone: bool,
    /// It was tried once, and a step of it didn't work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tried: bool,
    /// From a private chat, so it is never written to the file.
    #[serde(skip)]
    pub unwritten: bool,
}

/// What was changed so far, newest last.
#[derive(Debug, Clone)]
pub struct UndoLog {
    path: PathBuf,
    /// During a private chat, changes are only here.
    unwritten: Option<Arc<Mutex<Vec<Change>>>>,
}

/// Older changes than this many are let go.
pub const KEPT: usize = 200;

impl UndoLog {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            unwritten: None,
        }
    }

    /// Keep new changes in memory only, or stop that and forget them. Returns
    /// whether that took away an undo.
    pub fn write_nothing(&mut self, private: bool) -> bool {
        let lost = self.only_in_memory().iter().any(|change| !change.undone);
        self.unwritten = private.then(Arc::default);
        lost
    }

    fn only_in_memory(&self) -> Vec<Change> {
        self.unwritten.as_ref().map_or_else(Vec::new, |changes| {
            changes.lock().unwrap_or_else(|e| e.into_inner()).clone()
        })
    }

    pub fn all(&self) -> Vec<Change> {
        let mut all = self.written();
        all.extend(self.only_in_memory());
        all
    }

    fn written(&self) -> Vec<Change> {
        keep::read(&self.path)
    }

    pub fn save(&self, all: Vec<Change>) -> Result<(), String> {
        let (private, mut all): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| c.unwritten);
        if let Some(unwritten) = &self.unwritten {
            *unwritten.lock().unwrap_or_else(|e| e.into_inner()) = private;
            if all == self.written() {
                return Ok(());
            }
        }
        let extra = all.len().saturating_sub(KEPT);
        all.drain(..extra);
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        keep::write_ours(&self.path, text)
    }

    /// The newest one was written down before it happened, and now it has.
    pub fn happened_now(&self) {
        let mut all = self.all();
        if let Some(last) = all.last_mut() {
            last.when = chrono::Local::now();
            if let Err(e) = self.save(all) {
                log::warn!("the time of a change wasn't written down: {e}");
            }
        }
    }

    /// Whether a change could be written down right now.
    pub fn can_write(&self) -> Result<(), String> {
        if self.unwritten.is_some() {
            return Ok(());
        }
        let folder = self.path.parent().unwrap_or(Path::new("/"));
        let trial = self.path.with_extension("new");
        crate::core::paths::create_private_dir(folder)
            .and_then(|()| std::fs::write(&trial, " "))
            .and_then(|()| std::fs::remove_file(&trial))
            .map_err(|e| e.to_string())
    }

    /// What was said in a chat that is deleted goes from here too. The change
    /// itself stays, so it can still be undone.
    pub fn forget_words(&self, went: &Went) -> Result<(), String> {
        let mut all = self.all();
        let mut any = false;
        for change in &mut all {
            let then = went.was_then(change.when.timestamp_millis());
            if then || went.said.contains(&change.asked) {
                change.asked.clear();
                // It can name whatever they talked about.
                change.about = t!("undo.from_a_deleted_chat").to_string();
                any = true;
            }
        }
        if any {
            self.save(all)?;
        }
        Ok(())
    }

    pub fn add(&self, mut change: Change) -> Result<(), String> {
        change.unwritten = self.unwritten.is_some();
        let mut all = self.all();
        all.push(change);
        self.save(all)
    }
}

/// Reads and writes settings for one person.
pub struct Hand<'a> {
    pub runner: &'a dyn Runner,
    pub home: &'a Path,
    pub copies: &'a Copies,
}

impl Hand<'_> {
    fn run(&self, command: &str) -> Option<String> {
        let outcome = self.runner.run(command, self.home, Duration::from_secs(10));
        outcome.success().then(|| outcome.stdout.trim().to_string())
    }

    /// The outer `None` means there is no such place on this computer.
    pub(super) fn read(&self, place: &Place) -> Option<Option<String>> {
        match place {
            Place::Setting { schema, key } => self
                .run(&format!("gsettings get {schema} {key}"))
                .filter(|value| !value.is_empty())
                .map(Some),
            Place::File { file, key } => {
                let file = self.home.join(file);
                match std::fs::read_to_string(&file) {
                    Ok(text) => Some(json_get(&text, key)),
                    // The app is there but has never saved a setting.
                    Err(_) if file.parent().is_some_and(Path::is_dir) => Some(None),
                    Err(_) => None,
                }
            }
        }
    }

    pub(super) fn write(&self, place: &Place, value: Option<&str>) -> Result<(), String> {
        match (place, value) {
            (Place::Setting { schema, key }, Some(value)) => self
                .run(&format!("gsettings set {schema} {key} {}", quote(value)))
                .map(|_| ())
                .ok_or_else(|| "the desktop didn't accept it".to_string()),
            (Place::Setting { schema, key }, None) => self
                .run(&format!("gsettings reset {schema} {key}"))
                .map(|_| ())
                .ok_or_else(|| "the desktop didn't accept it".to_string()),
            (Place::File { file, key }, value) => {
                let file = self.home.join(file);
                let text = match std::fs::read_to_string(&file) {
                    Ok(text) => text,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(e) => return Err(e.to_string()),
                };
                let new = json_set(&text, key, value)
                    .ok_or_else(|| "I can't read its settings file".to_string())?;
                keep::write(&file, new).map_err(|e| e.to_string())
            }
        }
    }

    /// Put every setting back, newest change first.
    pub fn put_all_back(&self, log: &UndoLog) -> Result<(), String> {
        let mut all = log.all();
        for change in all
            .iter_mut()
            .rev()
            .filter(|change| !change.undone && !change.set.is_empty())
        {
            if let Err(why) = self.put_back(change) {
                // What is back already is written down as that.
                log.save(all)?;
                return Err(why);
            }
            change.undone = true;
        }
        if all.is_empty() {
            return Ok(());
        }
        log.save(all)
    }

    /// Put a change back. Returns what was left alone because it has been
    /// changed again since.
    ///
    /// It ends at the first step that doesn't work, since the next one may
    /// count on it. The steps before it are done and aren't done again: only
    /// what is left stays in the change.
    pub fn put_back(&self, change: &mut Change) -> Result<Done, String> {
        let whole = change.undo.clone();
        let done = self.put_it_back(change)?;
        change.undo = whole;
        Ok(done)
    }

    fn put_it_back(&self, change: &mut Change) -> Result<Done, String> {
        let mut done = Done::default();
        for set in change.set.iter().rev() {
            match self.read(&set.place) {
                Some(Some(now)) if now == set.after => {
                    self.write(&set.place, set.before.as_deref())?;
                }
                _ => done.left.push(set.what.clone()),
            }
        }
        while let Some(command) = change.undo.first().cloned() {
            self.one_step_back(&command, &mut done)?;
            change.undo.remove(0);
        }
        done.left.dedup();
        Ok(done)
    }

    fn one_step_back(&self, command: &str, done: &mut Done) -> Result<(), String> {
        if let Some(look) = command.strip_prefix(LOOK) {
            Theme::put_back(look)?;
            return Ok(());
        }
        if let Some(back) = command.strip_prefix(TODOS) {
            let back: Back = serde_json::from_str(back).map_err(|e| e.to_string())?;
            back.go(&Todos::default())?;
            return Ok(());
        }
        // Whoever holds the settings puts these back.
        if command.starts_with(NEWEST) || command.starts_with(OWN) {
            return Ok(());
        }
        if let Some(name) = command.strip_prefix(COPY) {
            done.beside.extend(self.copies.put_back(name)?.beside);
            return Ok(());
        }
        if let Some(fallen) = floor::under(command, self.home, self.home) {
            return Err(fallen.why());
        }
        let outcome = self
            .runner
            .run(command, self.home, Duration::from_secs(15 * 60));
        if !outcome.success() && !takes_nothing_away(command, self.home) {
            return Err(match outcome.stderr.trim().lines().last() {
                Some(why) => why.to_string(),
                None => "that didn't work".to_string(),
            });
        }
        Ok(())
    }
}

/// It only had to take something away that is gone already, so it is done.
fn takes_nothing_away(command: &str, home: &Path) -> bool {
    let Ok(script) = lexer::parse(command) else {
        return false;
    };
    let [one] = script.commands.as_slice() else {
        return false;
    };
    let words: Vec<&str> = one.words.iter().map(|word| word.text.as_str()).collect();
    let named = match words.as_slice() {
        ["rm" | "rmdir", rest @ ..] | ["gio", "trash", rest @ ..] => rest,
        _ => return false,
    };
    let mut paths = named.iter().filter(|word| !word.starts_with('-'));
    let is_gone = |path: &&str| {
        let path = home.join(crate::core::paths::expand_home(path));
        path.symlink_metadata().is_err()
    };
    let plain = one.words.iter().all(|word| !word.expands);
    plain && named.iter().any(|word| !word.starts_with('-')) && paths.all(is_gone)
}

/// A key with its value: where the key starts, and the value's two ends.
type Line = (usize, usize, usize);

/// Where a top-level key's value stands in JSON that may have comments, as
/// editors write it. Also returns where the first `{` ends.
fn json_find(text: &str, key: &str) -> Option<(usize, Option<Line>)> {
    let bytes = text.as_bytes();
    let (mut i, mut depth, mut open) = (0, 0usize, None);
    let mut last_string: Option<(usize, String)> = None;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if depth == 1 {
                    last_string = Some((start, text.get(start + 1..i)?.to_string()));
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += text.get(i..)?.find("*/")? + 1;
            }
            b'{' | b'[' => {
                depth += 1;
                if depth == 1 {
                    open = Some(i + 1);
                }
            }
            b'}' | b']' => depth = depth.checked_sub(1)?,
            b':' if depth == 1 => {
                if let Some((start, _)) = last_string.take().filter(|(_, name)| name == key) {
                    let rest = text.get(i + 1..)?;
                    let from = i + 1 + (rest.len() - rest.trim_start().len());
                    let to = from + text.get(from..)?.find([',', '\n', '}'])?;
                    let value = text.get(from..to)?.trim_end();
                    return Some((open?, Some((start, from, from + value.len()))));
                }
            }
            _ => {}
        }
        i += 1;
    }
    (depth == 0).then_some((open?, None))
}

fn json_get(text: &str, key: &str) -> Option<String> {
    let (_, found) = json_find(text, key)?;
    found.map(|(_, from, to)| text[from..to].to_string())
}

/// Change, add or remove one simple value and leave everything else, comments
/// included, as it is.
fn json_set(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    if text.trim().is_empty() {
        return Some(value.map_or(String::new(), |v| format!("{{\n    \"{key}\": {v}\n}}\n")));
    }
    let (open, found) = json_find(text, key)?;
    let mut new = text.to_string();
    match (found, value) {
        (Some((_, from, to)), Some(value)) => new.replace_range(from..to, value),
        (Some((start, _, to)), None) => {
            // Its comma goes too, and the line it stood on.
            let after = &text[to..];
            let comma = after.trim_start().starts_with(',');
            let to = if comma { to + after.find(',')? + 1 } else { to };
            let line = text[..start]
                .rfind('\n')
                .filter(|at| text[*at..start].trim().is_empty());
            new.replace_range(line.unwrap_or(start)..to, "");
        }
        (None, Some(value)) => {
            let comma = if text[open..].trim_start().starts_with('}') {
                ""
            } else {
                ","
            };
            new.insert_str(open, &format!("\n    \"{key}\": {value}{comma}"));
        }
        (None, None) => {}
    }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editors_settings_file_keeps_its_comments() {
        let key = "a.b";
        let file =
            "{\n    // \"a.b\": false,\n    \"x\": { \"a.b\": 1 },\n    \"y\": \"a.b: no\"\n}\n";
        assert_eq!(json_get(file, key), None);
        let set = json_set(file, key, Some("true")).unwrap();
        assert_eq!(json_get(&set, key).as_deref(), Some("true"));
        assert!(set.contains("// \"a.b\": false,") && set.contains("\"y\": \"a.b: no\""));
        assert_eq!(json_set(&set, key, None).unwrap(), file);

        let changed = json_set("{\"a.b\": false, \"c\": 2}", key, Some("true")).unwrap();
        assert_eq!(changed, "{\"a.b\": true, \"c\": 2}");
        assert_eq!(
            json_get(&json_set("", key, Some("true")).unwrap(), key).as_deref(),
            Some("true")
        );
        assert_eq!(json_set("not json", key, Some("true")), None);
    }
}
