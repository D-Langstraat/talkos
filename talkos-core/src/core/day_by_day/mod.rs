// ============================================================================
// File: talkos-core/src/core/day_by_day/mod.rs
// Module: Day by Day (record of the setup)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows how this computer was set up on any day: its settings, its programs,
// its parts, what listens, who may do what, and what starts by itself. It
// answers questions like "what was this setting last week?".
//
//   - Storage: one full picture when the record begins, and after that a line
//     only when something changed. Any day is worked out from those lines.
//   - Numbers that move all the time, like how full a drive is, get one
//     reading a day, and one more when somebody asks.
//   - It is part of SystemRecord (system_record.rs) and uses its database.
//     The service looks once a day, and at once when a setting changes.
//   - Privacy: it stays on this computer. A setting whose name or value
//     sounds like a secret isn't in it, and neither is what apps remember by
//     themselves about the last file or the place of a window.
//   - Limit: between two looks nobody knows the exact moment of a change. The
//     record then says so and gives the stretch of time.
// ============================================================================

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

use super::system_record::SystemRecord;

pub mod reads;
pub mod watch;
pub mod words;

/// The tables that system_record.rs makes in its database.
///
/// `facts` has one line for each change. `value` is NULL when the thing is
/// gone. `after_ms` is the look before, or NULL when the moment is exact.
/// `opening` marks the lines of the first full picture. `fact_looks` says when
/// each area was looked at first and last. `readings` holds the numbers.
pub const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS facts (
        area TEXT NOT NULL,
        name TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        after_ms INTEGER,
        value TEXT,
        opening INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS facts_by_name ON facts (area, name, at_ms);
    CREATE INDEX IF NOT EXISTS facts_by_time ON facts (at_ms);
    CREATE TABLE IF NOT EXISTS fact_looks (
        area TEXT PRIMARY KEY,
        first_ms INTEGER NOT NULL,
        last_ms INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS readings (
        name TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        value REAL NOT NULL,
        asked INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS readings_by_name ON readings (name, at_ms);
";

/// One part of the setup. Each is looked at and compared by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Area {
    /// The settings of the desktop that are not as they come.
    Settings,
    /// The installed packages and apps, with their versions.
    Programs,
    /// The hardware, its drivers and the kernel.
    Parts,
    /// The ports that other computers could reach.
    Network,
    /// The accounts, who is an administrator, and what guards the computer.
    Safety,
    /// The services and apps that start by themselves.
    Startup,
}

impl Area {
    /// Every area, in the order in which they are looked at.
    pub const ALL: [Self; 6] = [
        Self::Settings,
        Self::Programs,
        Self::Parts,
        Self::Network,
        Self::Safety,
        Self::Startup,
    ];

    /// Returns the word that stands for the area in the database.
    fn key(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Programs => "programs",
            Self::Parts => "parts",
            Self::Network => "network",
            Self::Safety => "safety",
            Self::Startup => "startup",
        }
    }

    /// Returns the area for a word from the database, or None if it is not
    /// known.
    fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|area| area.key() == key)
    }
}

/// Everything about one area, by name.
pub type Picture = BTreeMap<String, String>;

/// One thing that became another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turned {
    pub area: Area,
    pub name: String,
    /// `None` when there was nothing, or is nothing any more. For a setting
    /// that is how it comes.
    pub old: Option<String>,
    pub new: Option<String>,
    pub at_ms: i64,
    /// It happened some time after this. Without it the moment is exact.
    pub after_ms: Option<i64>,
}

/// What the record says about one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    // This was the value, or None if there was nothing of that name.
    Was(Option<String>),
    /// The record is younger than that.
    BeforeTheRecord {
        begins_ms: i64,
    },
    /// It changed at some moment in a stretch in which nobody looked.
    ///
    /// The value before and the value after.
    One(Option<String>, Option<String>),
}

/// One number at one moment, for example how warm the computer was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub at_ms: i64,
    pub value: f64,
    /// Somebody asked, so the computer was at work.
    pub asked: bool,
}

// ============================================================================
// Public API: Writing and Reading the Record
// ============================================================================

