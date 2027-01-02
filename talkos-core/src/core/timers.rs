// ============================================================================
// File: talkos-core/src/core/timers.rs
// Module: Timers (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Timers and stopwatches that run, and what is ringing.
//
//   - The moment, not a count: a timer is kept as the moment it ends. So it
//     goes on when TalkOS starts again, and it is right after the computer
//     slept.
//   - Private: what was started in a private chat stays in the memory of the
//     program and is never written.
//   - How it fits in: assistant/timer.rs understands what people ask for,
//     and the service calls Timers::look again and again and makes the noise.
//     An alarm for a time of day is planned in todos.rs, and only comes here
//     when it rings.
// ============================================================================

use crate::core::stores;
use chrono::{DateTime, Duration, Local, TimeZone};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

// ============================================================================
// Public API: One Timer
// ============================================================================

/// What kind of clock it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Counts down to a moment.
    Timer,
    /// For a time of day. It is planned with the to-dos, and only here while
    /// it rings.
    Alarm,
    /// Counts up from a moment.
    Stopwatch,
}

/// What a timer is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Runs,
    Paused,
    Rings,
    /// Ended or stopped. A written one stays for a while, to be started again.
    Over,
}

/// One timer, stopwatch or ringing alarm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    /// Its number. 0 before it is started, and below zero when it is not
    /// written.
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

// ============================================================================
// Initialization: Limits
// ============================================================================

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
    /// It ended just now, and the noise has to start.
    Rings(Timer),
    /// It ended while nobody could hear it.
    Missed(Timer),
}

impl Timer {
    // ============================================================================
    // Public API: What a Timer Can Do
    // ============================================================================

    /// Returns a timer that runs from now. It has no number yet, and is not
    /// kept.
    ///
    /// `length` is how long a timer takes. For a stopwatch it is only noted.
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

    /// Returns when it ends, or None for a stopwatch and for one that is
    /// paused.
    pub fn ends(&self) -> Option<DateTime<Local>> {
        self.at_ms
            .filter(|_| self.kind != Kind::Stopwatch)
            .and_then(|ms| Local.timestamp_millis_opt(ms).single())
    }

    /// Returns what a timer still has to go, or how long a stopwatch ran. It is
    /// never below zero.
    pub fn shows(&self, now: DateTime<Local>) -> Duration {
        let now = now.timestamp_millis();
        let ms = match (self.at_ms, self.kind) {
            (Some(began), Kind::Stopwatch) => self.kept_ms + now - began,
            (Some(ends), _) => (ends - now).max(0),
            (None, _) => self.kept_ms,
        };
        Duration::milliseconds(ms.max(0))
    }

    /// Stops the count. Only one that runs can be paused.
    pub fn pause(&mut self, now: DateTime<Local>) {
        if self.state == State::Runs {
            // What it shows now is all that has to be remembered. For a
            // stopwatch that is what it ran so far, for a timer what is left.
            self.kept_ms = self.shows(now).num_milliseconds();
            self.at_ms = None;
            self.state = State::Paused;
        }
    }

    /// Lets a paused one go on. Any other one stays as it is.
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

    /// Moves the end of a timer: later, or earlier with a value below zero.
    ///
    /// One that rings, or is over, starts again with this much time. An alarm
    /// becomes a timer by that, because it no longer stands for a time of day.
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

    /// Starts it again from the beginning, with the length it was set to.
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

// ============================================================================
// Internal Helpers: The Table
// ============================================================================

/// The table, one row for each timer that is written.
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
/// The columns in the order that `read` and `write` use.
const COLUMNS: &str = "id, kind, name, length_ms, at_ms, kept_ms, state";

/// All timers. The written ones are in the database that holds the chats.
///
/// A clone uses the same list of private ones, because the Arc is shared.
#[derive(Debug, Clone)]
pub struct Timers {
    path: PathBuf,
    /// Started in a private chat, with numbers below zero.
    unwritten: Arc<Mutex<Vec<Timer>>>,
}

impl Default for Timers {
    /// Returns the timers of this user, from the TalkOS data folder.
    fn default() -> Self {
        Self::at(stores::at("memory.db"))
    }
}

/// Returns the name that serde gives to a value, like "stopwatch". This way the
/// table has the same words as the messages to the window.
fn word<T: Serialize>(value: T) -> String {
    let word = serde_json::to_value(value).unwrap_or_default();
    word.as_str().unwrap_or_default().to_string()
}

/// Returns the timer in one row. A kind or state that is not known gives None
/// and no error, so that the other rows can still be read.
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
    // ============================================================================
    // Public API: All Timers
    // ============================================================================

