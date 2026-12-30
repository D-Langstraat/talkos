// ============================================================================
// File: talkos-core/src/core/busy.rs
// Module: Busy Minutes (record)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows which programs kept this computer busy, also a while ago.
//
//   - Why: "why was it so slow this morning?" can't be answered by looking
//     now. So TalkOS looks once a minute, and writes down only the minutes
//     that were busy.
//   - What is kept: when, which program, and how much of the processor or the
//     memory it had. Never what was open in it.
//   - Where: a table in the database of core/system_record.rs, on this
//     computer. Minutes older than two weeks are deleted when a new busy one
//     is written.
//   - How: everything is read from /proc. What a program did is the difference
//     between two looks.
// ============================================================================

use chrono::{DateTime, Local, TimeDelta, TimeZone};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

/// How long a busy minute is remembered.
const KEPT: TimeDelta = TimeDelta::days(14);
/// The clock that the kernel counts a program's work with, per second.
const TICKS: f64 = 100.0;
/// This part of the whole processor in use makes a minute busy.
const ALL_BUSY: f64 = 0.5;
/// The part of one core that makes a single program busy.
const ONE_BUSY: f64 = 0.9;
/// With less of the memory left than this, everything gets slow.
const TIGHT: f64 = 0.08;
/// Less than this of a core is nothing to talk about.
const WORTH_IT: f64 = 0.25;

/// The table with one row for each program in a busy minute. `of_all` is the
/// part of the whole processor from 0 to 1, `kb` the memory, and `tight` is 1
/// when the memory was nearly full.
pub(super) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS busy (
        at_ms INTEGER NOT NULL,
        program TEXT NOT NULL,
        unit TEXT NOT NULL,
        cores REAL NOT NULL,
        of_all REAL NOT NULL,
        kb INTEGER NOT NULL,
        tight INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS busy_by_time ON busy (at_ms);
";

/// One process as it is right now.
///
/// `ticks` is the processor time since it started, and `kb` the memory it has.
struct Process {
    program: String,
    unit: String,
    ticks: u64,
    kb: u64,
}

/// Everything that runs, at one moment.
///
/// The key of `all` is the process id together with the start time, because
/// the system uses the id of a program that ended again for a new one.
pub struct Look {
    at: Instant,
    all: HashMap<(u32, u64), Process>,
    total_kb: u64,
    free_kb: u64,
    cores: f64,
}

/// What one program had of the computer between two looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub program: String,
    /// The group it runs in, which tells which app it belongs to.
    pub unit: String,
    /// How many cores it kept busy.
    pub cores: f64,
    pub kb: u64,
}

/// A program in one busy minute.
#[derive(Debug, Clone, PartialEq)]
pub struct Minute {
    pub at: DateTime<Local>,
    pub share: Share,
    /// How much of the whole processor it had, from 0 to 1.
    pub of_all: f64,
    /// The memory was nearly full.
    pub tight: bool,
}

/// Reads one line of /proc/PID/stat and returns the name, the processor time
/// in ticks and the start time. None if the line is not of that kind.
///
/// The line is like `1234 (Web Content) S 1 ...`. A name may hold anything,
/// also brackets, so it ends at the last bracket of the line.
fn read_stat(line: &str) -> Option<(String, u64, u64)> {
    let (from, to) = (line.find('(')?, line.rfind(')')?);
    let rest: Vec<&str> = line.get(to + 1..)?.split_whitespace().collect();
    // `rest` starts at the third field of the line. So 11 and 12 are the time
    // in the program and in the kernel for it (fields 14 and 15), and 19 is the
    // start time (field 22).
    let number = |i: usize| rest.get(i)?.parse::<u64>().ok();
    let ticks = number(11)? + number(12)?;
    Some((line.get(from + 1..to)?.to_string(), ticks, number(19)?))
}

// ============================================================================
// Public API: Taking a Look
// ============================================================================

