//! The phrases that are there before anybody has said anything.
//!
//! "Reboot" and "turn the volume up" mean the same to nearly everybody, so
//! nobody should have to wait until Paco has learned them. They are rows like
//! those of the person, found the same way and changed the same way. Nothing in
//! the program knows them: they come out of a list, once.
//!
//! What came out of the list is written down beside them. So a phrase that
//! somebody threw out stays out, one that they changed stays as they want it,
//! and only one that nobody touched follows the list when a new version has
//! another order for it.

use super::{tidy, How, Ways, DEED};
use rusqlite::{params, Connection};
use std::collections::HashMap;

const LIST: &str = include_str!("../../../lang/starting.en.tsv");

/// Whether it stands in the table since the beginning, and not for something
/// they said.
pub(super) const NOT_THEIRS: &str = "how != 'start'";

/// What somebody says, and the order that it stands for.
pub(crate) fn list() -> impl Iterator<Item = (&'static str, &'static str)> {
    let lines = LIST
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.map(|line| line.split_once('\t').unwrap_or((line, line)))
}

/// Bring in what is new in the list since the last time.
pub(super) fn fill(db: &mut Connection) -> rusqlite::Result<()> {
    let known: HashMap<String, String> = db
        .prepare("SELECT tidy, meant FROM learned_start")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let new = |(said, meant): &(&str, &str)| {
        let before = known.get(&tidy(said));
        before.is_none_or(|before| before != meant)
    };
    let new: Vec<_> = list().filter(new).collect();
    if new.is_empty() {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp_millis();
    let all = db.transaction()?;
    for (said, meant) in new {
        let tidy = tidy(said);
        match known.get(&tidy) {
            // Only while it is still as it came.
            Some(before) => all.execute(
                "UPDATE learned_ways SET meant = ?2, deed = ?4
                 WHERE tidy = ?1 AND works = 1 AND how = 'start' AND meant = ?3",
                params![tidy, meant, before, DEED],
            )?,
            // What they have taught him before there was a list wins.
            None => all.execute(
                "INSERT OR IGNORE INTO learned_ways
                     (said, tidy, meant, deed, works, how, since_ms, last_ms)
                 SELECT ?1, ?2, ?3, ?4, 1, ?5, ?6, 0
                 WHERE NOT EXISTS (SELECT 1 FROM learned_ways WHERE tidy = ?2 AND meant = ?3)",
                params![said, tidy, meant, DEED, How::Start.key(), now],
            )?,
        };
        all.execute(
            "INSERT INTO learned_start (tidy, meant) VALUES (?1, ?2)
             ON CONFLICT (tidy) DO UPDATE SET meant = excluded.meant",
            params![tidy, meant],
        )?;
    }
    all.commit()
}

impl Ways {
    /// How many of the ones that he came with are still as they came, and how
    /// many there were.
    pub fn from_the_start(&self) -> (usize, usize) {
        let ask = "SELECT count(*) FROM learned_ways WHERE how = 'start'";
        let there = self
            .open()
            .and_then(|db| db.query_row(ask, [], |row| row.get::<_, i64>(0)));
        (there.map_or(0, |there| there as usize), list().count())
    }

    /// As they came, all of them. What the person taught him besides stays.
    pub fn back_to_the_start(&self) -> Result<(), String> {
        let back = || -> rusqlite::Result<()> {
            let mut db = self.open()?;
            let all = db.transaction()?;
            for (said, _) in list() {
                all.execute("DELETE FROM learned_ways WHERE tidy = ?1", [tidy(said)])?;
            }
            all.execute("DELETE FROM learned_start", [])?;
            all.commit()?;
            fill(&mut db)
        };
        back().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever types the order itself is understood as fast as somebody who
    /// says it some other way.
    #[test]
    fn every_order_in_the_list_is_a_phrase_too() {
        let said: Vec<String> = list().map(|(said, _)| tidy(said)).collect();
        let missing: Vec<&str> = list()
            .map(|(_, meant)| meant)
            .filter(|meant| !said.contains(&tidy(meant)))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
