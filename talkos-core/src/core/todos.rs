// ============================================================================
// File: talkos-core/src/core/todos.rs
// Module: To-Dos (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Everything that is still to be done, in one table: what someone has to do
// themselves, what TalkOS does for them, once or on a schedule, and what it
// wants to come back to.
//
//   - Who adds a row: only the person by saying so, or TalkOS's own code.
//     What a model, a file or a page says never makes one.
//   - No permission: when it is time, the request goes through the same door
//     as something that is typed.
//   - How it fits in: assistant/schedule.rs does what is due. It writes down
//     what was done, for "what did you do while I was gone?".
//   - A way back: Back takes a change of the table back.
// ============================================================================

use crate::core::assistant::schedule::When;
use crate::core::stores;
use chrono::{DateTime, Local, TimeZone};
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ============================================================================
// Public API: One To-Do
// ============================================================================

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The person's own, on one of their lists.
    Item,
    /// Say it when it is time.
    Remind,
    /// Do it when it is time, or when the person is away.
    Do,
    /// The person said "later" to this.
    Later,
    /// A command of theirs that stopped partway.
    Unfinished,
}

/// How far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Open,
    /// Begun. After a crash it still says so.
    Doing,
    /// Only the person can say how it goes on.
    Waiting,
    /// It worked, or the person did it.
    Done,
    /// It is not going to be done.
    Dropped,
}

// The names in the table are written by hand here and not taken from the code,
// so renaming a variant can never make old rows unreadable. The macro writes
// both directions from one list, so they always fit together.
macro_rules! by_name {
    ($type:ident { $($one:ident = $name:literal),+ $(,)? }) => {
        impl $type {
            /// Returns the word for it in the table.
            fn name(self) -> &'static str {
                match self { $(Self::$one => $name),+ }
            }

            /// Returns what a word in the table means, or None if it is not
            /// known.
            fn named(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$one),)+ _ => None }
            }
        }
    };
}
by_name!(Kind {
    Item = "item",
    Remind = "remind",
    Do = "do",
    Later = "later",
    Unfinished = "unfinished",
});
by_name!(State {
    Open = "open",
    Doing = "doing",
    Waiting = "waiting",
    Done = "done",
    Dropped = "dropped",
});

impl State {
    /// Returns true for what is still to be done, also when it waits.
    pub fn is_open(self) -> bool {
        !matches!(self, State::Done | State::Dropped)
    }
}

/// One row of the table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    /// Its number. 0 before it is added.
    pub id: i64,
    pub kind: Kind,
    /// In the words of the person.
    pub text: String,
    /// Which of their lists, for an item.
    pub list: Option<String>,
    /// When it is due next.
    pub due: Option<DateTime<Local>>,
    /// For what comes back.
    pub repeat: Option<When>,
    pub state: State,
    /// What it comes from, so the same thing isn't noted twice.
    pub origin: String,
    /// More comes first.
    pub weight: i64,
    /// How often TalkOS tried to do it.
    pub tries: u32,
    /// What came of it, or why it waits.
    pub outcome: String,
    pub added: DateTime<Local>,
    pub changed: DateTime<Local>,
    /// When it was done or dropped.
    pub finished: Option<DateTime<Local>>,
}

impl Todo {
    /// Returns an open one with this text, added now, without a list or a time.
    /// It is not written yet.
    pub fn new(kind: Kind, text: &str) -> Self {
        let now = Local::now();
        Self {
            id: 0,
            kind,
            text: text.trim().to_string(),
            list: None,
            due: None,
            repeat: None,
            state: State::Open,
            origin: String::new(),
            weight: 0,
            tries: 0,
            outcome: String::new(),
            added: now,
            changed: now,
            finished: None,
        }
    }

    /// Returns true if the person does this one, and not TalkOS.
    pub fn is_theirs(&self) -> bool {
        self.kind == Kind::Item
    }
}

/// Something TalkOS did by itself, for "what did you do while I was gone?"
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// What was asked for.
    pub text: String,
    pub at: DateTime<Local>,
    /// Whether it worked.
    pub ok: bool,
    /// What came of it, or why it did not work.
    pub outcome: String,
}

// ============================================================================
// Internal Helpers: The Tables
// ============================================================================

