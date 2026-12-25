//! Timers and stopwatches that run, and what is ringing.
//!
//! A timer is kept as the moment it ends, not as a count. So it goes on when
//! TalkOS starts again, and it is right after the computer slept. What was
//! started in a private chat stays in the memory of the program.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Local, TimeZone};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};

use crate::core::stores;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Timer,
    /// For a time of day. It is planned with the to-dos, and only here while
    /// it rings.
    Alarm,
    Stopwatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Runs,
    Paused,
    Rings,
    Over,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    pub id: i64,
    pub kind: Kind,
    /// "pasta". Often empty.
    pub name: String,
    /// What it was set to. Nothing for a stopwatch.
    pub length_ms: i64,
    /// When it ends, and for a stopwatch when it began to run. Nothing while
    /// it is paused.
    pub at_ms: Option<i64>,
    /// While paused what is left, and for a stopwatch what it ran before.
    pub kept_ms: i64,
    pub state: State,
}

/// It rings this long when nobody comes.
const RINGS_FOR: Duration = Duration::minutes(10);
/// Ended longer ago than this, the computer was off or asleep. Then it is only
/// said, because a sound out of nowhere helps nobody.
const MISSED: Duration = Duration::seconds(60);
/// Those that are over, for "the same timer again".
const OVER_KEPT: i64 = 10;

/// What happened since the last look.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Rings(Timer),
    /// It ended while nobody could hear it.
    Missed(Timer),
}

impl Timer {
    pub fn new(kind: Kind, name: &str, length: Duration) -> Self {
        let now = Local::now();
        let at = match kind {
            Kind::Stopwatch => now,
            _ => now + length,
        };
        Self {
            id: 0,
            kind,
            name: name.trim().to_string(),
            length_ms: length.num_milliseconds(),
            at_ms: Some(at.timestamp_millis()),
            kept_ms: 0,
            state: State::Runs,
        }
    }

    pub fn ends(&self) -> Option<DateTime<Local>> {
        self.at_ms
            .filter(|_| self.kind != Kind::Stopwatch)
            .and_then(|ms| Local.timestamp_millis_opt(ms).single())
    }

    /// What a timer still has to go, or how long a stopwatch ran.
    pub fn shows(&self, now: DateTime<Local>) -> Duration {
        let now = now.timestamp_millis();
        let ms = match (self.at_ms, self.kind) {
            (Some(began), Kind::Stopwatch) => self.kept_ms + now - began,
            (Some(ends), _) => (ends - now).max(0),
            (None, _) => self.kept_ms,
        };
        Duration::milliseconds(ms.max(0))
    }

    pub fn pause(&mut self, now: DateTime<Local>) {
        if self.state == State::Runs {
            self.kept_ms = self.shows(now).num_milliseconds();
            self.at_ms = None;
            self.state = State::Paused;
        }
    }

    pub fn go_on(&mut self, now: DateTime<Local>) {
        if self.state != State::Paused {
            return;
        }
        let now = now.timestamp_millis();
        self.state = State::Runs;
        if self.kind == Kind::Stopwatch {
            self.at_ms = Some(now);
        } else {
            self.at_ms = Some(now + self.kept_ms);
            self.kept_ms = 0;
        }
    }

    /// Longer, or shorter with less than nothing. One that rings starts over
    /// with this.
    pub fn add(&mut self, more: Duration, now: DateTime<Local>) {
        let more = more.num_milliseconds();
        match self.state {
            State::Paused => self.kept_ms = (self.kept_ms + more).max(0),
            State::Runs => self.at_ms = self.at_ms.map(|at| at + more),
            State::Rings | State::Over => {
                self.at_ms = Some(now.timestamp_millis() + more.max(0));
                self.state = State::Runs;
                self.kind = match self.kind {
                    Kind::Stopwatch => Kind::Stopwatch,
                    _ => Kind::Timer,
                };
            }
        }
    }

    /// From the start.
    pub fn over_again(&mut self, now: DateTime<Local>) {
        let now = now.timestamp_millis();
        self.kept_ms = 0;
        self.state = State::Runs;
        self.at_ms = Some(match self.kind {
            Kind::Stopwatch => now,
            _ => now + self.length_ms,
        });
    }
}

