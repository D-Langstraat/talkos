//! What is kept, in ten boxes that somebody can tick.
//!
//! [`stores`] lists the files. This says to which box each file belongs, and
//! where a file holds more than one thing, each table and each key in it. So
//! a box can go or be taken along by itself. Everything is in exactly one box
//! or named in [`IN_NONE`], and tests hold the code to that: a new table that
//! nobody put in a box fails them.

use super::assistant::learned;
use super::{lang, paths, stores};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Chats,
    HowTheyTalk,
    AboutThem,
    Lists,
    Lookups,
    Commands,
    History,
    Settings,
    CloudKey,
    Frustrations,
}

pub struct Bin {
    pub kind: Kind,
    /// How a command names it: "web-lookups".
    pub word: &'static str,
    /// Files and folders in the data folder that are only about this.
    pub files: &'static [&'static str],
    /// Files in the folder for settings.
    pub settings: &'static [&'static str],
    /// Tables of `memory.db`.
    pub tables: &'static [&'static str],
    /// Keys in its table of single things. One that ends in "*" stands for
    /// all that begin like that.
    pub keys: &'static [&'static str],
}

impl Bin {
    /// "How you talk".
    pub fn name(&self) -> &'static str {
        lang::named("boxes", self.word)
    }

    /// What is in it and where, behind the small "i".
    pub fn more(&self) -> &'static str {
        lang::named("boxes_more", self.word)
    }
}

const NOTHING: Bin = Bin {
    kind: Kind::Chats,
    word: "",
    files: &[],
    settings: &[],
    tables: &[],
    keys: &[],
};

pub const ALL: [Bin; 10] = [
    Bin {
        kind: Kind::Chats,
        word: "chats",
        files: &["leaving.json", "pictures"],
        tables: &[
            "conversations",
            "conversation_messages",
            "chat_names",
            "old_chats",
            "episodic_memory",
            "what_he_read",
        ],
        keys: &["last_user_text", "last_open_app", "last here"],
        ..NOTHING
    },
    Bin {
        kind: Kind::HowTheyTalk,
        word: "how-you-talk",
        // With lessons that are kept beside facts, see `learned.rs`.
        tables: &[
            "learned_ways",
            "learned_words",
            "learned_history",
            // Of older versions, and still there for them.
            "learned_near",
            "learned_questions",
            "learned_format",
            // Comes back by itself, as on the first day.
            "learned_start",
        ],
        ..NOTHING
    },
    Bin {
        kind: Kind::AboutThem,
        word: "about-you",
        files: &["media.json"],
        ..NOTHING
    },
    Bin {
        kind: Kind::Lists,
        word: "lists",
        files: &["setups.json", "schedules.json"],
        tables: &["todos", "timers", "todo_lists", "todo_marks", "todo_runs"],
        ..NOTHING
    },
    Bin {
        kind: Kind::Lookups,
        word: "web-lookups",
        files: &["looked_up.json", "shown"],
        keys: &["searches of the web"],
        ..NOTHING
    },
    Bin {
        kind: Kind::Commands,
        word: "commands",
        files: &["logs", "history", "running.json"],
        tables: &["timeline"],
        ..NOTHING
    },
    Bin {
        kind: Kind::History,
        word: "pc-history",
        files: &[
            "system.db",
            "undo.json",
            "copies",
            "backup",
            "private-folder",
            "self",
        ],
        keys: &[
            "trouble on this computer",
            "settings that moved",
            "starts by itself",
            "going back to a snapshot",
            "got to *",
            "versions before *",
        ],
        ..NOTHING
    },
    Bin {
        kind: Kind::Settings,
        word: "settings",
        // The text of the files that he may read goes with that yes.
        files: &["always.json", "files.db"],
        settings: &["config.toml", "look.toml"],
        tables: &["character_settings"],
        keys: &[
            "asked about folders from before",
            "the trash empties because of me",
            "the model, said again",
            "housekeeping told",
            "a backup by itself began",
            "said that *",
            "version that said hello",
            "version before that",
        ],
    },
    Bin {
        kind: Kind::CloudKey,
        word: "cloud-key",
        files: &["cloud.key", "search.key"],
        // Up to 0.5.4 it lay there.
        settings: &["cloud.key"],
        ..NOTHING
    },
    Bin {
        kind: Kind::Frustrations,
        word: "frustrations",
        tables: &["frustrations"],
        ..NOTHING
    },
];

