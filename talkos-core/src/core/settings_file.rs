// =============================================================================
// File: talkos-core/src/core/settings_file.rs
// Module: core::settings_file
// -----------------------------------------------------------------------------
// PURPOSE
// -----------------------------------------------------------------------------
// The settings live in a plain text file that people may open and change by
// hand. This module reads that file and writes it, and it treats it as theirs.
//
// - A mistake costs the one value it is in, and never all of Paco. The line is
//   remembered, so that Paco can name it.
// - Where the mistake is in a line about what Paco may do, that choice goes to
//   the strictest one. Nobody should get a looser rule out of a typo.
// - Saving changes only the values that are different now. Notes, the order of
//   the lines and whatever was written in there meanwhile stay as they are.
// =============================================================================

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use toml::{Table, Value};
use toml_edit::{DocumentMut, Item};

use super::settings::{Settings, CARE};

// =============================================================================
// WHAT IS KNOWN ABOUT THE FILE
// =============================================================================

/// The first lines of a file that TalkOS makes.
const FILE_HEADER: &str = "\
# TalkOS settings. Every line is optional; delete one to get its default.
# The cloud key does not belong here: say \"use the cloud voice\" and paste it
# into the hidden box.
";

/// Stands in every file that was written since only changes go in there. A file
/// without it has every value in it, chosen or not.
const ONLY_CHANGES: &str = "# Only what was changed stands here.\n";

/// The strictest choice where what somebody wrote can't be read, for all that
/// says what Paco may do. What is about data has its own list, `CARE`.
const STRICTEST: &[(&str, &str)] = &[
    ("commands.ask", "\"more\""),
    ("commands.typos", "\"ask\""),
    ("commands.no_bash", "true"),
    ("commands.password_lasts", "\"every time\""),
    ("commands.approved.files", "false"),
    ("commands.approved.settings", "false"),
    ("commands.approved.deletes", "false"),
    ("commands.approved.for_good", "false"),
    ("cloud.ask_first", "true"),
    ("chats.delete_without_asking", "false"),
    ("paco.housekeeping", "\"off\""),
    ("paco.snaps", "\"off\""),
    ("paco.flatpaks", "\"off\""),
    ("paco.firmware", "\"off\""),
];

/// A folder with a level that can't be read is closed.
const A_FOLDER: (&str, &str) = ("files.may.", "\"never\"");

/// One line that couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    /// Counted from 1, as an editor counts.
    pub line: usize,
    /// What it was about, like `commands.ask`. Empty where that is unknown.
    pub key: String,
    /// It went to the strictest choice, and not to the usual one.
    pub is_strict_now: bool,
}

/// What each file held when it was last read or written here, and what couldn't
/// be read in it.
#[derive(Default)]
struct Known {
    values: Table,
    unread: Vec<Unread>,
}

static KNOWN: Mutex<Option<HashMap<PathBuf, Known>>> = Mutex::new(None);

/// Runs `with` on what is known about the file at `path`.
fn known<T>(path: &Path, with: impl FnOnce(&mut Known) -> T) -> T {
    let mut all = KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let all = all.get_or_insert_with(HashMap::new);
    with(all.entry(path.to_path_buf()).or_default())
}

// =============================================================================
// READING
// =============================================================================

/// The settings in `text`, and the lines that couldn't be read. Nothing in
/// there keeps the rest from counting.
pub fn read(text: &str) -> (Settings, Vec<Unread>) {
    let (table, mut unread) = without_broken_lines(text);
    // Most files are fine, and then this is all there is to do.
    if unread.is_empty() {
        if let Ok(settings) = table.clone().try_into() {
            return (settings, unread);
        }
    }
    // One value after the other, and only those stay that go in.
    let mut good = Table::new();
    for (path, value) in leaves(&table) {
        let mut next = good.clone();
        put(&mut next, &path, value);
        match next.clone().try_into::<Settings>() {
            Ok(_) => good = next,
            Err(_) => unread.push(Unread {
                line: line_of(text, &path),
                key: path.join("."),
                is_strict_now: false,
            }),
        }
    }
    for one in &mut unread {
        let Some(value) = strictest(&one.key) else {
            continue;
        };
        let mut next = good.clone();
        put(&mut next, &parts(&one.key), value);
        if next.clone().try_into::<Settings>().is_ok() {
            good = next;
            one.is_strict_now = true;
        }
    }
    unread.sort_by_key(|one| one.line);
    (good.try_into().unwrap_or_default(), unread)
}