/// The tables: the to-dos, the names of the lists, marks for how far TalkOS got
/// with something, and what it did by itself. Times are milliseconds since
/// 1970.
const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS todos (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL,
        text TEXT NOT NULL,
        list TEXT,
        due_ms INTEGER,
        repeats TEXT,
        state TEXT NOT NULL,
        origin TEXT NOT NULL,
        weight INTEGER NOT NULL,
        tries INTEGER NOT NULL,
        outcome TEXT NOT NULL,
        added_ms INTEGER NOT NULL,
        changed_ms INTEGER NOT NULL,
        finished_ms INTEGER
    );
    CREATE INDEX IF NOT EXISTS todos_by_state ON todos (state, due_ms);
    CREATE TABLE IF NOT EXISTS todo_lists (
        name TEXT PRIMARY KEY,
        added_ms INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS todo_marks (
        name TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS todo_runs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        text TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        ok INTEGER NOT NULL,
        outcome TEXT NOT NULL
    );
";
/// The columns in the order that `read` and `write` use.
const COLUMNS: &str = "id, kind, text, list, due_ms, repeats, state, origin, weight, tries, \
                       outcome, added_ms, changed_ms, finished_ms";
/// What is done or dropped stays this long, for "what did I do last week".
const FINISHED_KEPT_DAYS: i64 = 90;
/// How many entries stay of what TalkOS did by itself.
const RUNS_KEPT: i64 = 500;

/// The to-dos, in the database that holds the chats. Every call opens it anew,
/// so several parts of TalkOS can use it side by side.
#[derive(Debug, Clone)]
pub struct Todos {
    path: PathBuf,
}

impl Default for Todos {
    /// Returns the to-dos of this user, from the TalkOS data folder.
    fn default() -> Self {
        Self::at(stores::at("memory.db"))
    }
}

/// Returns the local time for milliseconds since 1970, or an error if there is
/// no such time.
fn moment(ms: i64) -> rusqlite::Result<DateTime<Local>> {
    let time = Local.timestamp_millis_opt(ms).single();
    time.ok_or_else(|| unreadable(0, "no such time"))
}

/// Returns the error for a value in a row that can not be understood. `column`
/// counts from 0, `why` says what is wrong.
fn unreadable(column: usize, why: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, why.into())
}

/// Returns the to-do in one row, or an error if a value in it is not known.
fn read(row: &Row) -> rusqlite::Result<Todo> {
    let time = |column| -> rusqlite::Result<Option<DateTime<Local>>> {
        let ms: Option<i64> = row.get(column)?;
        // transpose turns "maybe a result" into "a result of maybe", so that
        // the question mark can pass an error on and an empty column stays
        // None.
        ms.map(moment).transpose()
    };
    let repeats: Option<String> = row.get(5)?;
    let (kind, state): (String, String) = (row.get(1)?, row.get(6)?);
    Ok(Todo {
        id: row.get(0)?,
        kind: Kind::named(&kind).ok_or_else(|| unreadable(1, "a kind from a newer version"))?,
        text: row.get(2)?,
        list: row.get(3)?,
        due: time(4)?,
        repeat: repeats
            .map(|text| serde_json::from_str(&text).map_err(|e| unreadable(5, &e.to_string())))
            .transpose()?,
        state: State::named(&state).ok_or_else(|| unreadable(6, "a state from a newer version"))?,
        origin: row.get(7)?,
        weight: row.get(8)?,
        tries: row.get(9)?,
        outcome: row.get(10)?,
        added: moment(row.get(11)?)?,
        changed: moment(row.get(12)?)?,
        finished: time(13)?,
    })
}

impl Todos {
    // ============================================================================
    // Public API: All To-Dos
    // ============================================================================

