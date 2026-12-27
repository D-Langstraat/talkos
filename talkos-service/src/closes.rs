//! What a password opened is closed when the screen is locked, when the
//! computer goes to sleep, and when somebody else sits down at it.
//!
//! The part of the system that knows about all of it says so. It is only
//! listened to while something is open. When it can't be heard, nothing stays
//! open.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

use talkos_core::core::exec::one_job;

static LISTENS: Mutex<Option<Child>> = Mutex::new(None);
const LOOKS_AGAIN: Duration = Duration::from_secs(20);

/// Whether this line tells of a moment after which nobody may sit here.
fn is_time(line: &str) -> bool {
    let line = line.replace(' ', "");
    [
        "'LockedHint':<true>",
        "'Active':<false>",
        "PrepareForSleep(true",
        "PrepareForShutdown(true",
        "login1.Session.Lock(",
        "login1.Manager.SessionRemoved(",
    ]
    .iter()
    .any(|says| line.contains(says))
}

/// Other programs of this account can't look into a process that isn't
/// theirs. Where that is switched off, nothing is left open.
fn nobody_looks_in() -> bool {
    std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope")
        .is_ok_and(|scope| scope.trim().parse::<u8>().is_ok_and(|scope| scope > 0))
}

/// Listen from now on, for as long as something is open.
pub fn looks_out() -> bool {
    if !nobody_looks_in() {
        return false;
    }
    let mut listens = LISTENS.lock().unwrap_or_else(PoisonError::into_inner);
    let there = listens.as_mut().map(Child::try_wait);
    if matches!(there, Some(Ok(None))) {
        return true;
    }
    let started = Command::new("gdbus")
        .args(["monitor", "--system", "--dest", "org.freedesktop.login1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = started else {
        return false;
    };
    let Some(says) = child.stdout.take() else {
        return false;
    };
    let (tells, told) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(says).lines().map_while(Result::ok) {
            // It names whom it listens to, once it does.
            if line.contains("is owned by") {
                let _ = tells.send(());
            }
            if is_time(&line) {
                one_job::close_all();
            }
        }
        // Nobody listens any more.
        one_job::close_all();
    });
    if told.recv_timeout(Duration::from_secs(3)).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    *listens = Some(child);
    std::thread::spawn(until_nothing_is_open);
    true
}

fn until_nothing_is_open() {
    loop {
        std::thread::sleep(LOOKS_AGAIN);
        let mut listens = LISTENS.lock().unwrap_or_else(PoisonError::into_inner);
        if one_job::open_for().is_none() {
            if let Some(mut child) = listens.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_time;

    #[test]
    fn it_ends_when_nobody_may_sit_here() {
        for line in [
            "/org/freedesktop/login1/session/_32: org.freedesktop.DBus.Properties.PropertiesChanged ('org.freedesktop.login1.Session', {'LockedHint': <true>}, @as [])",
            "/org/freedesktop/login1: org.freedesktop.login1.Manager.PrepareForSleep (true,)",
            "/org/freedesktop/login1/session/_32: org.freedesktop.login1.Session.Lock ()",
        ] {
            assert!(is_time(line), "{line}");
        }
        for line in [
            "/org/freedesktop/login1/session/_32: org.freedesktop.DBus.Properties.PropertiesChanged ('org.freedesktop.login1.Session', {'LockedHint': <false>}, @as [])",
            "/org/freedesktop/login1: org.freedesktop.login1.Manager.PrepareForSleep (false,)",
            "The name org.freedesktop.login1 is owned by :1.7",
        ] {
            assert!(!is_time(line), "{line}");
        }
    }
}
