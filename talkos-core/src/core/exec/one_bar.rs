//! One bar for a whole job, and one that keeps its promise.
//!
//! A bar that stands at the end while somebody still waits is worse than one
//! that finishes early. So a job of several commands has one bar and not one
//! for each, every command leaves room for what comes after its last number,
//! and the bar is a little behind on purpose. It never goes back. How far a
//! command really is stays with [`super::runner::Live::share`].

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::journal::Journal;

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
const ANYTHING_ELSE: f32 = 4.0;

#[derive(Debug, Clone)]
struct Job {
    /// What each step takes, in seconds, and whether this computer showed it.
    steps: Vec<(f32, bool)>,
    at: usize,
    since: Instant,
    shown: f32,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn job() -> std::sync::MutexGuard<'static, Option<Job>> {
    JOB.lock().unwrap_or_else(|e| e.into_inner())
}

/// As long as this is there, the job runs.
pub(super) struct Runs(bool);

impl Drop for Runs {
    fn drop(&mut self) {
        if self.0 {
            *job() = None;
        }
    }
}

/// Quiet work that nobody waits for has none.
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
    pub(super) fn step(&self, at: usize) {
        if let (true, Some(job)) = (self.0, job().as_mut()) {
            job.at = at;
            job.since = Instant::now();
        }
    }
}

/// What the bar shows, from how far the command that runs says it is. `None`
/// when nothing is known about any of it.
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
    fn now(&self, share: Option<f32>, since: Duration) -> Option<f32> {
        let (takes, seen) = *self.steps.get(self.at)?;
        let guessed = self.steps.len() > 1 || seen && takes >= WORTH_A_GUESS;
        let inside = match share {
            Some(share) => share.clamp(0.0, 1.0),
            // Ever slower, so that it never gets there before the command.
            None if guessed => 1.0 - (-1.2 * since.as_secs_f32() / takes).exp(),
            None => return None,
        };
        let all: f32 = self.steps.iter().map(|(takes, _)| takes).sum();
        let done: f32 = self.steps[..self.at].iter().map(|(takes, _)| takes).sum();
        Some(behind((done + takes * inside * ROOM) / all))
    }
}

/// A little less than it is, and most of all at the start. For a download as
/// well, which is looked through once it's all there.
pub fn behind(share: f32) -> f32 {
    MOST * share.clamp(0.0, 1.0).powf(1.2)
}

fn takes(command: &str, before: &[Duration]) -> (f32, bool) {
    let longest = before.iter().max().map(Duration::as_secs_f32);
    if let Some(longest) = longest {
        return (longest.max(0.5), true);
    }
    let usual = USUALLY.iter().find(|(what, _)| command.contains(what));
    (usual.map_or(ANYTHING_ELSE, |(_, takes)| *takes), false)
}

#[cfg(test)]
mod tests {
    use super::*;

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