const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS timers (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL,
        name TEXT NOT NULL,
        length_ms INTEGER NOT NULL,
        at_ms INTEGER,
        kept_ms INTEGER NOT NULL,
        state TEXT NOT NULL
    );
";
const COLUMNS: &str = "id, kind, name, length_ms, at_ms, kept_ms, state";

/// The table, in the database that holds the chats.
#[derive(Debug, Clone)]
pub struct Timers {
    path: PathBuf,
    /// Started in a private chat, with numbers below zero.
    unwritten: Arc<Mutex<Vec<Timer>>>,
}

impl Default for Timers {
    fn default() -> Self {
        Self::at(stores::at("memory.db"))
    }
}

fn word<T: Serialize>(value: T) -> String {
    let word = serde_json::to_value(value).unwrap_or_default();
    word.as_str().unwrap_or_default().to_string()
}

fn read(row: &Row) -> rusqlite::Result<Option<Timer>> {
    let named = |column| row.get::<_, String>(column).map(serde_json::Value::from);
    let (kind, state) = (named(1)?, named(6)?);
    let (Ok(kind), Ok(state)) = (serde_json::from_value(kind), serde_json::from_value(state))
    else {
        // From a newer version.
        return Ok(None);
    };
    Ok(Some(Timer {
        id: row.get(0)?,
        kind,
        name: row.get(2)?,
        length_ms: row.get(3)?,
        at_ms: row.get(4)?,
        kept_ms: row.get(5)?,
        state,
    }))
}

impl Timers {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            unwritten: Arc::default(),
        }
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let open = || {
            let db = Connection::open(&self.path)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            db.pragma_update(None, "secure_delete", true)?;
            db.execute_batch(TABLE)?;
            work(&db)
        };
        open().map_err(|e: rusqlite::Error| e.to_string())
    }

    fn unwritten(&self) -> std::sync::MutexGuard<'_, Vec<Timer>> {
        self.unwritten.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn some(&self, which: &str) -> Vec<Timer> {
        if !self.path.exists() {
            return Vec::new();
        }
        let found = self.with(|db| {
            let mut ask = db.prepare(&format!("SELECT {COLUMNS} FROM timers {which}"))?;
            let rows = ask.query_map([], read)?;
            Ok(rows.flatten().flatten().collect())
        });
        found.unwrap_or_default()
    }

    /// Everything that isn't over, what ends first at the start.
    pub fn all(&self) -> Vec<Timer> {
        let mut all = self.some("where state != 'over'");
        all.extend(self.unwritten().iter().cloned());
        all.retain(|t| t.state != State::Over);
        let now = Local::now();
        all.sort_by_key(|t| {
            (
                t.state != State::Rings,
                t.kind == Kind::Stopwatch,
                t.shows(now),
            )
        });
        all
    }

    /// The last one that ended or was stopped.
    pub fn last_over(&self) -> Option<Timer> {
        self.some("where state = 'over' order by id desc limit 1")
            .pop()
    }

    /// Returns it with its number.
    pub fn start(&self, mut timer: Timer, written: bool) -> Result<Timer, String> {
        if !written {
            let mut all = self.unwritten();
            timer.id = all.iter().map(|t| t.id).min().unwrap_or(0) - 1;
            all.push(timer.clone());
            return Ok(timer);
        }
        timer.id = self.with(|db| {
            write(db, None, &timer)?;
            let id = db.last_insert_rowid();
            db.execute(
                "DELETE FROM timers WHERE state = 'over' AND id <= ?1",
                [id - OVER_KEPT],
            )?;
            Ok(id)
        })?;
        Ok(timer)
    }

    pub fn keep(&self, timer: &Timer) -> Result<(), String> {
        if timer.id < 0 {
            let mut all = self.unwritten();
            all.retain(|t| t.id != timer.id);
            if timer.state != State::Over {
                all.push(timer.clone());
            }
            return Ok(());
        }
        self.with(|db| write(db, Some(timer.id), timer))
    }

    pub fn change(&self, id: i64, change: impl FnOnce(&mut Timer)) -> Option<Timer> {
        let mut timer = self.all().into_iter().find(|t| t.id == id)?;
        change(&mut timer);
        self.keep(&timer).ok()?;
        Some(timer)
    }

    pub fn stop(&self, id: i64) -> Option<Timer> {
        self.change(id, |t| t.state = State::Over)
    }

    /// An alarm whose time has come.
    pub fn ring(&self, name: &str) -> Result<Timer, String> {
        let mut alarm = Timer::new(Kind::Alarm, name, Duration::zero());
        alarm.state = State::Rings;
        self.start(alarm, true)
    }

    /// Called again and again. What ended rings now, and what rang for a long
    /// time is over.
    pub fn look(&self, now: DateTime<Local>) -> Vec<Event> {
        let mut events = Vec::new();
        for mut timer in self.all() {
            let Some(ends) = timer.ends() else {
                continue;
            };
            match timer.state {
                State::Runs if ends + MISSED < now => {
                    timer.state = State::Over;
                    events.push(Event::Missed(timer.clone()));
                }
                State::Runs if ends <= now => {
                    timer.state = State::Rings;
                    events.push(Event::Rings(timer.clone()));
                }
                State::Rings if ends + RINGS_FOR < now => timer.state = State::Over,
                _ => continue,
            }
            let _ = self.keep(&timer);
        }
        events
    }
}