/// The most careful choice for this key, where it is one that needs care.
fn strictest(key: &str) -> Option<Value> {
    let of_data = CARE.iter().map(|care| (care.key, care.private));
    let all = STRICTEST.iter().copied().chain(of_data);
    let written = all
        .into_iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value)
        .or_else(|| key.starts_with(A_FOLDER.0).then_some(A_FOLDER.1))?;
    let line = format!("x = {written}");
    line.parse::<Table>().ok()?.remove("x")
}

/// The file as a table. A line that is no TOML is left out, one after the
/// other, until the rest can be read.
fn without_broken_lines(text: &str) -> (Table, Vec<Unread>) {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut unread = Vec::new();
    // Each round takes one line out, so it ends.
    for _ in 0..=lines.len() {
        let now = lines.join("\n");
        let error = match now.parse::<Table>() {
            Ok(table) => return (table, unread),
            Err(error) => error,
        };
        let start = error.span().map_or(0, |span| span.start.min(now.len()));
        let seen = now.as_bytes()[..start].iter();
        let at = seen.filter(|byte| **byte == b'\n').count();
        // The parser can notice it only at the start of the line after it.
        let Some(at) = (0..=at.min(lines.len().saturating_sub(1)))
            .rev()
            .find(|at| !lines[*at].trim().is_empty() && !lines[*at].trim().starts_with('#'))
        else {
            break;
        };
        let broken = lines[at].trim().to_string();
        let part = broken.trim_matches(|c: char| !c.is_alphanumeric());
        let is_a_part = broken.starts_with('[') && has_part(part);
        let key = match (is_a_part, broken.split_once('=')) {
            (true, _) => part.to_string(),
            (false, Some((name, _))) => key_at(&lines, at, name),
            (false, None) => key_at(&lines, at, broken.split(' ').next().unwrap_or_default()),
        };
        // `[commands` still says what the lines below it are about.
        lines[at] = match is_a_part && lines[at].trim() != format!("[{part}]") {
            true => format!("[{part}]"),
            false => String::new(),
        };
        unread.push(Unread {
            line: at + 1,
            key,
            is_strict_now: false,
        });
    }
    (Table::new(), unread)
}

/// Whether the settings have a part of this name, like `commands`.
fn has_part(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or(name);
    values_of(&Settings::default()).is_ok_and(|all| all.contains_key(first))
}

/// `ask` in the lines below `[commands]` is `commands.ask`.
fn key_at(lines: &[String], at: usize, name: &str) -> String {
    let name = name.trim().trim_matches('"');
    let above = lines[..at].iter().rev();
    let part = above
        .map(|line| line.trim())
        .find(|line| line.starts_with('[') && line.ends_with(']'));
    let part = part.map(|line| line.trim_matches(['[', ']']));
    part.map_or(name.to_string(), |part| [part, ".", name].concat())
}

/// The line where this value stands, counted from 1.
fn line_of(text: &str, path: &[String]) -> usize {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let wanted = path.join(".");
    let is_it = |at: &usize| {
        let line = lines[*at].trim();
        !line.starts_with('#')
            && line.split_once('=').is_some_and(|(name, _)| {
                let key = key_at(&lines, *at, name);
                wanted == key || wanted.starts_with(&[&key, "."].concat())
            })
    };
    (0..lines.len()).find(is_it).map_or(0, |at| at + 1)
}

// =============================================================================
// VALUES ONE BY ONE
// =============================================================================

fn values_of(settings: &Settings) -> Result<Table, String> {
    Table::try_from(settings).map_err(|e| e.to_string())
}

/// Each value with the way that leads to it.
fn leaves(table: &Table) -> Vec<(Vec<String>, Value)> {
    let mut all = Vec::new();
    for (name, value) in table {
        match value {
            Value::Table(inside) if !inside.is_empty() => {
                for (mut path, value) in leaves(inside) {
                    path.insert(0, name.clone());
                    all.push((path, value));
                }
            }
            value => all.push((vec![name.clone()], value.clone())),
        }
    }
    all
}

