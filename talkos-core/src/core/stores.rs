//! Every place TalkOS keeps something about the person using it.
//!
//! People control their own data. So whatever is stored has to be on this
//! list: the user can ask to see it, and `clear` removes it. Nothing else in
//! TalkOS may build a path in the data folder; a test holds the code to that.

use super::exec::journal::Journal;
use super::{keep, paths};
use crate::core::lang;
use std::path::{Path, PathBuf};

/// What a store is about, for clearing one kind of thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// What was said, and what Paco knows from it.
    Chats,
    /// Copies of text made to search quickly.
    Search,
    /// What happened: commands, errors, what went to the cloud.
    Records,
    /// The user's keys for services in the cloud.
    Keys,
    /// Changes TalkOS made to itself.
    Changes,
    /// Needed to put the desktop back when TalkOS is removed. Stays.
    Undo,
}

pub struct Store {
    /// The file or folder in the data folder.
    pub name: &'static str,
    pub part: Part,
}

impl Store {
    /// What is in it, said to the user.
    pub fn holds(&self) -> &'static str {
        lang::named("holds", self.name)
    }
}

pub const STORES: &[Store] = &[
    Store {
        name: "memory.db",
        part: Part::Chats,
    },
    Store {
        name: "pictures",
        part: Part::Chats,
    },
    Store {
        name: "semantic_index",
        part: Part::Search,
    },
    Store {
        name: "files.db",
        part: Part::Search,
    },
    Store {
        name: "manuals.db",
        part: Part::Search,
    },
    Store {
        name: "logs",
        part: Part::Records,
    },
    Store {
        name: "system.db",
        part: Part::Records,
    },
    Store {
        name: "history",
        part: Part::Records,
    },
    Store {
        name: "self",
        part: Part::Changes,
    },
    Store {
        name: "self_test",
        part: Part::Records,
    },
    Store {
        name: "setups.json",
        part: Part::Chats,
    },
    Store {
        name: "media.json",
        part: Part::Chats,
    },
    Store {
        name: "looked_up.json",
        part: Part::Chats,
    },
    Store {
        name: "shown",
        part: Part::Chats,
    },
    Store {
        name: "schedules.json",
        part: Part::Chats,
    },
    Store {
        name: "leaving.json",
        part: Part::Chats,
    },
    Store {
        name: "running.json",
        part: Part::Records,
    },
    Store {
        name: "backup",
        part: Part::Records,
    },
    Store {
        name: "private-folder",
        part: Part::Records,
    },
    Store {
        name: "always.json",
        part: Part::Records,
    },
    Store {
        name: "cloud.key",
        part: Part::Keys,
    },
    Store {
        name: "search.key",
        part: Part::Keys,
    },
    Store {
        name: "undo.json",
        part: Part::Changes,
    },
    Store {
        name: "copies",
        part: Part::Changes,
    },
    Store {
        name: "desktop-before.json",
        part: Part::Undo,
    },
];

/// SQLite keeps recent writes in files next to the database, and a list that
/// couldn't be read lies beside the new one.
const BESIDE: [&str; 7] = [
    "-wal",
    "-shm",
    "-journal",
    keep::UNREADABLE,
    ".unreadable-wal",
    ".unreadable-shm",
    keep::NEW,
];

/// The place of a store.
///
/// # Panics
/// When the name isn't on the list, so a new store can't be forgotten.
pub fn at(name: &str) -> PathBuf {
    assert!(
        STORES.iter().any(|s| s.name == name),
        "{name} is not registered in core/stores.rs"
    );
    paths::data_dir().join(name)
}

/// What was in a file that lies beside a store, said to the user.
pub fn what_is_in(file: &Path) -> &'static str {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let store = STORES.iter().find(|store| name.starts_with(store.name));
    store.map_or("", Store::holds)
}

/// The place of something in a store, like "logs/runtime/today.log".
pub fn inside(path: &str) -> Option<PathBuf> {
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let known = STORES.iter().any(|s| s.name == name);
    let store = known.then(|| at(name))?;
    Some(if rest.is_empty() {
        store
    } else {
        store.join(rest)
    })
}