    /// Returns the timers in the database at `path`. The file is made on first
    /// use.
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            unwritten: Arc::default(),
        }
    }

    /// Opens the database, makes the table if it is missing, and does `work`
    /// with it. Returns what the work returns, or the error as text.
    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let open = || {
            let db = Connection::open(&self.path)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            // SQLite overwrites deleted text with zeros, and does not only mark
            // it as free.
            db.pragma_update(None, "secure_delete", true)?;
            db.execute_batch(TABLE)?;
            work(&db)
        };
        open().map_err(|e: rusqlite::Error| e.to_string())
    }

    /// Returns the list of private timers, locked for this thread. If another
    /// thread crashed while it held the lock, the list is used as it is.
    fn unwritten(&self) -> std::sync::MutexGuard<'_, Vec<Timer>> {
        self.unwritten.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns the written timers that `which` selects, the end of an SQL
    /// query. Empty if there is no database or it can not be read.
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

    /// Returns everything that isn't over: what rings first, then timers by what
    /// is left, and stopwatches last.
    pub fn all(&self) -> Vec<Timer> {
        let mut all = self.some("where state != 'over'");
        all.extend(self.unwritten().iter().cloned());
        all.retain(|t| t.state != State::Over);
        let now = Local::now();
        // A list of values is sorted by the first one, then by the next. False
        // comes before true, so "is not ringing" puts the ringing ones first.
        all.sort_by_key(|t| {
            (
                t.state != State::Rings,
                t.kind == Kind::Stopwatch,
                t.shows(now),
            )
        });
        all
    }

    /// Returns the last one that ended or was stopped, or None. Private ones are
    /// not remembered.
    pub fn last_over(&self) -> Option<Timer> {
        self.some("where state = 'over' order by id desc limit 1")
            .pop()
    }

    /// Starts to keep a timer and returns it with its number.
    ///
    /// Without `written` it stays in memory only. The error is text.
    pub fn start(&self, mut timer: Timer, written: bool) -> Result<Timer, String> {
        if !written {
            let mut all = self.unwritten();
            // Numbers below zero never meet those of the database, which go up
            // from 1.
            timer.id = all.iter().map(|t| t.id).min().unwrap_or(0) - 1;
            all.push(timer.clone());
            return Ok(timer);
        }
        timer.id = self.with(|db| {
            write(db, None, &timer)?;
            let id = db.last_insert_rowid();
            // Forget those that ended long ago, so that the table stays small.
            db.execute(
                "DELETE FROM timers WHERE state = 'over' AND id <= ?1",
                [id - OVER_KEPT],
            )?;
            Ok(id)
        })?;
        Ok(timer)
    }

    /// Stores a timer as it is now, by its number. A private one that is over
    /// is forgotten.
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

    /// Lets `change` work on the timer with this number, and stores it.
    ///
    /// Returns the changed timer, or None if it is over, was never there or
    /// could not be stored.
    pub fn change(&self, id: i64, change: impl FnOnce(&mut Timer)) -> Option<Timer> {
        let mut timer = self.all().into_iter().find(|t| t.id == id)?;
        change(&mut timer);
        self.keep(&timer).ok()?;
        Some(timer)
    }

    /// Stops a timer. Returns it, or None if there is none with this number.
    pub fn stop(&self, id: i64) -> Option<Timer> {
        self.change(id, |t| t.state = State::Over)
    }

    /// Adds an alarm whose time has come, already ringing. Returns it with its
    /// number.
    pub fn ring(&self, name: &str) -> Result<Timer, String> {
        let mut alarm = Timer::new(Kind::Alarm, name, Duration::zero());
        alarm.state = State::Rings;
        self.start(alarm, true)
    }

    /// Moves every timer on to the state it should have at `now`. Called again and
    /// again.
    ///
    /// What ended rings, and what rang for a long time is over. Returns what
    /// happened since the last call, so each timer is reported once.
    pub fn look(&self, now: DateTime<Local>) -> Vec<Event> {
        let mut events = Vec::new();
        for mut timer in self.all() {
            let Some(ends) = timer.ends() else {
                continue;
            };
            match timer.state {
                // The order matters: one that ended long ago would also fit the
                // next line, and must not ring.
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

/// Writes a timer into the table. With an `id` it takes the place of that row,
/// and with None it gets a new number.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns timers in a temporary folder. The folder is deleted when the
    /// first value goes out of use, so the test has to hold on to it.
    fn here() -> (tempfile::TempDir, Timers) {
        let folder = tempfile::tempdir().unwrap();
        let timers = Timers::at(folder.path().join("memory.db"));
        (folder, timers)
    }

    /// A timer rings once when it ends, also for a program that started later,
    /// and stops when nobody comes.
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

    /// A timer that ended hours ago is reported as missed and does not ring.
    #[test]
    fn what_ended_while_the_computer_was_off_makes_no_noise() {
        let (_folder, timers) = here();
        let tea = Timer::new(Kind::Timer, "tea", Duration::minutes(4));
        timers.start(tea, true).unwrap();
        let events = timers.look(Local::now() + Duration::hours(3));
        assert!(matches!(&events[..], [Event::Missed(t)] if t.name == "tea"));
        assert!(timers.all().is_empty());
    }

    /// A paused timer keeps its time, time can be added and taken off, and a
    /// stopwatch leaves out the pause.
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

    /// A timer from a private chat works without a database being made, and is
    /// gone after it was stopped.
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

// END OF FILE
