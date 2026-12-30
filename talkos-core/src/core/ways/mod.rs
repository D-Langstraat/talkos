//! What this person's words stand for.
//!
//! Nobody is told how to talk to this computer. It learns how they do: what
//! they said, what it turned out to mean, and how that came out. One row here
//! is one phrase of theirs. The very same words are found by an index, so a
//! phrase from years ago takes as long as one from yesterday. A word that only
//! they use leads to every phrase that it was in. Only the very same words may
//! stand for a deed.
//!
//! A deed is kept by what it is about, an app by its name and a folder as it
//! is seen from home, and never by a number or a place that only this computer
//! has. So it means the same on the next one.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) mod start;
pub(crate) use start::list;

/// The tables as they are here. A step for every number, in `move_on`.
const FORMAT: i64 = 2;
/// How a deed is written down. An order is only good for as long as it is
/// still an order here, and that is checked when it is used.
const DEED: i64 = 1;

/// What came out of the list of phrases that everybody starts with, see
/// `start.rs`.
const OF_THE_START: &str = "
    CREATE TABLE IF NOT EXISTS learned_start (
        tidy TEXT PRIMARY KEY,
        meant TEXT NOT NULL
    ) WITHOUT ROWID;
";

const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS learned_ways (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        said TEXT NOT NULL,
        tidy TEXT NOT NULL,
        meant TEXT NOT NULL,
        about TEXT NOT NULL DEFAULT '[]',
        deed INTEGER NOT NULL,
        works INTEGER NOT NULL,
        how TEXT NOT NULL,
        only_here INTEGER NOT NULL DEFAULT 0,
        chat INTEGER,
        since_ms INTEGER NOT NULL,
        used INTEGER NOT NULL DEFAULT 0,
        last_ms INTEGER NOT NULL
    );
    CREATE UNIQUE INDEX IF NOT EXISTS learned_ways_one ON learned_ways (tidy) WHERE works = 1;
    CREATE UNIQUE INDEX IF NOT EXISTS learned_ways_not ON learned_ways (tidy, meant) WHERE works = 0;
    CREATE INDEX IF NOT EXISTS learned_ways_last ON learned_ways (last_ms);
    CREATE INDEX IF NOT EXISTS learned_ways_chat ON learned_ways (chat);
    CREATE TABLE IF NOT EXISTS learned_words (
        word TEXT NOT NULL,
        way INTEGER NOT NULL REFERENCES learned_ways(id) ON DELETE CASCADE,
        PRIMARY KEY (word, way)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS learned_words_way ON learned_words (way);
    CREATE TABLE IF NOT EXISTS learned_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        way INTEGER NOT NULL REFERENCES learned_ways(id) ON DELETE CASCADE,
        at_ms INTEGER NOT NULL,
        what TEXT NOT NULL,
        meant TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS learned_history_way ON learned_history (way, at_ms);
";

/// Nothing is written here any more. An older version that somebody goes back
/// to still looks for these, so they stay, and go empty with the rest.
const OF_OLDER_ONES: &str = "
    CREATE TABLE IF NOT EXISTS learned_near (
        way INTEGER PRIMARY KEY REFERENCES learned_ways(id) ON DELETE CASCADE,
        level INTEGER NOT NULL,
        vector BLOB NOT NULL,
        links BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS learned_near_top ON learned_near (level) WHERE level > 0;
    CREATE TABLE IF NOT EXISTS learned_questions (
        kind TEXT PRIMARY KEY,
        in_a_row INTEGER NOT NULL,
        yes INTEGER NOT NULL,
        wrong INTEGER NOT NULL,
        last_ms INTEGER NOT NULL
    ) WITHOUT ROWID;
";

/// How it became known what the words mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// It was done, and nobody objected.
    Done,
    /// He asked, and they said yes.
    Yes,
    /// They put it right.
    Corrected,
    /// They said it themselves: "when I say music, open the player".
    Told,
    /// He asked, and they said no.
    No,
    /// It was done, and they took it back.
    Undone,
    /// He asked, and they went on with something else.
    PassedOver,
    /// Nobody said it. It is what everybody starts with.
    Start,
}

impl How {
    pub fn key(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Yes => "yes",
            Self::Corrected => "corrected",
            Self::Told => "told",
            Self::No => "no",
            Self::Undone => "undone",
            Self::PassedOver => "passed over",
            Self::Start => "start",
        }
    }

    fn of(key: &str) -> Self {
        [
            Self::Yes,
            Self::Corrected,
            Self::Told,
            Self::No,
            Self::Undone,
            Self::PassedOver,
            Self::Start,
        ]
        .into_iter()
        .find(|how| how.key() == key)
        .unwrap_or(Self::Done)
    }
}

