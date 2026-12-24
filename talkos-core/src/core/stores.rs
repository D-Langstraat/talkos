//! Every place TalkOS keeps something about the person using it.
//!
//! People control their own data. So whatever is stored has to be on this
//! list: the user can ask to see it, and `clear` removes it. Nothing else in
//! TalkOS may build a path in the data folder; a test holds the code to that.

use std::path::{Path, PathBuf};

use super::exec::journal::Journal;
use super::paths;

/// What a store is about, for clearing one kind of thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// What was said, and what Paco knows from it.
    Chats,
    /// Copies of text made to search quickly.
    Search,
    /// What happened: commands, errors, what went to the cloud.
    Records,
    /// The user's key for a service in the cloud.
    Keys,
    /// Changes TalkOS made to itself.
    Changes,
    /// Needed to put the desktop back when TalkOS is removed. Stays.
    Undo,
}

pub struct Store {
    /// The file or folder in the data folder.
    pub name: &'static str,
    /// What is in it, said to the user.
    pub holds: &'static str,
    pub part: Part,
}

pub const STORES: &[Store] = &[
    Store {
        name: "memory.db",
        holds: "our chats, what you've told me, and the commands that ran",
        part: Part::Chats,
    },
    Store {
        name: "semantic_index",
        holds: "the index I search chats, logs and code with",
        part: Part::Search,
    },
    Store {
        name: "files.db",
        holds: "the text of files in folders you let me read",
        part: Part::Search,
    },
    Store {
        name: "logs",
        holds: "errors, and every word that went to the cloud",
        part: Part::Records,
    },
    Store {
        name: "history",
        holds: "what you typed in the old shell",
        part: Part::Records,
    },
    Store {
        name: "self",
        holds: "changes I made to my own code",
        part: Part::Changes,
    },
    Store {
        name: "setups.json",
        holds: "apps and files you open together, like for work",
        part: Part::Chats,
    },
    Store {
        name: "media.json",
        holds: "where your music and films are, which episode you saw last, and which title has \
                which number",
        part: Part::Chats,
    },
    Store {
        name: "schedules.json",
        holds: "what to do at a set time, and your reminders",
        part: Part::Chats,
    },
    Store {
        name: "leaving.json",
        holds: "which chat you just deleted, for the seconds you can undo it",
        part: Part::Chats,
    },
    Store {
        name: "running.json",
        holds: "the command that runs right now, until it ends",
        part: Part::Records,
    },
    Store {
        name: "always.json",
        holds: "commands you told me to stop asking about",
        part: Part::Records,
    },
    Store {
        name: "cloud.key",
        holds: "your key for the cloud voice and the cloud model",
        part: Part::Keys,
    },
    Store {
        name: "undo.json",
        holds: "what I changed for you, and how to put it back",
        part: Part::Changes,
    },
    Store {
        name: "copies",
        holds: "files as they were just before I changed or deleted them, for 30 days",
        part: Part::Changes,
    },
    Store {
        name: "desktop-before.json",
        holds: "how your desktop looked before me, to put it back",
        part: Part::Undo,
    },
];

/// SQLite keeps recent writes in files next to the database.
const BESIDE: [&str; 3] = ["-wal", "-shm", "-journal"];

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
    super::keys::remove()
}

fn remove(path: &Path) -> Result<(), String> {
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
            format!("{}: {} ({size})", store.name, store.holds)
        })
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
    let logs = drop_lines(&|line| line.contains(&wording));
    Journal::default()
        .scrub(std::slice::from_ref(&wording), &[])
        .map_err(std::io::Error::other)?;
    logs
}

/// Remove everything from the records that was said in a chat.
///
/// Logs cut long texts short and put quotes in another form, so a line goes
/// when it holds the beginning of what was said. A word as short as "yes" is
/// only taken where it is all that was said.
pub fn scrub_said(said: &[String]) -> std::io::Result<()> {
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
    if parts.is_empty() {
        return Ok(());
    }
    drop_lines(&|line| parts.iter().any(|part| line.contains(part)))
}

/// Take lines out of every log. They are compared in lower case.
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
                .filter(|line| !goes(&line.to_lowercase()))
                .collect();
            if kept.len() < text.len() {
                std::fs::write(&path, kept)?;
            }
        }
    }
    Ok(())
}

fn size(path: &Path) -> u64 {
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