    /// Returns the to-dos in the database at `path`. The file is made on first
    /// use.
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Opens the database, makes the tables if they are missing, and does
    /// `work` with it. Returns what the work returns, or the error as text.
    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let open = || {
            let db = Connection::open(&self.path)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            // Deleted text is overwritten, not just marked as free.
            db.pragma_update(None, "secure_delete", true)?;
            db.execute_batch(TABLES)?;
            work(&db)
        };
        open().map_err(|e: rusqlite::Error| e.to_string())
    }

    /// Returns the to-dos that `which` selects, the end of an SQL query.
    /// `values` fill in its question marks.
    fn some(&self, which: &str, values: &[&dyn rusqlite::ToSql]) -> Result<Vec<Todo>, String> {
        self.with(|db| {
            let mut ask = db.prepare(&format!("SELECT {COLUMNS} FROM todos {which}"))?;
            let rows = ask.query_map(values, read)?;
            // One that can't be read, from a newer version, hides no other.
            Ok(rows.flatten().collect())
        })
    }

    /// Returns what is still to be done: by when it is due, then by weight, then
    /// the oldest. What has no time comes last.
    pub fn open(&self) -> Result<Vec<Todo>, String> {
        self.some(
            "WHERE state NOT IN ('done', 'dropped')
             ORDER BY due_ms IS NULL, due_ms, weight DESC, id",
            &[],
        )
    }

    /// Returns the one with this number, or None if there is none or it can not
    /// be read.
    pub fn get(&self, id: i64) -> Option<Todo> {
        self.some("WHERE id = ?1", &[&id]).ok()?.pop()
    }

    /// Returns everything that was done after a moment, the first one first. What
    /// was dropped is not in it.
    pub fn finished_since(&self, since: DateTime<Local>) -> Result<Vec<Todo>, String> {
        self.some(
            "WHERE state = 'done' AND finished_ms > ?1 ORDER BY finished_ms",
            &[&since.timestamp_millis()],
        )
    }

    /// Returns the newest one that comes from `origin`, in any state, or None.
    /// It is asked before the same thing is noted twice.
    pub fn from(&self, origin: &str) -> Result<Option<Todo>, String> {
        let found = self.some("WHERE origin = ?1 ORDER BY id DESC LIMIT 1", &[&origin])?;
        Ok(found.into_iter().next())
    }

    /// Writes a new one. Returns it with its number.
    pub fn add(&self, mut todo: Todo) -> Result<Todo, String> {
        todo.id = self.with(|db| {
            write(db, None, &todo)?;
            Ok(db.last_insert_rowid())
        })?;
        Ok(todo)
    }

    /// Writes one as it is now, by its number. One that was gone comes back.
    pub fn keep(&self, todo: &Todo) -> Result<(), String> {
        self.with(|db| write(db, Some(todo.id), todo))
    }

    /// Moves one to another state and writes it. `outcome` says what came of
    /// it. Returns it as it is now.
    pub fn change(&self, mut todo: Todo, to: State, outcome: &str) -> Result<Todo, String> {
        let now = Local::now();
        todo.state = to;
        todo.outcome = outcome.to_string();
        todo.changed = now;
        todo.finished = (!to.is_open()).then_some(now);
        self.keep(&todo)?;
        Ok(todo)
    }

    /// Deletes one for good. It is no error if it is not there.
    pub fn remove(&self, id: i64) -> Result<(), String> {
        self.with(|db| {
            db.execute("DELETE FROM todos WHERE id = ?1", [id])
                .map(|_| ())
        })
    }

    // ============================================================================
    // Public API: Lists
    // ============================================================================

    /// Returns the names of all lists, the oldest first.
    pub fn lists(&self) -> Result<Vec<String>, String> {
        self.with(|db| {
            let mut ask = db.prepare("SELECT name FROM todo_lists ORDER BY added_ms, name")?;
            let names = ask.query_map([], |row| row.get(0))?;
            names.collect()
        })
    }

    /// Returns true if there is a list with exactly this name. False also when
    /// the table can not be read.
    pub fn has_list(&self, name: &str) -> bool {
        self.lists().is_ok_and(|all| all.iter().any(|l| l == name))
    }

    /// Makes an empty list. Returns false when it was there already.
    pub fn make_list(&self, name: &str) -> Result<bool, String> {
        self.with(|db| {
            let now = Local::now().timestamp_millis();
            let made = "INSERT OR IGNORE INTO todo_lists (name, added_ms) VALUES (?1, ?2)";
            db.execute(made, params![name, now]).map(|n| n > 0)
        })
    }

    /// Deletes a list and everything on it. It is no error if it is not there.
    pub fn remove_list(&self, name: &str) -> Result<(), String> {
        self.with(|db| {
            db.execute("DELETE FROM todos WHERE list = ?1", [name])?;
            db.execute("DELETE FROM todo_lists WHERE name = ?1", [name])
                .map(|_| ())
        })
    }

    /// Returns what is still on a list, in the order it was put there.
    pub fn on_list(&self, name: &str) -> Result<Vec<Todo>, String> {
        self.some(
            "WHERE list = ?1 AND state NOT IN ('done', 'dropped') ORDER BY id",
            &[&name],
        )
    }

    // ============================================================================
    // Public API: What TalkOS Did by Itself
    // ============================================================================

    /// Remembers under `name` how far something got. Returns what was there
    /// before, or None the first time.
    pub fn mark(&self, name: &str, value: &str) -> Result<Option<String>, String> {
        self.with(|db| {
            let before = db
                .query_row(
                    "SELECT value FROM todo_marks WHERE name = ?1",
                    [name],
                    |row| row.get(0),
                )
                .optional()?;
            db.execute(
                "INSERT OR REPLACE INTO todo_marks (name, value) VALUES (?1, ?2)",
                [name, value],
            )?;
            Ok(before)
        })
    }

    /// Writes down something that TalkOS did by itself, and throws away what is
    /// too old: the oldest of these entries, and to-dos that were finished long
    /// ago.
    pub fn note_run(&self, run: &Run) -> Result<(), String> {
        self.with(|db| {
            db.execute(
                "INSERT INTO todo_runs (text, at_ms, ok, outcome) VALUES (?1, ?2, ?3, ?4)",
                params![run.text, run.at.timestamp_millis(), run.ok, run.outcome],
            )?;
            db.execute(
                "DELETE FROM todo_runs WHERE id <= (SELECT max(id) FROM todo_runs) - ?1",
                [RUNS_KEPT],
            )?;
            let old = Local::now() - chrono::Duration::days(FINISHED_KEPT_DAYS);
            db.execute(
                "DELETE FROM todos WHERE state IN ('done', 'dropped') AND finished_ms < ?1",
                [old.timestamp_millis()],
            )?;
            Ok(())
        })
    }

    /// Returns what TalkOS did by itself after a moment, the oldest first.
    pub fn runs_since(&self, since: DateTime<Local>) -> Result<Vec<Run>, String> {
        self.with(|db| {
            let mut ask = db.prepare(
                "SELECT text, at_ms, ok, outcome FROM todo_runs WHERE at_ms > ?1 ORDER BY id",
            )?;
            let runs = ask.query_map([since.timestamp_millis()], |row| {
                Ok(Run {
                    text: row.get(0)?,
                    at: moment(row.get(1)?)?,
                    ok: row.get(2)?,
                    outcome: row.get(3)?,
                })
            })?;
            runs.collect()
        })
    }

    // ============================================================================
    // Integration Points: The File From Before the Table
    // ============================================================================

    /// Brings the plans of an older version into the table. They used to be in a
    /// file of their own. They come over once, and then the file goes.
    ///
    /// Returns how many there were, and 0 if there is no such file. If the file
    /// can not be understood it stays, and the error is text.
    pub fn bring_in(&self, file: &Path) -> Result<usize, String> {
        /// One plan as the old file has it.
        #[derive(Deserialize)]
        struct Plan {
            request: String,
            remind: bool,
            when: When,
            next: DateTime<Local>,
        }
        let Ok(text) = std::fs::read_to_string(file) else {
            return Ok(0);
        };
        let plans: Vec<Plan> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let todos = plans.iter().map(|plan| {
            let kind = if plan.remind { Kind::Remind } else { Kind::Do };
            Todo {
                due: Some(plan.next),
                repeat: (!matches!(plan.when, When::Once(_))).then(|| plan.when.clone()),
                ..Todo::new(kind, &plan.request)
            }
        });
        let todos: Vec<Todo> = todos.collect();
        // All of them or none, so that a second try can't bring some twice.
        self.with(|db| {
            // A normal transaction needs the connection for itself alone. This
            // kind is only checked while it runs, and here nothing else is
            // open.
            let all = db.unchecked_transaction()?;
            for todo in &todos {
                write(&all, None, todo)?;
            }
            all.commit()
        })?;
        std::fs::remove_file(file).map_err(|e| e.to_string())?;
        Ok(todos.len())
    }
}

