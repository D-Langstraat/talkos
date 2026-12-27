//! Who is at the other end of a socket.
//!
//! The socket belongs to the person, so any program they run can open it. That
//! can't be told apart by rights on a file. What can be told: whether it is a
//! program of TalkOS, whether it is the desktop, and whether it was started by
//! a command that TalkOS runs itself. The last kind is never the person: a
//! command must not be able to say yes for them.
//!
//! What stays possible: a program that they run on their own can start
//! `talkos` like they do. What it says there goes by the same rules, questions
//! and floor as what they type.

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::off_disk::who_is;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caller {
    pub pid: i32,
}

impl Caller {
    pub fn of(line: &UnixStream) -> Option<Self> {
        who_is(line).map(|pid| Self { pid })
    }

    /// The file of its program. A name can be made up by whoever runs, and this
    /// can't.
    fn program(self) -> Option<PathBuf> {
        let exe = std::fs::read_link(format!("/proc/{}/exe", self.pid)).ok()?;
        // After an update the old one still runs.
        let text = exe.to_string_lossy();
        Some(PathBuf::from(text.trim_end_matches(" (deleted)")))
    }

    /// Lies where this very program lies. A window with a private chat closes
    /// itself to every look from outside, so what was seen before that counts.
    pub fn is_ours(self) -> bool {
        static SEEN: Mutex<Vec<(i32, u64)>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let Some(start) = started(self.pid) else {
            return false;
        };
        match self.program() {
            Some(_) if self.lies_here() => {
                if !seen.contains(&(self.pid, start)) {
                    seen.retain(|(pid, start)| started(*pid) == Some(*start));
                    seen.push((self.pid, start));
                }
                true
            }
            Some(_) => false,
            None => seen.contains(&(self.pid, start)),
        }
    }

    /// Of ours, the one with the window. Asked when it says hello: from then on
    /// it may be closed to a look.
    pub fn is_the_window(self) -> bool {
        self.is_ours()
            && self
                .program()
                .is_some_and(|program| program.ends_with("talkos-overlay"))
    }

    fn lies_here(self) -> bool {
        let me = Self {
            pid: std::process::id() as i32,
        };
        let folder = |one: Self| {
            one.program()
                .and_then(|p| p.parent().map(Path::to_path_buf))
        };
        let (Some(there), Some(here)) = (folder(self), folder(me)) else {
            return false;
        };
        // The tests lie further down, and only in a build for them.
        there == here || cfg!(debug_assertions) && there.starts_with(here)
    }

    pub fn is_the_desktop(self) -> bool {
        self.program()
            .is_some_and(|program| program == Path::new("/usr/bin/gnome-shell"))
            && !self.comes_from_a_command()
    }

    /// Started by a command that the service runs, however far down, and also
    /// when it has cut itself loose since.
    pub fn comes_from_a_command(self) -> bool {
        let me = std::process::id() as i32;
        self.pid != me && (is_below(self.pid, me) || is_in_the_service(self.pid))
    }
}

/// One of the numbers in `/proc/7/stat` behind the name, which can have
/// brackets and spaces of its own.
fn number(pid: i32, at: usize) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(at)?.parse().ok()
}

fn parent(pid: i32) -> Option<i32> {
    number(pid, 1)?.try_into().ok()
}

/// Numbers of programs are used again. The time of the start isn't.
fn started(pid: i32) -> Option<u64> {
    number(pid, 19)
}

fn is_below(pid: i32, me: i32) -> bool {
    std::iter::successors(parent(pid), |pid| parent(*pid))
        .take(200)
        .take_while(|pid| *pid > 1)
        .any(|pid| pid == me)
}

/// systemd keeps everything that a service has started in the group of that
/// service, whoever its parent is by now. The service itself is in there too.
fn is_in_the_service(pid: i32) -> bool {
    let is_the_service = Caller { pid }
        .program()
        .is_some_and(|program| program.file_name().is_some_and(|name| name == "talkosd"));
    !is_the_service && group(pid).is_some_and(|group| group.ends_with("/talkosd.service"))
}

fn group(pid: i32) -> Option<String> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("0::"))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_command_is_never_the_person() {
        let me = Caller {
            pid: std::process::id() as i32,
        };
        assert!(me.is_ours() && !me.comes_from_a_command());
        assert!(!me.is_the_desktop());

        // A child, and the child of a child.
        let mut child = Command::new("bash")
            .args(["-c", "sleep 20 & echo $!; wait"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut out, &mut line).unwrap();
        let below: i32 = line.trim().parse().unwrap();
        for pid in [child.id() as i32, below] {
            let caller = Caller { pid };
            assert!(caller.comes_from_a_command(), "{pid}");
            assert!(!caller.is_ours(), "{pid}");
        }
        // SAFETY: both were started above.
        unsafe { libc::kill(below, libc::SIGKILL) };
        child.wait().unwrap();
        // The one that started this test is above it, and not below.
        let above = Caller {
            pid: parent(me.pid).unwrap(),
        };
        assert!(!above.comes_from_a_command());
    }

    /// Whoever calls itself "gnome-shell" is still what it is.
    #[test]
    fn a_name_that_is_made_up_opens_nothing() {
        let mut child = Command::new("bash")
            .args(["-c", "printf gnome-shell > /proc/self/comm; echo; read x"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut out, &mut line).unwrap();
        let caller = Caller {
            pid: child.id() as i32,
        };
        assert!(!caller.is_the_desktop() && !caller.is_ours());
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