/// The way as it was joined with dots. Only a folder can have dots in its name,
/// and it is the last part.
fn parts(key: &str) -> Vec<String> {
    let most = match key.starts_with(A_FOLDER.0) {
        true => 3,
        false => usize::MAX,
    };
    key.splitn(most, '.').map(String::from).collect()
}

fn put(table: &mut Table, path: &[String], value: Value) {
    match path {
        [] => {}
        [name] => drop(table.insert(name.clone(), value)),
        [part, rest @ ..] => {
            let inside = table
                .entry(part.clone())
                .or_insert_with(|| Value::Table(Table::new()));
            if let Value::Table(inside) = inside {
                put(inside, rest, value);
            }
        }
    }
}

/// What is different: a value that is new or another one, or `None` where one
/// is gone.
fn changes(before: &Table, after: &Table) -> Vec<(Vec<String>, Option<Value>)> {
    let (old, new) = (leaves(before), leaves(after));
    let gone = old
        .iter()
        .filter(|(path, _)| !new.iter().any(|(now, _)| now == path))
        .map(|(path, _)| (path.clone(), None));
    let other = new
        .iter()
        .filter(|one| !old.contains(one))
        .map(|(path, value)| (path.clone(), Some(value.clone())));
    // What goes, goes first: an empty list of folders can become a full one.
    gone.chain(other).collect()
}

// =============================================================================
// THE WAY BACK
// =============================================================================

/// These don't go back with "undo". Some only note what was said or asked
/// before, and the others need more than a value to be changed.
const NO_WAY_BACK: &[&str] = &[
    "desktop.hotkey",
    "files.allowed",
    "paco.clean_up",
    "paco.firmware",
    "paco.flatpaks",
    "paco.housekeeping",
    "paco.snaps",
    "screen.access_was_off",
    "terminal.asked",
    "terminal.brought_up",
    "window.newest_at_bottom",
];

/// The values that changed, as they were before, for the list of what can be
/// undone. `None` where nothing changed that could go back.
pub fn what_was(before: &Settings, after: &Settings) -> Option<String> {
    let (before, after) = (values_of(before).ok()?, values_of(after).ok()?);
    let all: Vec<(Vec<String>, Option<Value>)> = changes(&after, &before)
        .into_iter()
        .filter(|(path, _)| {
            let key = path.join(".");
            let is_it = |one: &&str| key == **one || key.starts_with(&[one, "."].concat());
            !NO_WAY_BACK.iter().any(is_it)
        })
        .collect();
    match all.is_empty() {
        true => None,
        false => serde_json::to_string(&all).ok(),
    }
}

/// The settings of now, with what [`what_was`] wrote down in its old place.
pub fn as_it_was(now: &Settings, back: &str) -> Result<Settings, String> {
    let all: Vec<(Vec<String>, Option<Value>)> =
        serde_json::from_str(back).map_err(|e| e.to_string())?;
    let mut table = values_of(now)?;
    for (path, value) in all {
        match value {
            Some(value) => put(&mut table, &path, value),
            None => take_out(&mut table, &path),
        }
    }
    table.try_into().map_err(|e: toml::de::Error| e.to_string())
}

fn take_out(table: &mut Table, path: &[String]) {
    match path {
        [] => {}
        [name] => drop(table.remove(name)),
        [part, rest @ ..] => {
            if let Some(Value::Table(inside)) = table.get_mut(part) {
                take_out(inside, rest);
            }
        }
    }
}

// =============================================================================
// THE FILE ITSELF
// =============================================================================

/// Reads the settings at `path`. Only a file that can't be opened at all is an
/// error.
pub fn load(path: &Path) -> Result<Settings, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    let (mut settings, unread) = read(&text);
    if has_every_value(&text) {
        settings.usual_ones_of_today();
    } else if came_from_every_value(&text) {
        settings.usual_room_of_today();
    }
    let values = values_of(&settings)?;
    known(path, |known| *known = Known { values, unread });
    Ok(settings)
}

/// The lines that couldn't be read when the file at `path` was last loaded.
pub fn unread(path: &Path) -> Vec<Unread> {
    known(path, |known| known.unread.clone())
}