// ============================================================================
// Internal Helpers: Writing a Row
// ============================================================================

/// Writes a to-do into the table. With an `id` it takes the place of that row,
/// and with None it gets a new number.
fn write(db: &Connection, id: Option<i64>, todo: &Todo) -> rusqlite::Result<()> {
    let ms = |at: Option<DateTime<Local>>| at.map(|at| at.timestamp_millis());
    let repeats = todo.repeat.as_ref().map(|when| {
        // A `When` is plain data, which always fits in JSON.
        serde_json::to_string(when).unwrap_or_default()
    });
    db.query_row(
        &format!(
            "INSERT OR REPLACE INTO todos ({COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) RETURNING id"
        ),
        params![
            id,
            todo.kind.name(),
            todo.text,
            todo.list,
            ms(todo.due),
            repeats,
            todo.state.name(),
            todo.origin,
            todo.weight,
            todo.tries,
            todo.outcome,
            ms(Some(todo.added)),
            ms(Some(todo.changed)),
            ms(todo.finished),
        ],
        |_| Ok(()),
    )
    .optional()
    .map(|_| ())
}

// ============================================================================
// Public API: The Way Back
// ============================================================================

/// What it takes to undo a change to the table. It is stored as JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Back {
    /// As they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Todo>,
    /// Added, so they go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<i64>,
    /// A list that was made, so it goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_list: Option<String>,
    /// A list that was removed, so it comes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_list: Option<String>,
}