/// A thing that a deed is about, by what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    /// "app", "folder", "file", "site" or "screen".
    pub kind: String,
    pub name: String,
}

/// One phrase, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub id: i64,
    pub said: String,
    pub meant: String,
    /// Or else it is what they did not mean by it.
    pub works: bool,
    pub how: How,
    /// It is about this computer alone, like a second screen.
    pub only_here: bool,
    pub since_ms: i64,
    pub used: i64,
    pub last_ms: i64,
}

/// Something that happened to a phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub at_ms: i64,
    pub how: How,
    pub meant: String,
}

/// What is about to be learned.
#[derive(Debug, Clone, Default)]
pub struct New<'a> {
    pub said: &'a str,
    pub meant: &'a str,
    pub words: Vec<String>,
    pub about: Vec<Thing>,
    pub only_here: bool,
    pub chat: Option<i64>,
}

/// The same for "Open Firefox!" and "open firefox".
pub fn tidy(said: &str) -> String {
    let low = said.to_lowercase().replace('\u{2019}', "'");
    let kept = |c: &char| !matches!(c, '.' | '!' | '?' | ',' | '"');
    let words: String = low.chars().filter(kept).collect();
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const COLUMNS: &str = "id, said, meant, works, how, only_here, since_ms, used, last_ms";

fn way(row: &rusqlite::Row) -> rusqlite::Result<Way> {
    Ok(Way {
        id: row.get(0)?,
        said: row.get(1)?,
        meant: row.get(2)?,
        works: row.get(3)?,
        how: How::of(row.get_ref(4)?.as_str()?),
        only_here: row.get(5)?,
        since_ms: row.get(6)?,
        used: row.get(7)?,
        last_ms: row.get(8)?,
    })
}

/// Where the phrases are. It opens the file for each thing it does, so that
/// a database that was put back or cleared is never written over from here.
#[derive(Debug, Clone)]
pub struct Ways {
    file: PathBuf,
}

impl Ways {
    pub fn at(file: &Path) -> Result<Self, String> {
        let ways = Self { file: file.into() };
        let begin = |mut db: Connection| {
            move_on(&db)?;
            start::fill(&mut db)
        };
        ways.open().and_then(begin).map_err(text)?;
        Ok(ways)
    }

    fn open(&self) -> rusqlite::Result<Connection> {
        let db = Connection::open(&self.file)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        // What is forgotten is overwritten, and takes along what hangs on it.
        db.pragma_update(None, "secure_delete", true)?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(db)
    }

    /// What these very words stand for.
    pub fn exactly(&self, said: &str) -> Option<Way> {
        let mut db = self.open().ok()?;
        // Somebody cleared it all from outside, and this goes on.
        let begun = "SELECT EXISTS (SELECT 1 FROM learned_start)";
        if matches!(db.query_row(begun, [], |row| row.get(0)), Ok(false)) {
            start::fill(&mut db).ok()?;
        }
        let ask = format!("SELECT {COLUMNS} FROM learned_ways WHERE tidy = ?1 AND works = 1");
        db.query_row(&ask, [tidy(said)], way).optional().ok()?
    }

    /// Whether they said that these words don't mean that.
    pub fn is_wrong(&self, said: &str, meant: &str) -> bool {
        let ask = "SELECT 1 FROM learned_ways WHERE tidy = ?1 AND meant = ?2 AND works = 0";
        let there = self.open().and_then(|db| {
            db.query_row(ask, params![tidy(said), meant], |_| Ok(()))
                .optional()
        });
        matches!(there, Ok(Some(())))
    }

    /// It was used again.
    pub fn used(&self, id: i64) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp_millis();
        let count = "UPDATE learned_ways SET used = used + 1, last_ms = ?2 WHERE id = ?1";
        let done = self
            .open()
            .and_then(|db| db.execute(count, params![id, now]));
        done.map(|_| ()).map_err(text)
    }

    /// Keep what words of theirs mean, or with `works` off what they don't.
    /// What was known of them before gives way, and stays in their history.
    /// The meaning that it had is given back.
    pub fn learn(&self, new: &New, how: How, works: bool) -> Result<Option<String>, String> {
        let mut db = self.open().map_err(text)?;
        let all = db.transaction().map_err(text)?;
        let now = chrono::Utc::now().timestamp_millis();
        let before = put(&all, new, how, works, now).map_err(text)?;
        all.commit().map_err(text)?;
        Ok(before)
    }

    /// Phrases with one of these words in them, those that share the most
    /// first, and of those the newest.
    pub fn with_words(&self, words: &[String], most: usize) -> Vec<Way> {
        /// A word like "music" may be in thousands. The newest will do.
        const OF_EACH: i64 = 200;
        let find = || -> rusqlite::Result<Vec<Way>> {
            let db = self.open()?;
            let mut share: HashMap<i64, usize> = HashMap::new();
            let mut ask = db.prepare(
                "SELECT way FROM learned_words WHERE word = ?1 ORDER BY way DESC LIMIT ?2",
            )?;
            for word in words {
                for id in ask.query_map(params![word, OF_EACH], |row| row.get(0))? {
                    *share.entry(id?).or_default() += 1;
                }
            }
            let mut ids: Vec<(usize, i64)> = share.into_iter().map(|(id, n)| (n, id)).collect();
            ids.sort_unstable_by(|a, b| b.cmp(a));
            ids.truncate(most);
            let mut ask =
                db.prepare(&format!("SELECT {COLUMNS} FROM learned_ways WHERE id = ?1"))?;
            ids.iter().map(|(_, id)| ask.query_row([id], way)).collect()
        };
        find().unwrap_or_default()
    }

    /// All that is theirs, the one that was used last first. `like` picks those
    /// with these letters in them.
    pub fn all(&self, like: &str, from: usize, most: usize) -> Vec<Way> {
        let find = || -> rusqlite::Result<Vec<Way>> {
            let db = self.open()?;
            let mut ask = db.prepare(&format!(
                "SELECT {COLUMNS} FROM learned_ways
                 WHERE {} AND (?1 = '' OR instr(tidy, ?1) > 0 OR instr(lower(meant), ?1) > 0)
                 ORDER BY last_ms DESC, id DESC LIMIT ?2 OFFSET ?3",
                start::NOT_THEIRS
            ))?;
            let found = ask.query_map(params![tidy(like), most as i64, from as i64], way)?;
            found.collect()
        };
        find().unwrap_or_default()
    }

    /// Those that everybody starts with, as they are now, in the order of the
    /// list.
    pub fn all_from_the_start(&self) -> Vec<Way> {
        let find = || -> rusqlite::Result<Vec<Way>> {
            let ask = format!("SELECT {COLUMNS} FROM learned_ways WHERE how = 'start' ORDER BY id");
            let db = self.open()?;
            let mut ask = db.prepare(&ask)?;
            let found = ask.query_map([], way)?;
            found.collect()
        };
        find().unwrap_or_default()
    }

    /// How many are theirs.
    pub fn count(&self) -> usize {
        let count = &format!(
            "SELECT count(*) FROM learned_ways WHERE {}",
            start::NOT_THEIRS
        );
        let count = self
            .open()
            .and_then(|db| db.query_row(count, [], |r| r.get::<_, i64>(0)));
        count.map_or(0, |count| count as usize)
    }

    /// Why he thinks so: everything that ever changed this one.
    pub fn history(&self, id: i64) -> Vec<Event> {
        let find = || -> rusqlite::Result<Vec<Event>> {
            let db = self.open()?;
            let mut ask = db.prepare(
                "SELECT at_ms, what, meant FROM learned_history WHERE way = ?1 ORDER BY at_ms, id",
            )?;
            let found = ask.query_map([id], |row| {
                Ok(Event {
                    at_ms: row.get(0)?,
                    how: How::of(row.get_ref(1)?.as_str()?),
                    meant: row.get(2)?,
                })
            })?;
            found.collect()
        };
        find().unwrap_or_default()
    }

    /// Forget these, with their words and their history.
    pub fn forget(&self, ids: &[i64]) -> Result<(), String> {
        let forget = || -> rusqlite::Result<()> {
            let mut db = self.open()?;
            let all = db.transaction()?;
            for id in ids {
                all.execute("DELETE FROM learned_ways WHERE id = ?1", [id])?;
            }
            all.commit()
        };
        forget().map_err(text)
    }

    pub fn forget_all(&self) -> Result<usize, String> {
        let forget = || -> rusqlite::Result<usize> {
            let mut db = self.open()?;
            let all = db.transaction()?;
            for table in [
                "learned_history",
                "learned_words",
                "learned_near",
                "learned_questions",
                "learned_start",
            ] {
                all.execute(&format!("DELETE FROM {table}"), [])?;
            }
            let theirs = format!("DELETE FROM learned_ways WHERE {}", start::NOT_THEIRS);
            let gone = all.execute(&theirs, [])?;
            all.execute("DELETE FROM learned_ways", [])?;
            all.commit()?;
            // As on the first day, and then there was a list too.
            start::fill(&mut db)?;
            Ok(gone)
        };
        forget().map_err(text)
    }

    /// What was learned in these chats.
    pub fn from_chats(&self, chats: &[i64]) -> Vec<Way> {
        let find = || -> rusqlite::Result<Vec<Way>> {
            let db = self.open()?;
            let mut ask = db.prepare(&format!(
                "SELECT {COLUMNS} FROM learned_ways WHERE chat = ?1 ORDER BY id"
            ))?;
            let mut all = Vec::new();
            for chat in chats {
                for one in ask.query_map([chat], way)? {
                    all.push(one?);
                }
            }
            Ok(all)
        };
        find().unwrap_or_default()
    }
}