/// Written by a version that put every value in there. What was only the usual
/// value of that time isn't something that they chose.
fn has_every_value(text: &str) -> bool {
    let first = FILE_HEADER.lines().next().unwrap_or_default();
    text.starts_with(first) && !text.contains(ONLY_CHANGES.trim_end())
}

/// Had every value in it once and was then turned into one with only the
/// changes. The usual ones of that day were written down along the way, so they
/// look like a choice and are none.
///
/// Such a file is known by its note together with every line about the model on
/// this computer, because nobody writes all of those by hand. Someone who does
/// want exactly an old usual room in such a file has to take one of the other
/// lines out, or pick a number next to it.
fn came_from_every_value(text: &str) -> bool {
    let Ok(every) = values_of(&Settings::default()) else {
        return false;
    };
    let (table, _) = without_broken_lines(text);
    let part = |table: &Table| table.get("local").and_then(Value::as_table).cloned();
    let (Some(every), Some(here)) = (part(&every), part(&table)) else {
        return false;
    };
    text.contains(ONLY_CHANGES.trim_end()) && every.keys().all(|name| here.contains_key(name))
}

/// Writes what is different since the file was last read, and nothing else.
///
/// It goes through a second file, so that an interrupted save leaves the old
/// one intact.
pub fn save(settings: &Settings, path: &Path) -> Result<(), String> {
    let now = values_of(settings)?;
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let before = known(path, |known| known.values.clone());
    let before = match before.is_empty() {
        false => before,
        true => values_of(&read(&text).0)?,
    };
    let mut changes = changes(&before, &now);
    if has_every_value(&text) {
        // From here on a value in there is one that somebody chose, so the usual
        // ones of that time are brought up to date first. What was chosen just
        // now comes after them and wins.
        let old = values_of(&read(&text).0)?;
        let chosen = std::mem::replace(&mut changes, self::changes(&old, &before));
        changes.retain(|(path, _)| !chosen.iter().any(|(other, _)| other == path));
        changes.extend(chosen);
    }
    let text = with(&text, &changes)?;
    let folder = path.parent().ok_or("the settings have no folder")?;
    super::paths::create_private_dir(folder)
        .and_then(|()| {
            let temporary = folder.join(".config.toml.new");
            std::fs::write(&temporary, text)?;
            std::fs::rename(&temporary, path)
        })
        .map_err(|e| format!("cannot save {}: {}", path.display(), e))?;
    known(path, |known| known.values = now);
    Ok(())
}

/// The text of the file with these values in it, and all else as it was.
fn with(text: &str, changes: &[(Vec<String>, Option<Value>)]) -> Result<String, String> {
    let mut document: DocumentMut = match text.parse() {
        Ok(document) => document,
        // A line that is no TOML stays in there as a note.
        Err(_) => as_notes(text).parse().unwrap_or_default(),
    };
    for (path, value) in changes {
        set(document.as_item_mut(), path, value.as_ref())?;
    }
    let text = document.to_string();
    Ok(match text.contains(ONLY_CHANGES.trim_end()) {
        true => text,
        false => match text.strip_prefix(FILE_HEADER) {
            Some(rest) => [FILE_HEADER, ONLY_CHANGES, rest].concat(),
            None => match text.starts_with('#') || !text.trim().is_empty() {
                // Their own file. It only gets the values.
                true => text,
                false => [FILE_HEADER, ONLY_CHANGES, "\n", text.trim_start()].concat(),
            },
        },
    })
}

/// The same text with "# " before each line that can't be read.
fn as_notes(text: &str) -> String {
    let (_, unread) = without_broken_lines(text);
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for one in unread {
        if let Some(line) = lines.get_mut(one.line.wrapping_sub(1)) {
            let part = one.key.clone();
            *line = match line.trim().starts_with('[') && has_part(&part) {
                true => format!("[{part}]"),
                false => format!("# {line}"),
            };
        }
    }
    lines.join("\n") + "\n"
}