/// Holds more than one box: its tables, its keys or its lessons are told apart.
pub const SHARED: &[&str] = &["memory.db", "kv_memory", "assistant.learned"];
/// Made again from what is still there, so it goes with either of the boxes
/// that it was made from.
pub const MADE_AGAIN: &[(&str, &[Kind])] = &[("semantic_index", &[Kind::Chats, Kind::Commands])];
/// Nothing of theirs: Ubuntu's own help pages, answers to questions that are
/// ours, and how the desktop was before TalkOS came, which is what puts it back.
pub const IN_NONE: &[&str] = &["manuals.db", "self_test", "desktop-before.json"];

pub fn called(word: &str) -> Option<&'static Bin> {
    ALL.iter().find(|one| one.word == word)
}

pub fn of(kind: Kind) -> &'static Bin {
    let at = ALL.iter().position(|one| one.kind == kind);
    &ALL[at.unwrap_or_default()]
}

/// The box that a key of `kv_memory` is in.
pub fn of_key(key: &str) -> Option<Kind> {
    let fits = |one: &&str| match one.strip_suffix('*') {
        Some(start) => key.starts_with(start),
        None => *one == key,
    };
    let found = ALL.iter().find(|bin| bin.keys.iter().any(&fits));
    found.map(|bin| bin.kind)
}

fn database() -> Result<Option<Connection>, String> {
    let file = stores::at("memory.db");
    if !file.exists() {
        return Ok(None);
    }
    let open = || -> rusqlite::Result<Connection> {
        let db = Connection::open(file)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        // What goes is written over, and not only marked as free.
        db.pragma_update(None, "secure_delete", true)?;
        Ok(db)
    };
    open().map(Some).map_err(|e| e.to_string())
}

fn has_table(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    let ask = "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1";
    let there = db.query_row(ask, [name], |_| Ok(())).optional()?;
    Ok(there.is_some())
}

fn rows(db: &Connection, table: &str) -> rusqlite::Result<usize> {
    if !has_table(db, table)? {
        return Ok(0);
    }
    // What everybody starts with is nothing of theirs.
    let count = match table {
        "learned_start" => return Ok(0),
        "learned_ways" => "SELECT count(*) FROM learned_ways WHERE how != 'start'".to_string(),
        _ => format!("SELECT count(*) FROM {table}"),
    };
    let count: i64 = db.query_row(&count, [], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or_default())
}

fn keys_in(db: &Connection, kind: Kind) -> rusqlite::Result<Vec<String>> {
    if !has_table(db, "kv_memory")? {
        return Ok(Vec::new());
    }
    let mut ask = db.prepare("SELECT key FROM kv_memory")?;
    let all = ask.query_map([], |row| row.get::<_, String>(0))?;
    let all: rusqlite::Result<Vec<String>> = all.collect();
    Ok(all?
        .into_iter()
        .filter(|key| of_key(key) == Some(kind))
        .collect())
}

/// Everything on the disk that is only about this.
fn files_of(bin: &Bin) -> Vec<PathBuf> {
    let made_again = MADE_AGAIN
        .iter()
        .filter(|(_, from)| from.contains(&bin.kind))
        .map(|(name, _)| *name);
    let here = bin.files.iter().copied().chain(made_again);
    let here = here.flat_map(|name| stores::with_what_lies_beside(&stores::at(name)));
    let settings = bin.settings.iter();
    let settings =
        settings.flat_map(|name| stores::with_what_lies_beside(&paths::config_dir().join(name)));
    // What the desktop extension keeps of pictures that were pasted into a
    // chat, until they log out.
    let pasted = (bin.kind == Kind::Chats).then(pasted_pictures);
    let all = here.chain(settings).chain(pasted);
    all.filter(|path| path.exists()).collect()
}

fn went_file() -> PathBuf {
    paths::runtime_dir().join("boxes-went")
}

/// For whoever still has it in mind: the service, and its window.
pub fn say_that_they_went(kinds: &[Kind]) {
    let words: Vec<&str> = kinds.iter().map(|kind| of(*kind).word).collect();
    let _ = std::fs::write(went_file(), words.join(" "));
}

/// The boxes that were emptied from outside since somebody asked last.
pub fn that_went() -> Vec<Kind> {
    let Ok(words) = std::fs::read_to_string(went_file()) else {
        return Vec::new();
    };
    let _ = std::fs::remove_file(went_file());
    let words = words.split_whitespace();
    words.filter_map(called).map(|bin| bin.kind).collect()
}

