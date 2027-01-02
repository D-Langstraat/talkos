// ============================================================================
// File: talkos-core/src/core/exec/one_bar.rs
// Module: One Bar (progress of a job)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works out how full the bar is that people see while a job runs.
//
//   - A bar that stands at the end while somebody still waits is worse than
//     one that finishes early. So a job of several commands has one bar and
//     not one for each, every command leaves room for what comes after its
//     last number, and the bar is a little behind on purpose.
//   - The bar of a job never goes back.
//   - How far a command really is stays with `runner::Live::share`.
//   - Limit: there is one job at a time in this program, and one bar.
// ============================================================================

use super::journal::Journal;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// It gets no further than this while anything still runs.
const MOST: f32 = 0.95;
/// Unpacking, setting up and cleaning up behind the last number.
const ROOM: f32 = 0.9;
/// So many times before are looked at, and the longest counts: soon is a
/// promise, and early is a present.
const TIMES: usize = 3;
/// Shorter than that needs no guess about its time.
const WORTH_A_GUESS: f32 = 3.0;

/// How long the steps of an update take on an ordinary computer, in seconds,
/// for as long as this one hasn't shown it.
const USUALLY: &[(&str, f32)] = &[
    ("snapshot make", 60.0),
    ("apt-get update", 8.0),
    ("apt-get upgrade", 60.0),
    ("apt-get install", 20.0),
    ("apt-get autoremove", 10.0),
    ("snap refresh", 20.0),
    ("flatpak update", 20.0),
];
/// The same for a command that isn't in that list.
const ANYTHING_ELSE: f32 = 4.0;

/// The job that runs now.
#[derive(Debug, Clone)]
struct Job {
    /// What each step takes, in seconds, and whether this computer showed it.
    steps: Vec<(f32, bool)>,
    /// The step that runs, counted from 0.
    at: usize,
    /// When that step began.
    since: Instant,
    /// The most that the bar has shown. It never shows less than that again.
    shown: f32,
}

/// The one job there can be, or None. The runner and the windows ask from other
/// threads, so it is behind a lock.
static JOB: Mutex<Option<Job>> = Mutex::new(None);

/// Locks the job. If another thread ended badly while it had the lock, the job
/// is still good enough for a bar.
fn job() -> std::sync::MutexGuard<'static, Option<Job>> {
    JOB.lock().unwrap_or_else(|e| e.into_inner())
}

/// As long as this is there, the job runs. The bool is false for one that has
/// no bar.
pub(super) struct Runs(bool);

impl Drop for Runs {
    /// Ends the job, however its work ended.
    fn drop(&mut self) {
        if self.0 {
            *job() = None;
        }
    }
}

/// Begins the bar for a job of these commands. `journal` knows how long they
/// took before. Quiet work that nobody waits for gets no bar.
pub(super) fn starts(commands: &[String], journal: &Journal) -> Runs {
    if !super::runner::someone_waits() {
        return Runs(false);
    }
    let steps = commands
        .iter()
        .map(|command| takes(command, &journal.how_long(command, TIMES)))
        .collect();
    *job() = Some(Job {
        steps,
        at: 0,
        since: Instant::now(),
        shown: 0.0,
    });
    Runs(true)
}

impl Runs {
    /// Says that step `at` begins now, counted from 0.
    pub(super) fn step(&self, at: usize) {
        if let (true, Some(job)) = (self.0, job().as_mut()) {
            job.at = at;
            job.since = Instant::now();
        }
    }
}

/// Returns how full the bar is, from 0 to 1. None when nothing is known about
/// any of it.
///
/// `share` is how far the command that runs says it is.
pub(super) fn shows(share: Option<f32>) -> Option<f32> {
    let mut job = job();
    let Some(job) = job.as_mut() else {
        return share.map(|share| behind(share * ROOM));
    };
    let now = job.now(share, job.since.elapsed())?;
    job.shown = job.shown.max(now);
    Some(job.shown)
}

