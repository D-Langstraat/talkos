// ============================================================================
// File: talkos-core/src/core/frustrations.rs
// Module: Frustrations (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps a list of what went wrong between the user and Paco.
//
//   - One row is one time that he did something other than they wanted: what
//     they asked, what he made of it and on what grounds, how they said that
//     it was wrong, and what it should have been once that is known.
//   - It is about what he did. How somebody felt is not guessed. Why it
//     bothered them is only here when they said so, in their words.
//   - Privacy: it lies in the memory database, so it stays on this computer.
//     It goes with the chat that it came from.
//   - What he learned from it is kept elsewhere (`ways`). Deleting this list
//     takes none of that away.
//   - Used by: `assistant/frustrated.rs`, which decides what counts, and the
//     page that shows the list.
// ============================================================================

use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

// The table and its indexes. "IF NOT EXISTS" makes it safe to run this at each
// start.
const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS frustrations (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at_ms INTEGER NOT NULL,
        chat INTEGER,
        asked TEXT NOT NULL,
        did TEXT NOT NULL,
        took_for TEXT NOT NULL,
        grounds TEXT NOT NULL,
        sign TEXT NOT NULL,
        said TEXT NOT NULL,
        why TEXT NOT NULL DEFAULT '',
        should TEXT NOT NULL DEFAULT '',
        state TEXT NOT NULL,
        times INTEGER NOT NULL DEFAULT 1
    );
    CREATE INDEX IF NOT EXISTS frustrations_when ON frustrations (at_ms);
    CREATE INDEX IF NOT EXISTS frustrations_chat ON frustrations (chat);
    CREATE INDEX IF NOT EXISTS frustrations_took ON frustrations (took_for);
";

/// How it showed. Only what is plain: a loud word may be about a football game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// "No, not that", "that's not what I asked", or the button for it.
    ToldHim,
    /// The same wish again in other words, because nothing came of it.
    SaidAgain,
    /// Taken back right after he did it.
    TakenBack,
    /// Stopped while he was at it.
    Stopped,
}

/// What became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    /// He knows now what it should have been.
    Learned,
    /// They let it go, or it was settled another way.
    Settled,
}

// The words that stand in the database for each sign and state. They must not
// change, or old rows could not be read right.
const SIGNS: &[(Sign, &str)] = &[
    (Sign::ToldHim, "told him"),
    (Sign::SaidAgain, "said again"),
    (Sign::TakenBack, "taken back"),
    (Sign::Stopped, "stopped"),
];
const STATES: &[(State, &str)] = &[
    (State::Open, "open"),
    (State::Learned, "learned"),
    (State::Settled, "settled"),
];