/// The same, without taking note of it.
pub fn went_just_now(kind: Kind) -> bool {
    let words = std::fs::read_to_string(went_file()).unwrap_or_default();
    words.split_whitespace().any(|word| word == of(kind).word)
}

/// What is in a box right now, as numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inside {
    /// Chats, phrases, lists: what a person would count.
    pub things: usize,
    /// Lines in tables, keys and lessons, all of them.
    pub lines: usize,
    pub files: Vec<PathBuf>,
    pub bytes: u64,
}

impl Inside {
    pub fn is_empty(&self) -> bool {
        self.lines == 0 && self.files.is_empty()
    }
}

pub fn inside(kind: Kind) -> Result<Inside, String> {
    let inside = counted(kind)?;
    let bytes = inside.files.iter().map(|file| stores::size(file)).sum();
    Ok(Inside { bytes, ..inside })
}

/// The same without how big it is, which takes a while for a full folder.
pub fn counted(kind: Kind) -> Result<Inside, String> {
    let bin = of(kind);
    let mut inside = Inside {
        files: files_of(bin),
        ..Inside::default()
    };
    if let Some(db) = database()? {
        let count = || -> rusqlite::Result<(usize, usize)> {
            let mut lines = keys_in(&db, kind)?.len();
            for table in bin.tables {
                lines += rows(&db, table)?;
            }
            // One that nobody said anything in is no chat yet.
            let things = match (kind, bin.tables.first()) {
                (Kind::Chats, _) if has_table(&db, "conversation_messages")? => {
                    let ask = "SELECT count(DISTINCT conversation_id) FROM conversation_messages";
                    let chats: i64 = db.query_row(ask, [], |row| row.get(0))?;
                    usize::try_from(chats).unwrap_or_default()
                }
                (_, Some(table)) => rows(&db, table)?,
                (_, None) => 0,
            };
            Ok((things, lines))
        };
        let (things, lines) = count().map_err(|e| e.to_string())?;
        let lessons = learned::lessons_in(&db, kind);
        inside.lines = lines + lessons;
        inside.things = things + lessons;
    }
    Ok(inside)
}

/// What never leaves with the rest: a key in a folder on a desktop is a key
/// that somebody finds.
pub const STAYS_HERE: Kind = Kind::CloudKey;

/// A copy of these boxes in a folder that isn't there yet: one folder for each
/// box, with its tables as sheets, its chats as text and its files as they
/// are. Gives how many boxes had something in them.
pub fn copy_out(kinds: &[Kind], into: &Path) -> Result<usize, String> {
    use std::os::unix::fs::DirBuilderExt;
    let folder = |path: &Path| {
        let mut new = std::fs::DirBuilder::new();
        new.mode(0o700).create(path).map_err(|e| e.to_string())
    };
    folder(into)?;
    let db = database()?;
    let mut boxes = 0;
    for kind in kinds.iter().filter(|kind| **kind != STAYS_HERE) {
        let bin = of(*kind);
        if inside(*kind)?.is_empty() {
            continue;
        }
        let here = into.join(bin.name());
        folder(&here)?;
        for file in files_of(bin) {
            let made_again = MADE_AGAIN.iter().any(|(name, _)| file == stores::at(name));
            // What a database has beside it is inside its copy.
            let beside = file.to_string_lossy().ends_with("-wal")
                || file.to_string_lossy().ends_with("-shm");
            if !made_again && !beside {
                let name = file.file_name().unwrap_or_default();
                copy_one(&file, &here.join(name))?;
            }
        }
        if let Some(db) = &db {
            write_out(db, bin, &here).map_err(|e| format!("memory.db: {e}"))?;
        }
        boxes += 1;
    }
    Ok(boxes)
}