/// Bring the tables to the newest format, one step after the other.
fn move_on(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS learned_format (
             one INTEGER PRIMARY KEY CHECK (one = 1),
             format INTEGER NOT NULL,
             model TEXT
         );
         INSERT OR IGNORE INTO learned_format (one, format) VALUES (1, 0);",
    )?;
    let format: i64 = db.query_row("SELECT format FROM learned_format", [], |r| r.get(0))?;
    if format < 1 {
        db.execute_batch(&["BEGIN;", TABLES, OF_OLDER_ONES, "COMMIT;"].concat())?;
    }
    if format < 2 {
        db.execute_batch(OF_THE_START)?;
    }
    if format < FORMAT {
        db.execute("UPDATE learned_format SET format = ?1", [FORMAT])?;
    }
    Ok(())
}

fn put(
    db: &Connection,
    new: &New,
    how: How,
    works: bool,
    now: i64,
) -> rusqlite::Result<Option<String>> {
    let tidy = tidy(new.said);
    let about = serde_json::to_string(&new.about).unwrap_or_else(|_| "[]".into());
    let there: Option<(i64, String)> = db
        .prepare_cached(
            "SELECT id, meant FROM learned_ways
             WHERE tidy = ?1 AND works = ?2 AND (works = 1 OR meant = ?3)",
        )?
        .query_row(params![tidy, works, new.meant], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    // What was wrong before is right now, and the other way around.
    if works {
        db.prepare_cached("DELETE FROM learned_ways WHERE tidy = ?1 AND meant = ?2 AND works = 0")?
            .execute(params![tidy, new.meant])?;
    } else {
        db.prepare_cached("DELETE FROM learned_ways WHERE tidy = ?1 AND meant = ?2 AND works = 1")?
            .execute(params![tidy, new.meant])?;
    }
    let (id, before) = match there {
        Some((id, meant)) => {
            db.prepare_cached(
                "UPDATE learned_ways SET said = ?2, meant = ?3, about = ?4, deed = ?5, how = ?6,
                     only_here = ?7, last_ms = ?8 WHERE id = ?1",
            )?
            .execute(params![
                id,
                new.said,
                new.meant,
                about,
                DEED,
                how.key(),
                new.only_here,
                now
            ])?;
            (id, (meant != new.meant).then_some(meant))
        }
        None => {
            db.prepare_cached(
                "INSERT INTO learned_ways
                     (said, tidy, meant, about, deed, works, how, only_here, chat, since_ms, last_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            )?
            .execute(params![
                new.said,
                tidy,
                new.meant,
                about,
                DEED,
                works,
                how.key(),
                new.only_here,
                new.chat,
                now
            ])?;
            let id = db.last_insert_rowid();
            let mut add = db.prepare_cached(
                "INSERT OR IGNORE INTO learned_words (word, way) VALUES (?1, ?2)",
            )?;
            for word in &new.words {
                add.execute(params![word, id])?;
            }
            (id, None)
        }
    };
    db.prepare_cached(
        "INSERT INTO learned_history (way, at_ms, what, meant) VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![id, now, how.key(), new.meant])?;
    Ok(before)
}

#[cfg(test)]
mod tests;