impl SystemRecord {
    /// Writes down what is different now, and returns how many things that were.
    /// The first picture of an area is written too, but does not count.
    ///
    /// `now` is the whole area as it is at `now_ms`. `exactly` gets a name and
    /// says when that thing changed, if it knows. A database error comes back as
    /// text.
    pub fn note(
        &self,
        area: Area,
        now: &Picture,
        now_ms: i64,
        exactly: &dyn Fn(&str) -> Option<i64>,
    ) -> Result<usize, String> {
        self.note_it(area, now, now_ms, exactly)
            .map_err(|e| e.to_string())
    }

    /// Does the work of `note` and returns the database error as it is.
    fn note_it(
        &self,
        area: Area,
        now: &Picture,
        now_ms: i64,
        exactly: &dyn Fn(&str) -> Option<i64>,
    ) -> rusqlite::Result<usize> {
        let mut conn = self.open()?;
        let last_look: Option<i64> = conn
            .query_row(
                "SELECT last_ms FROM fact_looks WHERE area = ?1",
                [area.key()],
                |row| row.get(0),
            )
            .optional()?;
        // i64::MAX is later than any line, so this is the newest value of
        // everything.
        let before = values_at(&conn, area, i64::MAX)?;
        // All lines are written in one transaction. If one of them fails, none
        // stays, and the time of the last look stays as it was.
        let write = conn.transaction()?;
        let mut different = 0;
        {
            let mut add = write.prepare(
                "INSERT INTO facts (area, name, at_ms, after_ms, value, opening) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let gone = before
                .iter()
                .filter(|(name, value)| value.is_some() && !now.contains_key(*name))
                .map(|(name, _)| (name, None));
            let there = now
                .iter()
                // A name that is new, or that was gone, differs as well:
                // `before` then has no value for it.
                .filter(|(name, value)| before.get(*name) != Some(&Some((*value).clone())))
                .map(|(name, value)| (name, Some(value)));
            for (name, value) in there.chain(gone) {
                // Nobody looked before, so this is the first picture and not a
                // change.
                let Some(last) = last_look else {
                    add.execute(params![area.key(), name, now_ms, None::<i64>, value, true])?;
                    continue;
                };
                // A date from before the last look is about something else.
                let exact = exactly(name).filter(|at| (last..=now_ms).contains(at));
                let after = exact.is_none().then_some(last);
                let at = exact.unwrap_or(now_ms);
                add.execute(params![area.key(), name, at, after, value, false])?;
                different += 1;
            }
        }
        write.execute(
            "INSERT INTO fact_looks VALUES (?1, ?2, ?2) \
             ON CONFLICT (area) DO UPDATE SET last_ms = excluded.last_ms",
            params![area.key(), now_ms],
        )?;
        write.commit()?;
        Ok(different)
    }

    /// Returns when this area was looked at first and last, in milliseconds.
    /// None means that it was never looked at.
    pub fn known(&self, area: Area) -> Option<(i64, i64)> {
        let conn = self.open().ok()?;
        conn.query_row(
            "SELECT first_ms, last_ms FROM fact_looks WHERE area = ?1",
            [area.key()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok()
    }

    /// Returns how `name` was at that moment, as far as the record can tell.
    /// None means that this area was never looked at, or that reading failed.
    pub fn then(&self, area: Area, name: &str, at_ms: i64) -> Option<Then> {
        let (begins_ms, _) = self.known(area)?;
        if at_ms < begins_ms {
            return Some(Then::BeforeTheRecord { begins_ms });
        }
        let conn = self.open().ok()?;
        // The value of the newest line up to that moment. `rowid` decides
        // between two lines of the same time: the one that was written later
        // counts.
        let was = |at: i64| {
            conn.query_row(
                "SELECT value FROM facts WHERE area = ?1 AND name = ?2 AND at_ms <= ?3 \
                 ORDER BY at_ms DESC, rowid DESC LIMIT 1",
                params![area.key(), name, at],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map(Option::flatten)
        };
        let old = was(at_ms).ok()?;
        // The next change may have happened before this moment already.
        let next = conn
            .query_row(
                "SELECT after_ms, value FROM facts WHERE area = ?1 AND name = ?2 AND at_ms > ?3 \
                 ORDER BY at_ms, rowid LIMIT 1",
                params![area.key(), name, at_ms],
                |row| Ok((row.get::<_, Option<i64>>(0)?, row.get(1)?)),
            )
            .optional()
            .ok()?;
        Some(match next {
            Some((Some(after), new)) if after < at_ms => Then::One(old, new),
            _ => Then::Was(old),
        })
    }

    /// Returns everything of one area as it was at that moment. None means that
    /// the record begins later, or that it could not be read.
    pub fn picture_of(&self, area: Area, at_ms: i64) -> Option<Picture> {
        self.known(area).filter(|(first, _)| *first <= at_ms)?;
        let conn = self.open().ok()?;
        let all = values_at(&conn, area, at_ms).ok()?;
        let there = all.into_iter().filter_map(|(name, v)| Some((name, v?)));
        Some(there.collect())
    }

    /// Returns what became another between two moments, the newest first. The
    /// first picture is not in it. The list is empty when reading fails.
    pub fn turned(&self, from_ms: i64, to_ms: i64) -> Vec<Turned> {
        let read = || -> rusqlite::Result<Vec<Turned>> {
            let conn = self.open()?;
            // The inner SELECT finds the line before this one for the same
            // thing. That is the old value.
            let mut rows = conn.prepare(
                "SELECT area, name, at_ms, after_ms, value, \
                 (SELECT value FROM facts AS b WHERE b.area = a.area AND b.name = a.name \
                  AND (b.at_ms < a.at_ms OR b.at_ms = a.at_ms AND b.rowid < a.rowid) \
                  ORDER BY b.at_ms DESC, b.rowid DESC LIMIT 1) \
                 FROM facts AS a WHERE NOT opening AND at_ms BETWEEN ?1 AND ?2 \
                 ORDER BY at_ms DESC, name",
            )?;
            let all = rows.query_map([from_ms, to_ms], |row| {
                Ok((row.get::<_, String>(0)?, {
                    // The area comes as a word. It is only put in further down,
                    // and a line with a word that we don't know is left out.
                    Turned {
                        area: Area::Settings,
                        name: row.get(1)?,
                        at_ms: row.get(2)?,
                        after_ms: row.get(3)?,
                        new: row.get(4)?,
                        old: row.get(5)?,
                    }
                }))
            })?;
            let known = all.filter_map(|row| match row {
                Ok((key, one)) => Area::of(&key).map(|area| Ok(Turned { area, ..one })),
                Err(e) => Some(Err(e)),
            });
            known.collect()
        };
        read().unwrap_or_default()
    }

    /// Writes down one reading of things that move all the time.
    ///
    /// `all` holds names and numbers. One that is no real number is left out.
    /// `asked` is true when somebody wanted to know it right now.
    pub fn read_off(&self, all: &[(String, f64)], at_ms: i64, asked: bool) -> Result<(), String> {
        let write = || -> rusqlite::Result<()> {
            let mut conn = self.open()?;
            let write = conn.transaction()?;
            for (name, value) in all.iter().filter(|(_, value)| value.is_finite()) {
                write.execute(
                    "INSERT INTO readings VALUES (?1, ?2, ?3, ?4)",
                    params![name, at_ms, value, asked],
                )?;
            }
            write.commit()
        };
        write().map_err(|e| e.to_string())
    }

    /// Returns the readings of `name` between two moments, the oldest first.
    /// The list is empty when there are none or reading fails.
    pub fn readings(&self, name: &str, from_ms: i64, to_ms: i64) -> Vec<Reading> {
        let read = || -> rusqlite::Result<Vec<Reading>> {
            let conn = self.open()?;
            let mut rows = conn.prepare(
                "SELECT at_ms, value, asked FROM readings \
                 WHERE name = ?1 AND at_ms BETWEEN ?2 AND ?3 ORDER BY at_ms",
            )?;
            let all = rows.query_map(params![name, from_ms, to_ms], |row| {
                Ok(Reading {
                    at_ms: row.get(0)?,
                    value: row.get(1)?,
                    asked: row.get(2)?,
                })
            })?;
            all.collect()
        };
        read().unwrap_or_default()
    }

    /// Returns the names of all numbers that begin with `start`, such as "warm "
    /// or "full ", in alphabetical order.
    pub fn names_of_readings(&self, start: &str) -> Vec<String> {
        let read = || -> rusqlite::Result<Vec<String>> {
            let conn = self.open()?;
            let mut rows = conn.prepare(
                "SELECT DISTINCT name FROM readings WHERE substr(name, 1, length(?1)) = ?1 \
                 ORDER BY name",
            )?;
            let names = rows.query_map([start], |row| row.get(0))?;
            names.collect()
        };
        read().unwrap_or_default()
    }

    /// Returns when the last reading was taken that nobody asked for, or None.
    pub fn last_reading(&self) -> Option<i64> {
        let conn = self.open().ok()?;
        conn.query_row(
            "SELECT max(at_ms) FROM readings WHERE NOT asked",
            [],
            |row| row.get(0),
        )
        .ok()
        .flatten()
    }
}

// ============================================================================
// Integration Points: Looking at the Computer
// ============================================================================

impl SystemRecord {
    /// Looks at one area now and writes down what is different. Returns how many
    /// things that were.
    ///
    /// `ask` runs a command and returns what it printed. If the area can not be
    /// read, nothing is written and the answer is 0.
    pub fn look_at_area(&self, area: Area, ask: reads::Ask) -> Result<usize, String> {
        let now = chrono::Local::now().timestamp_millis();
        let (root, home) = self.places();
        let Some(picture) = reads::picture(area, root, home, ask) else {
            return Ok(0);
        };
        let came = |name: &str| match area {
            Area::Programs => reads::package_came(root, name),
            _ => None,
        };
        self.note(area, &picture, now, &came)
    }

    /// Looks at every area that is due, and takes a reading of the numbers. The
    /// service calls it in a quiet moment.
    ///
    /// It stops between two steps when `stops` says that somebody comes, and goes
    /// on there the next time.
    pub fn look_once_a_day(&self, ask: reads::Ask, stops: &dyn Fn() -> bool) -> Result<(), String> {
        // 20 hours instead of 24, so that a computer that is on at the same
        // time each day is not a few minutes too early.
        const APART: i64 = 20 * 60 * 60 * 1000;
        let now = chrono::Local::now().timestamp_millis();
        // `abs`: if the clock was set back, the last look lies in the future.
        // Without it nothing would be due for a long time.
        let due = |last: Option<i64>| last.is_none_or(|last| (now - last).abs() > APART);
        for area in Area::ALL {
            if stops() {
                return Ok(());
            }
            if due(self.known(area).map(|(_, last)| last)) {
                self.look_at_area(area, ask)?;
            }
        }
        if !stops() && due(self.last_reading()) {
            self.read_off(&reads::numbers(self.places().0), now, false)?;
        }
        Ok(())
    }

    /// Writes down settings that announced a change, with this moment as the
    /// exact one. Returns how many changed.
    pub fn settings_changed_now(&self, ask: reads::Ask) -> Result<usize, String> {
        let now = chrono::Local::now().timestamp_millis();
        let (root, home) = self.places();
        match reads::picture(Area::Settings, root, home, ask) {
            Some(picture) => self.note(Area::Settings, &picture, now, &|_| Some(now)),
            None => Ok(0),
        }
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the value that everything in `area` had at `at_ms`. None as a value
/// means that the thing was there once and was gone by then.
fn values_at(
    conn: &Connection,
    area: Area,
    at_ms: i64,
) -> rusqlite::Result<BTreeMap<String, Option<String>>> {
    // The lines of each name are numbered from the newest. Number 1 is the
    // value at that moment.
    let mut rows = conn.prepare(
        "SELECT name, value FROM (SELECT name, value, row_number() OVER \
         (PARTITION BY name ORDER BY at_ms DESC, rowid DESC) AS n FROM facts \
         WHERE area = ?1 AND at_ms <= ?2) WHERE n = 1",
    )?;
    let all = rows.query_map(params![area.key(), at_ms], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    all.collect()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const HOUR: i64 = 3_600_000;

    /// Returns an empty record and its folder. The folder is deleted when the
    /// caller drops it.
    fn a_record() -> (tempfile::TempDir, SystemRecord) {
        let folder = tempfile::tempdir().unwrap();
        let db = folder.path().join("system.db");
        let record = SystemRecord::at(db, PathBuf::from("/"), folder.path());
        (folder, record)
    }

    /// Makes a picture from pairs of name and value.
    fn picture(all: &[(&str, &str)]) -> Picture {
        let own = |(name, value): &(&str, &str)| ((*name).into(), (*value).into());
        all.iter().map(own).collect()
    }

    /// Checks what the record says before it begins, between two looks and
    /// after a change.
    #[test]
    fn any_day_is_worked_out_from_what_changed() {
        let (_folder, record) = a_record();
        let never = |_: &str| None;
        let note = |now: &[(&str, &str)], at: i64| {
            record
                .note(Area::Settings, &picture(now), at * HOUR, &never)
                .unwrap()
        };
        assert_eq!(note(&[("idle", "300"), ("dark", "no")], 10), 0);
        assert_eq!(note(&[("idle", "300"), ("dark", "no")], 20), 0);
        assert_eq!(note(&[("idle", "900"), ("dark", "no")], 30), 1);
        assert_eq!(note(&[("dark", "yes")], 40), 2);
        let was = |name: &str, at: i64| record.then(Area::Settings, name, at * HOUR);
        let one = |value: &str| Some(value.to_string());
        let begins_ms = 10 * HOUR;
        assert_eq!(was("idle", 9), Some(Then::BeforeTheRecord { begins_ms }));
        assert_eq!(was("idle", 15), Some(Then::Was(one("300"))));
        // Between two looks nobody can say.
        assert_eq!(was("idle", 25), Some(Then::One(one("300"), one("900"))));
        assert_eq!(was("idle", 30), Some(Then::Was(one("900"))));
        assert_eq!(was("idle", 45), Some(Then::Was(None)));
        assert_eq!(was("dark", 45), Some(Then::Was(one("yes"))));
        assert_eq!(was("nothing", 45), Some(Then::Was(None)));
        assert_eq!(record.then(Area::Parts, "idle", 45 * HOUR), None);
        let all = record.turned(0, 50 * HOUR);
        let said: Vec<_> = all
            .iter()
            .map(|t| (t.name.as_str(), t.old.as_deref(), t.new.as_deref()))
            .collect();
        assert_eq!(
            said,
            [
                ("dark", Some("no"), Some("yes")),
                ("idle", Some("900"), None),
                ("idle", Some("300"), Some("900"))
            ]
        );
        let then = record.picture_of(Area::Settings, 30 * HOUR).unwrap();
        assert_eq!(then, picture(&[("idle", "900"), ("dark", "no")]));
    }

    /// Checks that an exact moment is used, unless it lies before the last
    /// look.
    #[test]
    fn an_exact_moment_counts_when_there_is_one() {
        let (_folder, record) = a_record();
        let note = |now: &[(&str, &str)], at: i64, exact: i64| {
            let exactly = |name: &str| (name == "tool").then_some(exact * HOUR);
            record
                .note(Area::Programs, &picture(now), at * HOUR, &exactly)
                .unwrap()
        };
        note(&[("tool", "1.0")], 10, 2);
        note(&[("tool", "1.1")], 30, 22);
        let turned = record.turned(0, 90 * HOUR);
        assert_eq!((turned[0].at_ms, turned[0].after_ms), (22 * HOUR, None));
        let was = |at: i64| record.then(Area::Programs, "tool", at * HOUR);
        assert_eq!(was(21), Some(Then::Was(Some("1.0".into()))));
        assert_eq!(was(23), Some(Then::Was(Some("1.1".into()))));
        // One from before the last look can't be about this.
        note(&[("tool", "1.2")], 40, 5);
        let newest = &record.turned(0, 90 * HOUR)[0];
        assert_eq!(
            (newest.at_ms, newest.after_ms),
            (40 * HOUR, Some(30 * HOUR))
        );
    }

    /// Checks that readings come back in order, and that one that is no number
    /// is not kept.
    #[test]
    fn what_moves_all_the_time_is_a_list_of_readings() {
        let (_folder, record) = a_record();
        assert_eq!(record.last_reading(), None);
        let warm = |value: f64| [("warm".to_string(), value), ("odd".to_string(), f64::NAN)];
        record.read_off(&warm(41.5), HOUR, false).unwrap();
        record.read_off(&warm(72.0), 2 * HOUR, true).unwrap();
        let all = record.readings("warm", 0, 9 * HOUR);
        let said: Vec<_> = all.iter().map(|r| (r.value, r.asked)).collect();
        assert_eq!(said, [(41.5, false), (72.0, true)]);
        assert_eq!(record.last_reading(), Some(HOUR));
        assert!(record.readings("odd", 0, 9 * HOUR).is_empty());
    }
}

// END OF FILE