/// Returns the word for a sign or a state, as it is written in the database.
fn name_of<T: PartialEq>(all: &[(T, &'static str)], one: &T) -> &'static str {
    all.iter()
        .find(|(own, _)| own == one)
        .map_or("", |own| own.1)
}

/// Returns the sign or state for a word from the database. A word that is not
/// known gives the first one in the list.
fn called<T: Copy>(all: &[(T, &'static str)], name: &str) -> T {
    all.iter().find(|own| own.1 == name).unwrap_or(&all[0]).0
}

/// What is known when it happens.
#[derive(Debug, Clone, Default)]
pub struct Happened<'a> {
    pub chat: Option<i64>,
    /// What they asked, in their words.
    pub asked: &'a str,
    /// What he answered or did.
    pub did: &'a str,
    /// The order that he took it for, when there was one.
    pub took_for: &'a str,
    /// Why he did it or asked, as it was noted then.
    pub grounds: &'a str,
    /// What they said to it.
    pub said: &'a str,
}

/// One row of the list. The fields mean the same as in `Happened`; `why` and
/// `should` are empty until they are known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frustration {
    pub id: i64,
    pub at_ms: i64,
    pub chat: Option<i64>,
    pub asked: String,
    pub did: String,
    pub took_for: String,
    pub grounds: String,
    pub sign: Sign,
    pub said: String,
    pub why: String,
    pub should: String,
    pub state: State,
    /// How often the same mistake was made. More than once is a mistake in
    /// the program.
    pub times: u32,
}

// The order here is the order in which `row` reads them.
const COLUMNS: &str = "id, at_ms, chat, asked, did, took_for, grounds, sign, said, why, should, \
                       state, times";

/// Turns a row from the database into a `Frustration`.
fn row(row: &rusqlite::Row) -> rusqlite::Result<Frustration> {
    Ok(Frustration {
        id: row.get(0)?,
        at_ms: row.get(1)?,
        chat: row.get(2)?,
        asked: row.get(3)?,
        did: row.get(4)?,
        took_for: row.get(5)?,
        grounds: row.get(6)?,
        sign: called(SIGNS, row.get_ref(7)?.as_str()?),
        said: row.get(8)?,
        why: row.get(9)?,
        should: row.get(10)?,
        state: called(STATES, row.get_ref(11)?.as_str()?),
        times: row.get(12)?,
    })
}

/// The list. It opens the file for each thing it does, like the phrases.
#[derive(Debug, Clone)]
pub struct Frustrations {
    file: PathBuf,
}

type Done<T> = Result<T, String>;

/// Turns a database error into text, which is what the callers get.
fn text(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Returns the words without capitals, signs at their ends and extra spaces, so
/// that the same wish is recognized when it is typed a little differently.
fn tidy(said: &str) -> String {
    let low = said.to_lowercase().replace('\u{2019}', "'");
    let words = low
        .split_whitespace()
        .map(|w| w.trim_matches(['.', ',', '!', '?']));
    words.collect::<Vec<_>>().join(" ")
}

// ============================================================================
// Public API
// ============================================================================

impl Frustrations {
    /// Without its table nothing is written down, and nothing else suffers.
    ///
    /// `file` is the path of the memory database. If the table can not be made,
    /// that is only written to the error output.
    pub fn at(file: &Path) -> Self {
        let all = Self { file: file.into() };
        if let Err(e) = all.open().and_then(|db| db.execute_batch(TABLE)) {
            eprintln!("what went wrong can't be kept: {e}");
        }
        all
    }

    /// Opens the database for one piece of work.
    fn open(&self) -> rusqlite::Result<Connection> {
        let db = Connection::open(&self.file)?;
        // Other parts of TalkOS use the same file. This waits up to five
        // seconds for them, and "secure_delete" overwrites what is deleted, so
        // no words stay behind in the file.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "secure_delete", true)?;
        Ok(db)
    }

    /// Write one down. The same mistake with the same words is counted, not
    /// listed twice, and it is open again.
    ///
    /// Returns the id of the row. `what` is what is known about it, and `sign`
    /// is how it showed.
    pub fn note(&self, what: &Happened, sign: Sign) -> Done<i64> {
        let now = chrono::Utc::now().timestamp_millis();
        let note = || -> rusqlite::Result<i64> {
            let mut db = self.open()?;
            // Looking for the same mistake and writing it down are one
            // transaction, so that nothing can come between them.
            let all = db.transaction()?;
            let same = {
                let mut ask = all.prepare(
                    "SELECT id, asked FROM frustrations WHERE took_for = ?1 ORDER BY id DESC",
                )?;
                let rows = ask.query_map([what.took_for], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                let rows: Vec<(i64, String)> = rows.collect::<Result<_, _>>()?;
                let asked = tidy(what.asked);
                rows.into_iter().find(|(_, own)| tidy(own) == asked)
            };
            let id = match same {
                Some((id, _)) => {
                    all.execute(
                        "UPDATE frustrations SET at_ms = ?2, chat = ?3, did = ?4, grounds = ?5,
                             sign = ?6, said = ?7, state = 'open', times = times + 1
                         WHERE id = ?1",
                        params![
                            id,
                            now,
                            what.chat,
                            what.did,
                            what.grounds,
                            name_of(SIGNS, &sign),
                            what.said
                        ],
                    )?;
                    id
                }
                None => {
                    all.execute(
                        "INSERT INTO frustrations
                             (at_ms, chat, asked, did, took_for, grounds, sign, said, state)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'open')",
                        params![
                            now,
                            what.chat,
                            what.asked,
                            what.did,
                            what.took_for,
                            what.grounds,
                            name_of(SIGNS, &sign),
                            what.said
                        ],
                    )?;
                    all.last_insert_rowid()
                }
            };
            all.commit()?;
            Ok(id)
        };
        note().map_err(text)
    }

    /// Closes one: with what it should have been, or with `None` when it is over
    /// without that. `id` is the row.
    pub fn ends(&self, id: i64, should: Option<&str>) -> Done<()> {
        let state = match should {
            Some(_) => State::Learned,
            None => State::Settled,
        };
        // "coalesce" takes the first value that is there. Without a new one,
        // the old text stays.
        let set = "UPDATE frustrations SET state = ?2, should = coalesce(?3, should) WHERE id = ?1";
        let done = self
            .open()
            .and_then(|db| db.execute(set, params![id, name_of(STATES, &state), should]));
        done.map(|_| ()).map_err(text)
    }

    /// Why it bothered them, in their words.
    ///
    /// `id` is the row, and an older reason is replaced.
    pub fn because(&self, id: i64, why: &str) -> Done<()> {
        let set = "UPDATE frustrations SET why = ?2 WHERE id = ?1";
        let done = self.open().and_then(|db| db.execute(set, params![id, why]));
        done.map(|_| ()).map_err(text)
    }

    /// Returns the row with this id, or `None` if it is gone or can not be
    /// read.
    pub fn one(&self, id: i64) -> Option<Frustration> {
        let ask = format!("SELECT {COLUMNS} FROM frustrations WHERE id = ?1");
        let db = self.open().ok()?;
        db.query_row(&ask, [id], row).optional().ok()?
    }

    /// The newest first.
    ///
    /// `from` is how many to skip and `most` how many to return. The list is
    /// empty if it can not be read.
    pub fn all(&self, from: usize, most: usize) -> Vec<Frustration> {
        let find = || -> rusqlite::Result<Vec<Frustration>> {
            let db = self.open()?;
            let mut ask = db.prepare(&format!(
                "SELECT {COLUMNS} FROM frustrations ORDER BY at_ms DESC, id DESC
                 LIMIT ?1 OFFSET ?2"
            ))?;
            let found = ask.query_map([most as i64, from as i64], row)?;
            found.collect()
        };
        find().unwrap_or_default()
    }

    /// Returns how many rows there are, and 0 if they can not be counted.
    pub fn count(&self) -> usize {
        let count = self.open().and_then(|db| {
            db.query_row("SELECT count(*) FROM frustrations", [], |r| {
                r.get::<_, i64>(0)
            })
        });
        count.map_or(0, |count| count as usize)
    }

    /// Deletes one row by its id. It is no error if it is already gone.
    pub fn forget(&self, id: i64) -> Done<()> {
        let gone = self
            .open()
            .and_then(|db| db.execute("DELETE FROM frustrations WHERE id = ?1", [id]));
        gone.map(|_| ()).map_err(text)
    }

    /// A chat was deleted, and what they said in it goes too.
    ///
    /// Returns how many rows were deleted.
    pub fn forget_chat(&self, chat: i64) -> Done<usize> {
        let gone = self
            .open()
            .and_then(|db| db.execute("DELETE FROM frustrations WHERE chat = ?1", [chat]));
        gone.map_err(text)
    }

    /// Deletes the whole list and returns how many rows that were.
    pub fn forget_all(&self) -> Done<usize> {
        let gone = self
            .open()
            .and_then(|db| db.execute("DELETE FROM frustrations", []));
        gone.map_err(text)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns an empty list in a new folder. The folder is deleted when the
    /// first value is dropped, so the test has to hold on to it.
    fn list() -> (tempfile::TempDir, Frustrations) {
        let dir = tempfile::tempdir().unwrap();
        let list = Frustrations::at(&dir.path().join("memory.db"));
        (dir, list)
    }

    /// Returns one example of something that went wrong.
    fn curtains<'a>() -> Happened<'a> {
        Happened {
            chat: Some(3),
            asked: "Draw the curtains, please",
            did: "Opening Drawing.",
            took_for: "open Drawing",
            grounds: "named",
            said: "no no, not that",
        }
    }

    /// One is noted as open, and then takes the reason and what it should have
    /// been.
    #[test]
    fn one_is_written_down_and_put_right() {
        let (_dir, list) = list();
        let id = list.note(&curtains(), Sign::ToldHim).unwrap();
        let one = list.one(id).unwrap();
        assert_eq!((one.state, one.times), (State::Open, 1));
        assert!(one.why.is_empty(), "nobody said why");
        list.because(id, "I was in a call").unwrap();
        list.ends(id, Some("lock the screen")).unwrap();
        let one = list.one(id).unwrap();
        assert_eq!(one.state, State::Learned);
        assert_eq!(one.should, "lock the screen");
        assert_eq!(one.why, "I was in a call");
    }

    /// Deleting works for a chat and for one row, and the words are really gone
    /// from the file.
    #[test]
    fn they_go_one_by_one_with_their_chat_or_all() {
        let (dir, list) = list();
        for (chat, asked) in [
            (1, "first quokka"),
            (2, "second quokka"),
            (2, "third quokka"),
        ] {
            let what = Happened {
                chat: Some(chat),
                asked,
                took_for: "",
                ..curtains()
            };
            list.note(&what, Sign::SaidAgain).unwrap();
        }
        assert_eq!(list.forget_chat(2).unwrap(), 2);
        let left = list.all(0, 9);
        assert_eq!(left.len(), 1);
        list.forget(left[0].id).unwrap();
        assert_eq!(list.count(), 0);
        let bytes = std::fs::read(dir.path().join("memory.db")).unwrap();
        let words = String::from_utf8_lossy(&bytes);
        assert!(!words.contains("quokka"), "it is still in the file");
    }
}

// END OF FILE