fn copy_one(from: &Path, to: &Path) -> Result<(), String> {
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", from.display());
    let kind = std::fs::symlink_metadata(from).map_err(|e| wrong(&e))?;
    if kind.is_dir() {
        std::fs::create_dir(to).map_err(|e| wrong(&e))?;
        for one in std::fs::read_dir(from).map_err(|e| wrong(&e))? {
            let one = one.map_err(|e| wrong(&e))?;
            copy_one(&one.path(), &to.join(one.file_name()))?;
        }
        return Ok(());
    }
    if from.extension().is_some_and(|end| end == "db") {
        // Whole, also while somebody writes to it.
        let copy = || -> rusqlite::Result<()> {
            let db = Connection::open(from)?;
            db.busy_timeout(std::time::Duration::from_secs(10))?;
            db.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
            Ok(())
        };
        return copy().map_err(|e| wrong(&e));
    }
    // A link stays a link, and a socket is nothing to copy.
    if kind.is_symlink() {
        let leads_to = std::fs::read_link(from).map_err(|e| wrong(&e))?;
        return std::os::unix::fs::symlink(leads_to, to).map_err(|e| wrong(&e));
    }
    if kind.is_file() {
        std::fs::copy(from, to).map_err(|e| wrong(&e))?;
    }
    Ok(())
}

/// The tables of a box as sheets, its keys and lessons as another one, and
/// chats the way people read them.
fn write_out(db: &Connection, bin: &Bin, here: &Path) -> Result<(), String> {
    let wrong = |e: rusqlite::Error| e.to_string();
    let write =
        |name: &str, text: String| std::fs::write(here.join(name), text).map_err(|e| e.to_string());
    for table in bin.tables {
        if rows(db, table).map_err(wrong)? == 0 || *table == "conversation_messages" {
            continue;
        }
        write(&[table, ".csv"].concat(), sheet(db, table).map_err(wrong)?)?;
    }
    let mut single = String::new();
    for key in keys_in(db, bin.kind).map_err(wrong)? {
        let ask = "SELECT CAST(value AS TEXT) FROM kv_memory WHERE key = ?1";
        let value: Option<String> = db.query_row(ask, [&key], |row| row.get(0)).map_err(wrong)?;
        single += &format!("{},{}\n", cell(&key), cell(&value.unwrap_or_default()));
    }
    if !single.is_empty() {
        write("more.csv", single)?;
    }
    if let Some(lessons) = learned::lessons_as_text(db, bin.kind) {
        write("learned.json", lessons)?;
    }
    if bin.tables.contains(&"conversation_messages") {
        for (name, text) in chats(db).map_err(wrong)? {
            write(&name, text)?;
        }
    }
    Ok(())
}

fn cell(text: &str) -> String {
    match text.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_string(),
    }
}

fn sheet(db: &Connection, table: &str) -> rusqlite::Result<String> {
    use rusqlite::types::ValueRef;
    let mut ask = db.prepare(&format!("SELECT * FROM {table}"))?;
    let names: Vec<String> = ask.column_names().map(cell).collect();
    let mut sheet = names.join(",") + "\n";
    let mut rows = ask.query([])?;
    while let Some(row) = rows.next()? {
        let mut line = Vec::new();
        for at in 0..names.len() {
            line.push(match row.get_ref(at)? {
                ValueRef::Null | ValueRef::Blob(_) => String::new(),
                ValueRef::Integer(number) => number.to_string(),
                ValueRef::Real(number) => number.to_string(),
                ValueRef::Text(text) => cell(&String::from_utf8_lossy(text)),
            });
        }
        sheet += &(line.join(",") + "\n");
    }
    Ok(sheet)
}