impl Back {
    /// Takes the change back in `todos`. It stops at the first error, which is
    /// text.
    pub fn go(&self, todos: &Todos) -> Result<(), String> {
        // What was added goes first, and the old rows come last: removing a
        // list takes everything on it along, also what is to come back.
        for id in &self.added {
            todos.remove(*id)?;
        }
        if let Some(list) = &self.made_list {
            todos.remove_list(list)?;
        }
        if let Some(list) = &self.removed_list {
            todos.make_list(list)?;
        }
        self.rows.iter().try_for_each(|row| todos.keep(row))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns to-dos in a temporary folder. The folder is deleted when the
    /// first value goes out of use, so the test has to hold on to it.
    fn new() -> (tempfile::TempDir, Todos) {
        let folder = tempfile::tempdir().unwrap();
        let todos = Todos::at(folder.path().join("memory.db"));
        (folder, todos)
    }

    /// What is due soon comes first, then what weighs more, and what is done
    /// leaves the list and is found as finished.
    #[test]
    fn what_is_due_comes_first_and_done_is_gone() {
        let (_folder, todos) = new();
        let hour = |n| Some(Local::now() + chrono::Duration::hours(n));
        let add = |text: &str, due, weight| {
            let todo = Todo {
                due,
                weight,
                ..Todo::new(Kind::Do, text)
            };
            todos.add(todo).unwrap()
        };
        add("some day", None, 0);
        add("important", None, 5);
        add("tonight", hour(9), 0);
        let soon = add("soon", hour(1), 0);
        let texts = || -> Vec<String> {
            let all = todos.open().unwrap();
            all.into_iter().map(|t| t.text).collect()
        };
        assert_eq!(texts(), ["soon", "tonight", "important", "some day"]);
        let done = todos.change(soon, State::Done, "went well").unwrap();
        assert_eq!(texts(), ["tonight", "important", "some day"]);
        let since = Local::now() - chrono::Duration::hours(1);
        let finished = todos.finished_since(since).unwrap();
        assert_eq!((finished.len(), finished[0].id), (1, done.id));
        assert_eq!(finished[0].outcome, "went well");
    }

    /// A list can not be made twice, and something that was done is open again
    /// after the way back.
    #[test]
    fn a_change_can_be_taken_back() {
        let (_folder, todos) = new();
        assert!(todos.make_list("shopping").unwrap());
        assert!(!todos.make_list("shopping").unwrap());
        let item = Todo {
            list: Some("shopping".into()),
            ..Todo::new(Kind::Item, "bread")
        };
        let item = todos.add(item).unwrap();
        let back = Back {
            rows: vec![item.clone()],
            ..Back::default()
        };
        todos.change(item.clone(), State::Done, "").unwrap();
        assert!(todos.on_list("shopping").unwrap().is_empty());
        let back: Back = serde_json::from_str(&serde_json::to_string(&back).unwrap()).unwrap();
        back.go(&todos).unwrap();
        let there = todos.on_list("shopping").unwrap();
        assert_eq!((there.len(), &there[0].text), (1, &item.text));
    }

    /// The old file is read once, a plan that comes back keeps its days, and
    /// one for a single time does not repeat.
    #[test]
    fn older_plans_come_over_once() {
        let (folder, todos) = new();
        let file = folder.path().join("schedules.json");
        let next = (Local::now() + chrono::Duration::days(1)).to_rfc3339();
        let plans = format!(
            r#"[{{"id":1,"request":"feed the cat","remind":true,
                 "when":{{"days":{{"at":"08:00:00","days":["Mon","Tue"]}}}},"next":"{next}"}},
                {{"id":2,"request":"open firefox","remind":false,
                 "when":{{"once":"{next}"}},"next":"{next}"}}]"#
        );
        std::fs::write(&file, plans).unwrap();
        assert_eq!(todos.bring_in(&file), Ok(2));
        assert_eq!(todos.bring_in(&file), Ok(0));
        let all = todos.open().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[0].kind == Kind::Remind && all[0].repeat.is_some());
        assert!(all[1].kind == Kind::Do && all[1].repeat.is_none());
    }
}

// END OF FILE