/// Remove everything of these kinds.
pub fn clear(parts: &[Part]) -> Result<(), String> {
    for store in STORES
        .iter()
        .filter(|s| parts.contains(&s.part) && s.part != Part::Undo)
    {
        let path = at(store.name);
        remove(&path)?;
        for ending in BESIDE {
            remove(&paths::data_dir().join(format!("{}{ending}", store.name)))?;
        }
    }
    Ok(())
}

/// Everything about the user, wherever it is.
pub fn clear_all() -> Result<(), String> {
    clear(&[
        Part::Chats,
        Part::Search,
        Part::Records,
        Part::Keys,
        Part::Changes,
    ])?;
    super::keys::remove_for_searches()?;
    super::keys::remove()
}

/// A file, and what programs put beside it for a while.
pub fn with_what_lies_beside(path: &Path) -> Vec<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = BESIDE
        .iter()
        .map(|end| path.with_file_name(format!("{name}{end}")));
    std::iter::once(path.to_path_buf()).chain(beside).collect()
}

pub(super) fn remove(path: &Path) -> Result<(), String> {
    let removed = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match removed {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("I couldn't remove {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Each store that exists, what it holds and how big it is.
pub fn list() -> Vec<String> {
    STORES
        .iter()
        .filter(|store| at(store.name).exists())
        .map(|store| {
            let size = size(&at(store.name));
            let size = match size {
                0..=999_999 => format!("{} KB", size.div_ceil(1000)),
                _ => format!("{:.1} MB", size as f64 / 1e6),
            };
            format!("{}: {} ({size})", store.name, store.holds())
        })
        .collect()
}

/// What should be gone after [`clear_all`], and isn't.
pub fn left_over() -> Vec<String> {
    STORES
        .iter()
        .filter(|store| store.part != Part::Undo && at(store.name).exists())
        .map(|store| store.name.to_string())
        .collect()
}

/// Anything in the data folder that nobody registered.
pub fn strays() -> Vec<String> {
    let known = |name: &str| {
        STORES.iter().any(|s| {
            name.strip_prefix(s.name)
                .is_some_and(|rest| rest.is_empty() || BESIDE.contains(&rest))
        })
    };
    std::fs::read_dir(paths::data_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !known(name))
        .collect()
}

/// Take a wording out of the logs and the history. Forgetting that leaves a
/// copy in a log isn't forgetting.
pub fn scrub_records(wording: &str) -> std::io::Result<()> {
    let wording = wording.to_lowercase();
    if wording.trim().is_empty() {
        return Ok(());
    }
    // A broken database is no reason to leave it in the logs.
    let logs = drop_lines(&|line| {
        line.to_lowercase().contains(&wording) || as_it_was(line).to_lowercase().contains(&wording)
    });
    Journal::default()
        .scrub(std::slice::from_ref(&wording), &[])
        .map_err(std::io::Error::other)?;
    logs
}

/// A chat that goes: what was said in it, and when.
#[derive(Debug, Clone, Default)]
pub struct Went {
    pub said: Vec<String>,
    /// From each thing said until its answer, in milliseconds.
    pub when: Vec<(i64, i64)>,
}

impl Went {
    pub fn was_then(&self, at_ms: i64) -> bool {
        self.when
            .iter()
            .any(|(from, to)| (*from..=*to).contains(&at_ms))
    }

    /// For a time that is only known by its second.
    pub fn was_that_second(&self, at: i64) -> bool {
        self.when
            .iter()
            .any(|(from, to)| (from.div_euclid(1000)..=to.div_euclid(1000)).contains(&at))
    }
}

/// When a line of a log was written, in seconds. Each log has one way of
/// saying it.
fn written_at(line: &str) -> Option<i64> {
    if let Ok(serde_json::Value::Object(all)) = serde_json::from_str(line) {
        let ms = all
            .get("time_utc_ms")
            .or_else(|| all.get("timestamp_utc_ms"))?;
        return ms.as_i64().map(|ms| ms.div_euclid(1000));
    }
    let stamp = line.strip_prefix('[')?.split(']').next()?;
    let time = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S").ok()?;
    let time = time.and_local_timezone(chrono::Local).earliest()?;
    Some(time.timestamp())
}

/// The texts in a line as they were before they were written: JSON puts signs
/// in front of quotes, tabs and ends of lines.
fn as_it_was(line: &str) -> String {
    fn texts(value: &serde_json::Value, into: &mut String) {
        match value {
            serde_json::Value::String(text) => {
                into.push_str(text);
                into.push('\n');
            }
            serde_json::Value::Array(all) => all.iter().for_each(|one| texts(one, into)),
            serde_json::Value::Object(all) => all.values().for_each(|one| texts(one, into)),
            _ => {}
        }
    }
    match serde_json::from_str::<serde_json::Value>(line) {
        Ok(value) if line.starts_with('{') => {
            let mut all = String::new();
            texts(&value, &mut all);
            all
        }
        _ => line
            .replace("\\n", "\n")
            .replace("\\t", "\t")
            .replace("\\\"", "\""),
    }
}

/// Remove everything from the records that was said in a chat, and what was
/// written down while it was said and answered.
///
/// Logs cut long texts short and put quotes in another form, so a line goes
/// when it holds the beginning of what was said. A word as short as "yes" is
/// only taken where it is all that was said, or by its time.
pub fn scrub_said(went: &Went) -> std::io::Result<()> {
    let said = &went.said;
    const LONG_ENOUGH: usize = 12;
    // A command that was typed there ran word for word.
    let commands: Vec<String> = said
        .iter()
        .flat_map(|text| text.trim().trim_start_matches("$ ").lines())
        .map(|line| line.trim().to_string())
        .collect();
    let timeline = Journal::default();
    timeline
        .scrub(&[], &commands)
        .and_then(|()| timeline.scrub_times(&went.when))
        .map_err(std::io::Error::other)?;
    let mut parts: Vec<String> = Vec::new();
    for text in said {
        let text = text.trim().trim_start_matches("$ ").to_lowercase();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if line.chars().count() < LONG_ENOUGH {
                parts.push(format!("cmd=\"{line}\""));
                parts.push(format!("text=\"{line}\""));
                continue;
            }
            let start: String = line.chars().take(80).collect();
            parts.push(start.replace('"', "'"));
            parts.push(start.replace('"', " "));
            parts.push(start.replace('"', "\\\""));
            parts.push(start);
        }
    }
    parts.sort();
    parts.dedup();
    if parts.is_empty() && went.when.is_empty() {
        return Ok(());
    }
    // A record of several lines has its time in the first one.
    let with_the_one_before = std::cell::Cell::new(false);
    drop_lines(&|line| {
        let (low, was) = (line.to_lowercase(), as_it_was(line).to_lowercase());
        let by_words = parts
            .iter()
            .any(|part| low.contains(part) || was.contains(part));
        match written_at(line) {
            Some(at) => with_the_one_before.set(by_words || went.was_that_second(at)),
            None if line.starts_with(['[', '{']) => with_the_one_before.set(by_words),
            None => {}
        }
        with_the_one_before.get() || by_words
    })
}

/// Take lines out of every log.
fn drop_lines(goes: &dyn Fn(&str) -> bool) -> std::io::Result<()> {
    let mut folders = vec![at("logs"), at("history")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // Whole lines go, so that a JSON record is never left half cut.
            let kept: String = text
                .split_inclusive('\n')
                .filter(|line| !goes(line.trim_end()))
                .collect();
            if kept.len() < text.len() {
                std::fs::write(&path, kept)?;
            }
        }
    }
    Ok(())
}

pub(super) fn size(path: &Path) -> u64 {
    if !path.is_dir() {
        return std::fs::metadata(path).map_or(0, |m| m.len());
    }
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| size(&entry.path()))
        .sum()
}