/// Puts one value where it belongs. A note at the end of its line stays.
fn set(item: &mut Item, path: &[String], value: Option<&Value>) -> Result<(), String> {
    let Some((name, rest)) = path.split_first() else {
        return Ok(());
    };
    if rest.is_empty() {
        let Some(table) = item.as_table_like_mut() else {
            return Ok(());
        };
        let Some(value) = value else {
            table.remove(name);
            return Ok(());
        };
        let mut new: toml_edit::Value = value
            .to_string()
            .parse()
            .map_err(|e: toml_edit::TomlError| e.to_string())?;
        if let Some(old) = table.get(name).and_then(Item::as_value) {
            *new.decor_mut() = old.decor().clone();
        }
        table.insert(name, Item::Value(new));
        return Ok(());
    }
    let table = item.as_table_like_mut().ok_or("no table")?;
    if table.get(name).is_none_or(|inside| !inside.is_table_like()) {
        table.insert(name, Item::Table(toml_edit::Table::new()));
    }
    match table.get_mut(name) {
        Some(inside) => set(inside, rest, value),
        None => Ok(()),
    }
}

// =============================================================================
// TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::consent::Asking;
    use crate::core::settings::{AiMode, May};

    /// What `text` becomes when `change` was made to it.
    fn after(text: &str, change: impl FnOnce(&mut Settings)) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let mut settings = load(&path).unwrap();
        change(&mut settings);
        save(&settings, &path).unwrap();
        assert_eq!(load(&path).unwrap(), settings);
        std::fs::read_to_string(&path).unwrap()
    }

    #[test]
    fn a_note_and_a_line_of_theirs_stay() {
        let theirs =
            "# mine\n[local]\nmodel = \"small:2b\" # fits in 8 GB\n\n[weather]\ntown = \"Oslo\"\n";
        let now = after(theirs, |settings| settings.weather.town = "Bergen".into());
        assert_eq!(now, theirs.replace("Oslo", "Bergen"));
        let now = after(theirs, |settings| settings.local.model = "big:4b".into());
        assert_eq!(now, theirs.replace("small:2b", "big:4b"));
    }

    #[test]
    fn what_they_write_while_he_runs_stays_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut settings = load(&path).unwrap();
        settings.weather.town = "Oslo".into();
        save(&settings, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("timeout_secs"),
            "only what was chosen: {text}"
        );
        std::fs::write(&path, [&text, "\n[local]\nmodel = \"small:2b\"\n"].concat()).unwrap();
        settings.commands.ask = Asking::More;
        save(&settings, &path).unwrap();
        let read = load(&path).unwrap();
        assert_eq!(read.local.model, "small:2b");
        assert_eq!(read.weather.town, "Oslo");
        assert_eq!(read.commands.ask, Asking::More);
    }

    #[test]
    fn a_mistake_costs_one_value() {
        for (text, key, line) in [
            (
                "[weather]\ntown = Oslo\n[local]\nmodel = \"small:2b\"\n",
                "weather.town",
                2,
            ),
            (
                "[local]\nmodel = \"small:2b\"\ntimeout_secs = \"soon\"\n",
                "local.timeout_secs",
                3,
            ),
            (
                "[local]\nmodel = \"small:2b\"\n[local]\ntimeout_secs = 9\n",
                "local",
                3,
            ),
            (
                "[local]\nmodel = \"small:2b\"\nwhat is this\n",
                "local.what",
                3,
            ),
        ] {
            let (settings, unread) = read(text);
            assert_eq!(settings.local.model, "small:2b", "{text}: {unread:?}");
            let found: Vec<_> = unread.iter().map(|u| (u.key.as_str(), u.line)).collect();
            assert_eq!(found, [(key, line)], "{text}");
        }
    }

    #[test]
    fn a_mistake_about_what_he_may_do_is_the_strictest_choice() {
        let text = "[commands]\nask = less\nno_bash = \"nope\"\n[ai]\nmode = \"clowd\"\n\
            [files.may]\n\"~/Letters\" = \"reed\"\n\"~/Notes.d\" = \"read\"\n";
        let (settings, unread) = read(text);
        assert_eq!(settings.commands.ask, Asking::More);
        assert!(settings.commands.no_bash);
        assert_eq!(settings.ai.mode, AiMode::Local);
        assert_eq!(settings.files.may["~/Letters"], May::Never);
        assert_eq!(settings.files.may["~/Notes.d"], May::Read);
        assert!(unread.iter().all(|one| one.is_strict_now), "{unread:?}");
        assert_eq!(unread.len(), 4);
        // The part whose bracket is missing is still that part.
        let (settings, unread) = read("[weather]\ntown = \"Oslo\"\n[commands\nask = \"more\"\n");
        assert_eq!(settings.commands.ask, Asking::More, "{unread:?}");
    }

    #[test]
    fn each_strictest_choice_is_one() {
        for (key, _) in STRICTEST {
            let mut table = Table::new();
            put(&mut table, &parts(key), strictest(key).unwrap());
            let read: Settings = table.clone().try_into().unwrap();
            let now = values_of(&read).unwrap();
            let (path, value) = leaves(&table).remove(0);
            let is_there = leaves(&now).contains(&(path, value));
            assert!(is_there, "{key}");
        }
    }

    #[test]
    fn a_broken_line_is_still_there_after_a_save() {
        let now = after("[weather]\ntown = Oslo\n", |settings| {
            settings.commands.ask = Asking::More;
        });
        assert!(
            now.contains("# town = Oslo") && now.contains("ask = \"more\""),
            "{now}"
        );
    }

    #[test]
    fn a_folder_comes_and_goes() {
        let level = |settings: &mut Settings| {
            settings.files.may.insert("~/My Letters".into(), May::Read);
        };
        let with = after("", level);
        assert!(with.contains("\"~/My Letters\" = \"read\""), "{with}");
        let without = after(&with, |settings| settings.files.may.clear());
        assert!(!without.contains("Letters"), "{without}");
    }

    #[test]
    fn a_change_goes_back_and_leaves_the_others() {
        let mut was = Settings::default();
        was.files.may.insert("~/Letters".into(), May::Read);
        let mut now = was.clone();
        now.weather.town = "Oslo".into();
        now.files.may.clear();
        let back = what_was(&was, &now).unwrap();
        now.commands.ask = Asking::More;
        let then = as_it_was(&now, &back).unwrap();
        assert_eq!(then.weather.town, was.weather.town);
        assert_eq!(then.files.may, was.files.may);
        assert_eq!(then.commands.ask, Asking::More);
        let mut only_noted = was.clone();
        only_noted.terminal.brought_up = true;
        assert_eq!(what_was(&was, &only_noted), None);
    }

    /// A version before this one wrote every value down.
    #[test]
    fn a_number_that_they_chose_stays_that_number() {
        let old = [FILE_HEADER, "\n[local]\ncontext_tokens = 4096\n"].concat();
        let is = read(&old).0;
        assert_eq!(is.local.context_tokens, 4096);
        let now = after(&old, |settings| {
            assert_ne!(settings.local.context_tokens, 4096, "it was never a choice");
            settings.local.context_tokens = 4096;
        });
        assert!(now.contains("context_tokens = 4096"), "{now}");
        let now = after(&old, |settings| settings.weather.town = "Oslo".into());
        assert!(!now.contains("4096"), "{now}");
        // And in a file of their own it was a choice all along.
        let own = "[local]\ncontext_tokens = 4096\n";
        after(own, |settings| {
            assert_eq!(settings.local.context_tokens, 4096)
        });
    }

    /// The version that turned a full file into one with only the changes wrote
    /// the usual room of its day in there. That isn't a choice either, and the
    /// file stays as it is, so that an older version still finds its own.
    #[test]
    fn a_room_that_was_only_brought_up_to_date_grows_with_the_usual_one() {
        let usual = Settings::default().local.context_tokens;
        let mut then = Settings::default();
        then.local.context_tokens = 8192;
        let local = toml::to_string(&then.local).unwrap();
        let turned = [FILE_HEADER, ONLY_CHANGES, "\n[local]\n", &local].concat();
        let now = after(&turned, |settings| {
            assert_eq!(settings.local.context_tokens, usual);
            settings.weather.town = "Oslo".into();
        });
        assert!(now.contains("context_tokens = 8192"), "{now}");
        // One line about it, in a file that always had only changes: a choice.
        let chosen = [
            FILE_HEADER,
            ONLY_CHANGES,
            "\n[local]\ncontext_tokens = 8192\n",
        ]
        .concat();
        after(&chosen, |settings| {
            assert_eq!(settings.local.context_tokens, 8192)
        });
        // And another number in a turned file is one too.
        let other = turned.replace("8192", "12000");
        after(&other, |settings| {
            assert_eq!(settings.local.context_tokens, 12_000)
        });
    }
}

// =============================================================================
// END OF FILE
// =============================================================================