impl Job {
    /// Returns how full the bar would be now, without looking at what it showed
    /// before. `since` is how long the step has been running.
    fn now(&self, share: Option<f32>, since: Duration) -> Option<f32> {
        let (takes, seen) = *self.steps.get(self.at)?;
        // One command alone gets a guess only if this computer has seen it
        // before. In a job of several steps the bar moves with each step
        // anyway.
        let guessed = self.steps.len() > 1 || seen && takes >= WORTH_A_GUESS;
        let inside = match share {
            Some(share) => share.clamp(0.0, 1.0),
            // An e-function that comes ever closer to 1. After the usual time
            // it is at about 70 percent.
            // Ever slower, so that it never gets there before the command.
            None if guessed => 1.0 - (-1.2 * since.as_secs_f32() / takes).exp(),
            None => return None,
        };
        // Each step gets as much of the bar as it has of the whole time.
        let all: f32 = self.steps.iter().map(|(takes, _)| takes).sum();
        let done: f32 = self.steps[..self.at].iter().map(|(takes, _)| takes).sum();
        Some(behind((done + takes * inside * ROOM) / all))
    }
}

/// Returns a little less than `share`, and never more than MOST. It is most
/// behind at the start. This is also for a download, which is looked through
/// once it's all there.
pub fn behind(share: f32) -> f32 {
    MOST * share.clamp(0.0, 1.0).powf(1.2)
}

/// Returns how long a command will take, in seconds, and whether this computer
/// showed it.
///
/// `before` holds how long it took the last few times. Without any, the list of
/// usual times counts.
fn takes(command: &str, before: &[Duration]) -> (f32, bool) {
    let longest = before.iter().max().map(Duration::as_secs_f32);
    if let Some(longest) = longest {
        return (longest.max(0.5), true);
    }
    let usual = USUALLY.iter().find(|(what, _)| command.contains(what));
    (usual.map_or(ANYTHING_ELSE, |(_, takes)| *takes), false)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a job that updates the computer, with no times from before.
    fn update() -> Job {
        let commands = [
            "sudo apt-get update",
            "sudo /usr/lib/talkos/snapshot make updates 1",
            "sudo apt-get upgrade -y",
            "sudo snap refresh",
        ];
        Job {
            steps: commands.iter().map(|c| takes(c, &[])).collect(),
            at: 0,
            since: Instant::now(),
            shown: 0.0,
        }
    }

    /// Checks that the bar only grows over all steps and stops just before the
    /// end.
    #[test]
    fn a_job_has_one_bar_that_only_goes_on() {
        let mut job = update();
        let mut last = 0.0;
        for at in 0..job.steps.len() {
            job.at = at;
            for share in [0.0, 0.3, 0.6, 1.0] {
                let now = job.now(Some(share), Duration::ZERO).unwrap();
                assert!(now >= last, "{at} {share}: {now} after {last}");
                last = now;
            }
        }
        // Everything is said and done, and one thing may still take a while.
        assert!(last > 0.85 && last <= MOST, "{last}");
    }

    /// Checks that the bar is never ahead of the real share of the time.
    #[test]
    fn it_never_promises_more_than_there_is() {
        let mut job = update();
        let all: f32 = job.steps.iter().map(|(takes, _)| takes).sum();
        let mut before = 0.0;
        for at in 0..job.steps.len() {
            job.at = at;
            let takes = job.steps[at].0;
            for tenth in 0..=10 {
                let share = tenth as f32 / 10.0;
                let real = (before + takes * share) / all;
                let bar = job.now(Some(share), Duration::ZERO).unwrap();
                assert!(bar <= real + 1e-6, "{at} {share}: {bar} of {real}");
            }
            before += takes;
        }
    }

    /// Checks the guess for a step without numbers, and that an unknown command
    /// alone has none.
    #[test]
    fn a_step_without_numbers_moves_and_never_arrives() {
        let mut job = update();
        job.at = 3;
        let start = job.now(None, Duration::ZERO).unwrap();
        let on_time = job.now(None, Duration::from_secs(20)).unwrap();
        let far_too_late = job.now(None, Duration::from_secs(2000)).unwrap();
        assert!(start < on_time && on_time < far_too_late && far_too_late <= MOST);
        // One command that nobody has seen before says nothing about its time.
        let alone = |takes| Job {
            steps: vec![takes],
            at: 0,
            since: Instant::now(),
            shown: 0.0,
        };
        let wait = Duration::from_secs(5);
        assert_eq!(alone(takes("make all", &[])).now(None, wait), None);
        let seen = [Duration::from_secs(4), Duration::from_secs(40)];
        assert_eq!(takes("make all", &seen), (40.0, true));
        assert!(alone(takes("make all", &seen)).now(None, wait).unwrap() < 0.12);
    }
}

// END OF FILE