/// Each chat as a file of its own, named by its day and what it's called.
fn chats(db: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    if rows(db, "conversation_messages")? == 0 {
        return Ok(Vec::new());
    }
    let mut ask = db.prepare(
        "SELECT c.id, c.created_at, COALESCE(c.title, ''), m.role, m.timestamp, m.message
         FROM conversation_messages m JOIN conversations c ON c.id = m.conversation_id
         ORDER BY c.id, m.id",
    )?;
    let mut rows = ask.query([])?;
    let mut all: Vec<(i64, String, String)> = Vec::new();
    while let Some(row) = rows.next()? {
        let (id, began, title): (i64, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let (role, at, text): (String, String, String) = (row.get(3)?, row.get(4)?, row.get(5)?);
        if all.last().map(|chat| chat.0) != Some(id) {
            // Nothing in a title may lead to another folder.
            let title: String = title
                .chars()
                .map(|c| if c == '/' || c.is_control() { ' ' } else { c })
                .take(60)
                .collect();
            let day: String = began.chars().take(10).collect();
            let name = [day.as_str(), &id.to_string(), title.trim()].join(" ");
            all.push((id, name + ".txt", String::new()));
        }
        if let Some((_, _, whole)) = all.last_mut() {
            let at: String = at.chars().take(16).collect();
            *whole += &[&at.replace('T', " "), " ", &role, "\n", &text, "\n\n"].concat();
        }
    }
    Ok(all
        .into_iter()
        .map(|(_, name, text)| (name, text))
        .collect())
}

/// Take all of it away, for good. What couldn't go is said, and the rest goes
/// all the same.
pub fn empty(kinds: &[Kind]) -> Result<(), String> {
    let mut wrong: Vec<String> = Vec::new();
    let place = stores::at("memory.db");
    let everything = ALL.iter().all(|bin| kinds.contains(&bin.kind));
    // Nothing can be taken out of a damaged one, and it still holds what was
    // said. So with everything it goes as a whole.
    let goes_whole = everything && super::memory::is_damaged(&place);
    // One that was moved aside is full of chats too.
    let old = match goes_whole || kinds.contains(&Kind::Chats) {
        true => stores::with_what_lies_beside(&place),
        false => Vec::new(),
    };
    for file in old {
        let aside = file.to_string_lossy().contains(super::keep::UNREADABLE);
        if goes_whole || aside {
            wrong.extend(stores::remove(&file).err());
        }
    }
    match database() {
        Ok(Some(mut db)) => {
            let mut clear = || -> rusqlite::Result<()> {
                let all = db.transaction()?;
                for kind in kinds {
                    for table in of(*kind).tables {
                        if has_table(&all, table)? {
                            all.execute(&format!("DELETE FROM {table}"), [])?;
                        }
                    }
                    for key in keys_in(&all, *kind)? {
                        all.execute("DELETE FROM kv_memory WHERE key = ?1", [key])?;
                    }
                    learned::drop_lessons_in(&all, *kind)?;
                }
                if everything {
                    // Everything is everything, also what no box knows of.
                    let ask = "SELECT name FROM sqlite_master WHERE type = 'table'
                               AND name NOT LIKE 'sqlite_%'";
                    let tables: rusqlite::Result<Vec<String>> =
                        all.prepare(ask)?.query_map([], |row| row.get(0))?.collect();
                    for table in tables? {
                        all.execute(&["DELETE FROM ", &table].concat(), [])?;
                    }
                }
                all.commit()?;
                // Written anew, so nothing of it stays between the lines.
                db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
            };
            if let Err(e) = clear() {
                wrong.push(format!("memory.db: {e}"));
            }
        }
        Ok(None) => {}
        Err(e) => wrong.push(format!("memory.db: {e}")),
    }
    for kind in kinds {
        for file in files_of(of(*kind)) {
            if let Err(e) = stores::remove(&file) {
                wrong.push(e);
            }
        }
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("\n")),
    }
}

/// Where a picture goes that was pasted, until the computer goes off.
fn pasted_pictures() -> PathBuf {
    paths::runtime_dir().join("talkos-pasted")
}

/// It has no name that they gave it, so its path tells them nothing.
pub fn was_pasted(picture: &Path) -> bool {
    picture.starts_with(pasted_pictures())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::stores::STORES;

    fn boxes_with(name: &str, of: fn(&Bin) -> &'static [&'static str]) -> usize {
        ALL.iter().filter(|bin| of(bin).contains(&name)).count()
    }

    #[test]
    fn every_file_is_in_one_box() {
        for store in STORES {
            let places = boxes_with(store.name, |bin| bin.files);
            let elsewhere = SHARED.contains(&store.name)
                || IN_NONE.contains(&store.name)
                || MADE_AGAIN.iter().any(|(name, _)| *name == store.name);
            assert_eq!(places + usize::from(elsewhere), 1, "{}", store.name);
        }
        for bin in &ALL {
            for file in bin.files {
                assert!(STORES.iter().any(|store| store.name == *file), "{file}");
            }
        }
    }

    /// Every key that the code writes, read from the code.
    #[test]
    fn every_key_is_in_one_box() {
        for key in ["last here", "said that a backup failed", "got to snaps"] {
            assert!(of_key(key).is_some(), "{key}");
        }
        assert_eq!(of_key("something new"), None);
    }

    #[test]
    fn each_has_a_word_of_its_own() {
        for (at, bin) in ALL.iter().enumerate() {
            let first = ALL.iter().position(|one| one.word == bin.word);
            assert_eq!(first, Some(at), "{}", bin.word);
            assert_eq!(of(bin.kind).word, bin.word);
            assert!(!bin.name().is_empty() && !bin.more().is_empty());
        }
    }
}