fn write(db: &Connection, id: Option<i64>, timer: &Timer) -> rusqlite::Result<()> {
    db.execute(
        &format!("INSERT OR REPLACE INTO timers ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"),
        params![
            id,
            word(timer.kind),
            timer.name,
            timer.length_ms,
            timer.at_ms,
            timer.kept_ms,
            word(timer.state)
        ],
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> (tempfile::TempDir, Timers) {
        let folder = tempfile::tempdir().unwrap();
        let timers = Timers::at(folder.path().join("memory.db"));
        (folder, timers)
    }

    #[test]
    fn a_timer_rings_when_it_is_over_also_after_a_restart() {
        let (folder, timers) = here();
        let now = Local::now();
        let eggs = Timer::new(Kind::Timer, "eggs", Duration::minutes(6));
        let eggs = timers.start(eggs, true).unwrap();
        assert!(timers.look(now + Duration::minutes(5)).is_empty());
        // Another program with the same file, like after a restart.
        let again = Timers::at(folder.path().join("memory.db"));
        let events = again.look(now + Duration::seconds(6 * 60 + 2));
        assert!(matches!(&events[..], [Event::Rings(t)] if t.id == eggs.id));
        assert_eq!(again.all()[0].state, State::Rings);
        assert!(again.look(now + Duration::minutes(7)).is_empty(), "once");
        // Nobody came.
        again.look(now + Duration::minutes(17));
        assert!(again.all().is_empty());
        assert_eq!(again.last_over().unwrap().name, "eggs");
    }

    #[test]
    fn what_ended_while_the_computer_was_off_makes_no_noise() {
        let (_folder, timers) = here();
        let tea = Timer::new(Kind::Timer, "tea", Duration::minutes(4));
        timers.start(tea, true).unwrap();
        let events = timers.look(Local::now() + Duration::hours(3));
        assert!(matches!(&events[..], [Event::Missed(t)] if t.name == "tea"));
        assert!(timers.all().is_empty());
    }

    #[test]
    fn a_pause_stops_the_count_and_time_can_be_added() {
        let start = Local::now();
        let at = |s: i64| start + Duration::seconds(s);
        let mut timer = Timer::new(Kind::Timer, "", Duration::seconds(100));
        let near = |shown: Duration, s: i64| (shown.num_milliseconds() - s * 1000).abs() < 100;
        timer.pause(at(40));
        assert!(near(timer.shows(at(90)), 60));
        timer.add(Duration::seconds(30), at(90));
        timer.go_on(at(100));
        assert!(near(timer.shows(at(110)), 80));
        timer.add(Duration::seconds(-20), at(110));
        assert!(near(timer.shows(at(110)), 60));

        let mut watch = Timer::new(Kind::Stopwatch, "", Duration::zero());
        watch.pause(at(10));
        watch.go_on(at(50));
        assert!(near(watch.shows(at(55)), 15));
    }

    #[test]
    fn a_private_one_is_never_written() {
        let (folder, timers) = here();
        let gift = Timer::new(Kind::Timer, "gift", Duration::minutes(1));
        let gift = timers.start(gift, false).unwrap();
        assert_eq!(timers.clone().all()[0], gift);
        assert!(!folder.path().join("memory.db").exists());
        timers.stop(gift.id);
        assert!(timers.all().is_empty());
    }
}