impl Look {
    /// Looks at everything that runs right now and returns it.
    ///
    /// `proc` is `/proc` everywhere but in tests. A process that ends while it is
    /// read is left out.
    pub fn take(proc: &Path) -> Self {
        let words = |path: &Path| fs::read_to_string(path).unwrap_or_default();
        let mut all = HashMap::new();
        for entry in fs::read_dir(proc).into_iter().flatten().flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let at = entry.path();
            let Some((program, ticks, started)) = read_stat(&words(&at.join("stat"))) else {
                continue;
            };
            let pages = words(&at.join("statm"));
            let pages = pages.split_whitespace().nth(1);
            // The second number in statm is the memory in use, in pages of 4
            // kB.
            let kb = pages.and_then(|p| p.parse::<u64>().ok()).unwrap_or(0) * 4;
            // The kernel's own have no size.
            if kb == 0 {
                continue;
            }
            let unit = words(&at.join("cgroup"));
            let unit = unit.lines().last().unwrap_or_default();
            let unit = unit.rsplit("::").next().unwrap_or(unit).to_string();
            let process = Process {
                program,
                unit,
                ticks,
                kb,
            };
            all.insert((pid, started), process);
        }
        let memory = words(&proc.join("meminfo"));
        let of = |name: &str| -> u64 {
            let line = memory.lines().find_map(|l| l.strip_prefix(name));
            line.and_then(|l| l.split_whitespace().find_map(|w| w.parse().ok()))
                .unwrap_or(0)
        };
        let cores = words(&proc.join("stat"));
        // One line for each core: "cpu0", "cpu1". The line "cpu " is all of
        // them.
        let cores = cores
            .lines()
            .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
            .count();
        Self {
            at: Instant::now(),
            all,
            total_kb: of("MemTotal:"),
            free_kb: of("MemAvailable:"),
            cores: cores.max(1) as f64,
        }
    }

    /// Returns the memory that programs can still get, in kB.
    pub fn free_kb(&self) -> u64 {
        self.free_kb
    }

    /// Returns the whole memory of this computer, in kB.
    pub fn total_kb(&self) -> u64 {
        self.total_kb
    }

    /// Returns the number of cores, at least 1.
    pub fn cores(&self) -> f64 {
        self.cores
    }

    /// Returns whether the memory was nearly full. False if its size is not
    /// known.
    fn is_tight(&self) -> bool {
        self.total_kb > 0 && (self.free_kb as f64) < self.total_kb as f64 * TIGHT
    }

    /// What each program did since an earlier look, the hardest worker first.
    ///
    /// Looks that are very close together count as 0.05 seconds apart, so
    /// nothing is divided by zero.
    pub fn since(&self, before: &Look) -> Vec<Share> {
        let seconds = self.at.duration_since(before.at).as_secs_f64();
        self.shares(before, seconds.max(0.05))
    }

    /// Does the work of `since` for a given number of seconds. Tests use it to
    /// say that a minute went by without waiting for one.
    fn shares(&self, before: &Look, seconds: f64) -> Vec<Share> {
        let mut found: HashMap<(&str, &str), Share> = HashMap::new();
        let mut most: HashMap<(&str, &str), f64> = HashMap::new();
        for (id, now) in &self.all {
            // A process that wasn't there before did all of its work since
            // then.
            let did = now
                .ticks
                .saturating_sub(before.all.get(id).map_or(0, |then| then.ticks));
            let cores = did as f64 / TICKS / seconds;
            // One app is many processes in one group. A terminal is a group
            // too, and there each program counts for itself.
            let mixed = ["vte-spawn", "session-", "init.scope"]
                .iter()
                .any(|part| now.unit.rsplit('/').next().unwrap_or("").contains(part));
            let of_one = now.unit.ends_with(".scope") || now.unit.ends_with(".service");
            let key = match of_one && !mixed {
                true => (now.unit.as_str(), ""),
                false => (now.unit.as_str(), now.program.as_str()),
            };
            let share = found.entry(key).or_insert_with(|| Share {
                program: now.program.clone(),
                unit: now.unit.clone(),
                cores: 0.0,
                kb: 0,
            });
            share.cores += cores;
            share.kb += now.kb;
            // It is called after the part that does the most.
            let most = most.entry(key).or_insert(-1.0);
            let same = cores == *most && now.program < share.program;
            if cores > *most || same {
                *most = cores;
                share.program.clone_from(&now.program);
            }
        }
        let mut all: Vec<Share> = found.into_values().collect();
        all.sort_by(|a, b| {
            b.cores
                .total_cmp(&a.cores)
                .then(b.kb.cmp(&a.kb))
                .then(a.unit.cmp(&b.unit))
        });
        all
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Picks what of a minute is worth writing down. Nothing, most of the time.
///
/// Returns the programs, and whether it is because of the memory. With a full
/// memory it is the two that have the most of it, otherwise up to three that
/// worked the hardest.
fn worth_it(look: &Look, shares: &[Share]) -> (Vec<Share>, bool) {
    if look.is_tight() {
        let mut big = shares.to_vec();
        big.sort_by_key(|share| std::cmp::Reverse(share.kb));
        big.truncate(2);
        return (big, true);
    }
    let all: f64 = shares.iter().map(|s| s.cores).sum();
    let one = shares.first().map_or(0.0, |s| s.cores);
    if all < look.cores * ALL_BUSY && one < ONE_BUSY {
        return (Vec::new(), false);
    }
    let hard = shares.iter().filter(|s| s.cores >= WORTH_IT);
    (hard.take(3).cloned().collect(), false)
}

// ============================================================================
// Integration Points
// ============================================================================

/// Writes the busy programs of one minute into the database and returns how
/// many there were.
///
/// `shares` is what `Look::since` gave for `look`. When something is written,
/// the rows older than KEPT are deleted too.
pub(super) fn write(
    conn: &Connection,
    at: DateTime<Local>,
    look: &Look,
    shares: &[Share],
) -> rusqlite::Result<usize> {
    let (shares, tight) = worth_it(look, shares);
    for share in &shares {
        conn.execute(
            "INSERT INTO busy (at_ms, program, unit, cores, of_all, kb, tight)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                at.timestamp_millis(),
                share.program,
                share.unit,
                share.cores,
                (share.cores / look.cores).min(1.0),
                share.kb as i64,
                tight
            ],
        )?;
    }
    if !shares.is_empty() {
        let old = (at - KEPT).timestamp_millis();
        conn.execute("DELETE FROM busy WHERE at_ms < ?1", params![old])?;
    }
    Ok(shares.len())
}

