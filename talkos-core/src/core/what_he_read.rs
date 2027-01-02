// ============================================================================
// File: talkos-core/src/core/what_he_read.rs
// Module: What He Read (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps exactly what a model got to read for each line that somebody typed, so
// that they can look at it behind the button under the answer.
//
//   - One row is one typed line, with every round that the model went through
//     for it. A round is the whole text that it read, cut into sections.
//   - It is never part of the chat, no model reads it, and no search looks in
//     here. `assistant/window.rs` writes it and shows it.
//   - Privacy: it lies in the memory database, so it stays on this computer. It
//     goes with the chat that it belongs to, and with every other chat of which
//     a piece stands in it. A private chat never gets here.
//   - It has a limit (`MemorySettings::window_gb`). When it is reached, the
//     oldest rows go first. The texts are packed, because most of each one is
//     the same as in the one before it.
// ============================================================================

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

// The table. "IF NOT EXISTS" makes it safe to run this at each start. The index
// on `bytes` lets the size of all rows be added up without reading the texts.
const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS what_he_read (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at_ms INTEGER NOT NULL,
        chat INTEGER,
        other_chats TEXT NOT NULL DEFAULT '',
        bytes INTEGER NOT NULL,
        rounds BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS what_he_read_bytes ON what_he_read (bytes);
    CREATE INDEX IF NOT EXISTS what_he_read_chat ON what_he_read (chat);
";

// ============================================================================
// Types
// ============================================================================

/// What a section of the text is. The order here is the order in which they
/// stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The rules that always come first.
    Guardrails,
    /// Who he is and how he sounds.
    Character,
    /// How he answers and what he minds.
    Rules,
    /// The skills that he may call.
    Tools,
    /// The early part of a long chat, told in short by himself.
    Notes,
    /// What was said and read in this chat before.
    Chat,
    /// What older chats bring by themselves. Nothing fills it yet.
    OlderChats,
    /// What goes along with this one line: the time, facts about them, what was
    /// looked up last.
    Extras,
    /// What they typed.
    Line,
    /// What the skills gave back in this line, and what he was told after that.
    Results,
}

/// A part of what was read, word for word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub kind: Kind,
    pub text: String,
    /// About how many pieces of words it has for a model.
    pub tokens: usize,
}

/// One question to a model. A line can take several, one after each skill.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Round {
    /// Which model read it, in words for a person.
    pub who: String,
    /// How many pieces of words the model counted, when it said so.
    pub read: Option<u32>,
    /// How many it can read at once, when that is known.
    pub room: Option<u32>,
    /// One behind the other they are the whole text.
    pub sections: Vec<Section>,
}

impl Round {
    /// All of it, as it was sent.
    pub fn text(&self) -> String {
        let all = self.sections.iter();
        all.map(|section| section.text.as_str()).collect()
    }

    /// How many pieces of words all of it has: what the model counted, or what
    /// the sections come to.
    pub fn tokens(&self) -> usize {
        let counted = self.read.map(|read| read as usize);
        counted.unwrap_or_else(|| self.sections.iter().map(|one| one.tokens).sum())
    }
}

/// The list. It opens the file for each thing it does.
#[derive(Debug, Clone)]
pub struct WhatHeRead {
    file: PathBuf,
}

type Done<T> = Result<T, String>;

// ============================================================================
// Internal Helpers
// ============================================================================

/// Packs the rounds of a line.
fn packed(rounds: &[Round]) -> std::io::Result<Vec<u8>> {
    let mut pack = GzEncoder::new(Vec::new(), Compression::fast());
    pack.write_all(&serde_json::to_vec(rounds)?)?;
    pack.finish()
}

/// Unpacks them again. None when they can't be read.
fn unpacked(bytes: &[u8]) -> Option<Vec<Round>> {
    let mut all = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut all).ok()?;
    serde_json::from_slice(&all).ok()
}

/// Writes numbers of chats so that one of them can be found with LIKE, such as
/// ",12,7,".
fn in_commas(chats: &[i64]) -> String {
    match chats.is_empty() {
        true => String::new(),
        false => {
            let each: Vec<String> = chats.iter().map(i64::to_string).collect();
            format!(",{},", each.join(","))
        }
    }
}

// ============================================================================
// Public API
// ============================================================================