/// Reads the busy minutes between two moments, the oldest first, and in one
/// minute the hardest worker first.
pub(super) fn between(
    conn: &Connection,
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> rusqlite::Result<Vec<Minute>> {
    let mut ask = conn.prepare(
        "SELECT at_ms, program, unit, cores, of_all, kb, tight FROM busy
         WHERE at_ms BETWEEN ?1 AND ?2 ORDER BY at_ms, cores DESC",
    )?;
    let rows = ask.query_map(
        params![from.timestamp_millis(), to.timestamp_millis()],
        |row| {
            let at = Local.timestamp_millis_opt(row.get(0)?).single();
            Ok(Minute {
                at: at.unwrap_or(from),
                share: Share {
                    program: row.get(1)?,
                    unit: row.get(2)?,
                    cores: row.get(3)?,
                    kb: row.get::<_, i64>(5)?.unsigned_abs(),
                },
                of_all: row.get(4)?,
                tight: row.get(6)?,
            })
        },
    )?;
    rows.collect()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the files of one made-up process below `proc`. `ticks` is its
    /// processor time and `mb` its memory.
    fn process(proc: &Path, pid: u32, name: &str, unit: &str, ticks: u64, mb: u64) {
        let at = proc.join(pid.to_string());
        fs::create_dir_all(&at).unwrap();
        let zeros = "0 ".repeat(10);
        let stat = format!("{pid} ({name}) S {zeros}{ticks} 0 0 0 20 0 1 0 {pid}00 1 1");
        fs::write(at.join("stat"), stat).unwrap();
        fs::write(at.join("statm"), format!("1 {} 1", mb * 256)).unwrap();
        fs::write(at.join("cgroup"), format!("0::{unit}\n")).unwrap();
    }

    /// A program whose name has brackets and spaces in it is read right.
    #[test]
    fn a_name_may_hold_brackets() {
        let line = format!("7 (a) b) c) S {}30 12 0 0 20 0 1 0 555 1", "0 ".repeat(10));
        assert_eq!(read_stat(&line), Some(("a) b) c".into(), 42, 555)));
        assert_eq!(read_stat("nothing"), None);
    }

    /// Only the work between two looks counts, a group of processes is one app,
    /// and quiet minutes are not written down.
    #[test]
    fn what_worked_since_then_counts_and_not_what_worked_before() {
        let dir = tempfile::tempdir().unwrap();
        let proc = dir.path();
        fs::write(
            proc.join("stat"),
            "cpu  1\ncpu0 1\ncpu1 1\ncpu2 1\ncpu3 1\n",
        )
        .unwrap();
        let memory = |free: u64| format!("MemTotal: 8000000 kB\nMemAvailable: {free} kB\n");
        fs::write(proc.join("meminfo"), memory(4_000_000)).unwrap();
        let fox = "/user.slice/app.slice/snap.firefox.firefox-1a.scope";
        let shell = "/user.slice/app.slice/vte-spawn-12.scope";
        process(
            proc,
            10,
            "backup",
            "/system.slice/backup.service",
            900_000,
            50,
        );
        process(proc, 20, "firefox", fox, 100, 300);
        process(proc, 21, "Web Content", fox, 100, 500);
        process(proc, 30, "bash", shell, 5, 10);
        let before = Look::take(proc);
        // A minute later.
        process(proc, 20, "firefox", fox, 1_300, 300);
        process(proc, 21, "Web Content", fox, 12_100, 500);
        process(proc, 31, "rustc", shell, 3_000, 700);
        let now = Look::take(proc);
        let shares = now.shares(&before, 60.0);
        let first = &shares[0];
        assert_eq!(
            (first.program.as_str(), first.kb),
            ("Web Content", 800 * 1024)
        );
        assert!((first.cores - 2.2).abs() < 0.01, "{first:?}");
        assert_eq!(shares[1].program, "rustc");
        let backup = shares.iter().find(|s| s.program == "backup").unwrap();
        assert_eq!(backup.cores, 0.0);

        let (kept, tight) = worth_it(&now, &shares);
        assert_eq!((kept.len(), tight), (2, false));
        // Nobody needs to know that nothing happened.
        assert!(worth_it(&now, &now.shares(&now, 60.0)).0.is_empty());
        fs::write(proc.join("meminfo"), memory(300_000)).unwrap();
        let full = Look::take(proc);
        let (kept, tight) = worth_it(&full, &full.shares(&now, 60.0));
        assert!(tight);
        assert_eq!(kept[0].kb, 800 * 1024);
    }
}

// END OF FILE