impl WhatHeRead {
    /// Makes the table if it isn't there. Without it nothing is kept, and
    /// nothing else suffers. `file` is the path of the memory database.
    pub fn at(file: &Path) -> Self {
        let all = Self { file: file.into() };
        if let Err(e) = all.open().and_then(|db| db.execute_batch(TABLE)) {
            eprintln!("what he read can't be kept: {e}");
        }
        all
    }

    /// Opens the database for one piece of work.
    fn open(&self) -> rusqlite::Result<Connection> {
        let db = Connection::open(&self.file)?;
        // Other parts of TalkOS use the same file, so this waits for them. What
        // is deleted is written over, so that no words stay behind in the file.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "secure_delete", true)?;
        Ok(db)
    }

    /// Keeps what was read for one line, and lets the oldest go when all of them
    /// together have more than `most_bytes`. The new one always stays.
    ///
    /// `chat` is the chat it belongs to, and `others` are the older chats of
    /// which a piece stands in it. Returns the number of the row.
    pub fn keep(
        &self,
        chat: Option<i64>,
        others: &[i64],
        rounds: &[Round],
        most_bytes: u64,
    ) -> Done<i64> {
        let pack = packed(rounds).map_err(|e| e.to_string())?;
        let now = chrono::Utc::now().timestamp_millis();
        let keep = || -> rusqlite::Result<i64> {
            let mut db = self.open()?;
            let all = db.transaction()?;
            all.execute(
                "INSERT INTO what_he_read (at_ms, chat, other_chats, bytes, rounds)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![now, chat, in_commas(others), pack.len() as i64, pack],
            )?;
            let id = all.last_insert_rowid();
            let size = "SELECT coalesce(sum(bytes), 0) FROM what_he_read";
            let mut bytes: i64 = all.query_row(size, [], |row| row.get(0))?;
            let most = i64::try_from(most_bytes).unwrap_or(i64::MAX);
            while bytes > most {
                let oldest =
                    "SELECT id, bytes FROM what_he_read WHERE id != ?1 ORDER BY id LIMIT 1";
                let found: Option<(i64, i64)> = all
                    .query_row(oldest, [id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?;
                let Some((old, its)) = found else {
                    break;
                };
                all.execute("DELETE FROM what_he_read WHERE id = ?1", [old])?;
                bytes -= its;
            }
            all.commit()?;
            Ok(id)
        };
        keep().map_err(|e| e.to_string())
    }

    /// Returns every round of the line with this number, or None when it is
    /// gone or can't be read.
    pub fn one(&self, id: i64) -> Option<Vec<Round>> {
        let db = self.open().ok()?;
        let ask = "SELECT rounds FROM what_he_read WHERE id = ?1";
        let pack: Option<Vec<u8>> = db.query_row(ask, [id], |row| row.get(0)).optional().ok()?;
        unpacked(&pack?)
    }

    /// Returns how many lines are kept and how many bytes they take.
    pub fn size(&self) -> (usize, u64) {
        let ask = "SELECT count(*), coalesce(sum(bytes), 0) FROM what_he_read";
        let size = self.open().and_then(|db| {
            db.query_row(ask, [], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })
        });
        size.map_or((0, 0), |(count, bytes)| (count as usize, bytes as u64))
    }

    /// A chat was deleted, or something in it. What was read there goes, and so
    /// does every line in which a piece of it stood. Returns how many rows that
    /// were.
    pub fn forget_chat(&self, chat: i64) -> Done<usize> {
        let part = format!("%,{chat},%");
        let gone = self.open().and_then(|db| {
            db.execute(
                "DELETE FROM what_he_read WHERE chat = ?1 OR other_chats LIKE ?2",
                params![chat, part],
            )
        });
        gone.map_err(|e| e.to_string())
    }

    /// Something has to be forgotten wherever it stands. Every line goes in
    /// which these words were read, in any case of letters. Returns how many
    /// rows that were.
    pub fn forget_text(&self, words: &str) -> Done<usize> {
        let words = words.trim().to_lowercase();
        if words.is_empty() {
            return Ok(0);
        }
        let has = |pack: &[u8]| {
            let rounds = unpacked(pack).unwrap_or_default();
            let mut sections = rounds.iter().flat_map(|round| &round.sections);
            sections.any(|one| one.text.to_lowercase().contains(&words))
        };
        let forget = || -> rusqlite::Result<usize> {
            let db = self.open()?;
            let mut ask = db.prepare("SELECT id, rounds FROM what_he_read")?;
            let mut rows = ask.query([])?;
            let mut gone: Vec<i64> = Vec::new();
            // One at a time, because all of them together can be very big.
            while let Some(row) = rows.next()? {
                if has(row.get_ref(1)?.as_blob()?) {
                    gone.push(row.get(0)?);
                }
            }
            for id in &gone {
                db.execute("DELETE FROM what_he_read WHERE id = ?1", [id])?;
            }
            Ok(gone.len())
        };
        forget().map_err(|e| e.to_string())
    }

    /// Deletes all of it and returns how many rows that were.
    pub fn forget_all(&self) -> Done<usize> {
        let gone = self
            .open()
            .and_then(|db| db.execute("DELETE FROM what_he_read", []));
        gone.map_err(|e| e.to_string())
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// More than any of these tests writes.
    const ROOMY: u64 = 1 << 30;

    /// Returns an empty list in a new folder, which lasts as long as the first
    /// value.
    fn list() -> (tempfile::TempDir, WhatHeRead) {
        let dir = tempfile::tempdir().unwrap();
        let list = WhatHeRead::at(&dir.path().join("memory.db"));
        (dir, list)
    }

    /// Returns one round with this as the line.
    fn round(line: &str) -> Round {
        let section = |kind, text: &str| Section {
            kind,
            text: text.into(),
            tokens: 3,
        };
        Round {
            who: "a model".into(),
            read: None,
            room: Some(100),
            sections: vec![
                section(Kind::Rules, "Be kind.\n"),
                section(Kind::Line, line),
            ],
        }
    }

    /// What goes in comes out the same, with all its rounds in their order.
    #[test]
    fn a_line_comes_back_letter_for_letter() {
        let (_dir, list) = list();
        let rounds = [round("first ß"), round("second\n\n  ")];
        let id = list.keep(Some(4), &[], &rounds, ROOMY).unwrap();
        let back = list.one(id).unwrap();
        assert_eq!(back, rounds);
        assert_eq!(back[1].text(), "Be kind.\nsecond\n\n  ");
        assert_eq!(back[0].tokens(), 6);
        assert!(list.one(id + 1).is_none());
    }

    /// The oldest go when it gets too much, and the newest stays even when it
    /// is too big by itself.
    #[test]
    fn the_oldest_go_first() {
        let (_dir, list) = list();
        let first = list.keep(None, &[], &[round("a")], ROOMY).unwrap();
        let (_, each) = list.size();
        let second = list.keep(None, &[], &[round("b")], ROOMY).unwrap();
        let third = list.keep(None, &[], &[round("c")], each * 2 + 4).unwrap();
        assert!(list.one(first).is_none());
        assert!(list.one(second).is_some() && list.one(third).is_some());
        let last = list.keep(None, &[], &[round("d")], 1).unwrap();
        assert_eq!(list.size().0, 1);
        assert!(list.one(last).is_some());
    }

    /// A wording that is to be forgotten takes every line along that held it.
    #[test]
    fn forgotten_words_are_nowhere_in_it() {
        let (_dir, list) = list();
        list.keep(Some(1), &[], &[round("My boat is the Marta")], ROOMY)
            .unwrap();
        let other = list.keep(Some(1), &[], &[round("hi")], ROOMY).unwrap();
        assert_eq!(list.forget_text("boat is the marta").unwrap(), 1);
        assert_eq!(list.forget_text(" ").unwrap(), 0);
        assert!(list.one(other).is_some());
    }

    /// With a chat goes what was read in it, and every line that held a piece
    /// of it. A chat whose number only looks alike stays.
    #[test]
    fn a_deleted_chat_takes_its_lines_along() {
        let (_dir, list) = list();
        list.keep(Some(7), &[], &[round("in it")], ROOMY).unwrap();
        list.keep(Some(8), &[3, 7], &[round("told of it")], ROOMY)
            .unwrap();
        let other = list.keep(Some(77), &[17], &[round("x")], ROOMY).unwrap();
        assert_eq!(list.forget_chat(7).unwrap(), 2);
        assert_eq!(list.size().0, 1);
        assert!(list.one(other).is_some());
        assert_eq!(list.forget_all().unwrap(), 1);
    }
}

// END OF FILE
