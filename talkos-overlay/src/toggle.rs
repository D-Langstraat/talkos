//! One window at a time: the quick key opens it, and closes it again.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use std::time::Duration;

use iced::futures::channel::mpsc;
use talkos_core::core::assistant::windows;
use talkos_core::core::paths;
use talkos_core::core::text::shorten;
use talkos_core::t;
use talkos_service::client::Client;

/// For the window that takes the place of this one.
pub fn make_room() {
    let _ = std::fs::remove_file(paths::socket_path().with_file_name("talkos-overlay.sock"));
}

/// What the window is called for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// The quick key.
    Key,
    /// "TalkOS settings" in the list of apps.
    Settings,
    /// Files that were let go over the window or over the taco in the dock.
    Here(Vec<String>),
    /// Files that are held over the window, and `None` when they are gone.
    Over(Option<Vec<String>>),
    /// A key of the person's own: these words, as if they were typed.
    Say(String),
}

/// If a window is open, tell it what is wanted and return `None`: it closes
/// for the key when it can be typed in. Otherwise become the window, and hear
/// about later presses.
pub fn first_or_tell(press: &Press) -> Option<mpsc::UnboundedReceiver<Press>> {
    let path = paths::socket_path().with_file_name("talkos-overlay.sock");
    let tells = match press {
        Press::Key => None,
        Press::Settings => Some(SETTINGS.to_string()),
        Press::Here(files) => Some(format!("{HERE}\n{}", files.join("\n"))),
        Press::Say(words) => Some(format!("{SAY}\n{words}")),
        // Only the desktop says these, and to a window that is there.
        Press::Over(_) => None,
    };
    if let Some(tells) = tells {
        if let Ok(mut open) = UnixStream::connect(&path) {
            let _ = open.write_all(tells.as_bytes());
            // It reads until nothing more comes, and shows it only then.
            let _ = open.shutdown(std::net::Shutdown::Write);
            to_the_front();
            return None;
        }
    }
    // Behind another window or on another workspace, it is wanted, not in the
    // way.
    if path.exists() && to_the_front() {
        return None;
    }
    if UnixStream::connect(&path).is_ok() {
        return None;
    }
    let (sender, receiver) = mpsc::unbounded();
    // Left behind if the last window was killed.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            std::thread::spawn(move || {
                for caller in listener.incoming() {
                    if sender.unbounded_send(wanted(caller)).is_err() {
                        break;
                    }
                }
            });
        }
        // The window still works; only closing by key doesn't.
        Err(e) => eprintln!("talkos-overlay: {e}"),
    }
    Some(receiver)
}

/// Says whether it had to come from somewhere.
fn to_the_front() -> bool {
    std::process::Command::new("sh")
        .args(["-c", &windows::front_command()])
        .output()
        .is_ok_and(|said| said.stdout.starts_with(b"(true"))
}

/// "Restart" on the icon in the dock: the service and the window, both in the
/// version that is installed now. It doesn't ask the window anything, because
/// that may be what hangs. Returns `false` when it is better not to.
pub fn start_over() -> bool {
    let running = Client::for_typing(&paths::socket_path())
        .and_then(|mut client| client.going())
        .ok()
        .and_then(|now| now.job);
    if let Some(job) = running {
        let what = shorten(
            if job.command.is_empty() {
                &job.text
            } else {
                &job.command
            },
            60,
        );
        if !anyway(&t!("window.something_still_runs", what = what)) {
            return false;
        }
    }
    let me = std::process::id();
    let windows = || {
        let found = said_by("pgrep", &["-x", "-u", &user(), "talkos-overlay"]);
        found
            .lines()
            .filter_map(|line| line.trim().parse::<u32>().ok())
            .filter(|pid| *pid != me)
            .map(|pid| pid.to_string())
            .collect::<Vec<_>>()
    };
    for how in ["-TERM", "-KILL"] {
        for window in windows() {
            said_by("kill", &[how, &window]);
        }
        for _ in 0..15 {
            if windows().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    said_by("systemctl", &["--user", "restart", "talkosd.service"]);
    make_room();
    // The new one is there in a moment.
    for _ in 0..50 {
        if UnixStream::connect(paths::socket_path()).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn user() -> String {
    said_by("id", &["-u"]).trim().to_string()
}

fn said_by(program: &str, with: &[&str]) -> String {
    let said = std::process::Command::new(program).args(with).output();
    said.map_or(String::new(), |said| {
        String::from_utf8_lossy(&said.stdout).into_owned()
    })
}

/// Asked beside the windows, where it is seen whatever they do.
fn anyway(what: &str) -> bool {
    let yes = format!("yes={}", t!("window.restart_anyway"));
    let no = format!("no={}", t!("window.let_it_finish"));
    let with = [
        "-a", "TalkOS", "-u", "critical", "-A", &yes, "-A", &no, "TalkOS", what,
    ];
    said_by("notify-send", &with).trim() == "yes"
}

const SETTINGS: &str = "settings";
const HERE: &str = "here";
const SAY: &str = "say";
/// Both come from the desktop, which is the only one to know of a drag.
const OVER: &str = "over";
const NOT_OVER: &str = "not over";
/// Names of files, and no more of them than anyone drops.
const MOST: u64 = 2_000_000;

fn wanted(caller: std::io::Result<UnixStream>) -> Press {
    let mut said = Vec::new();
    if let Ok(caller) = caller {
        // Nobody holds the window up.
        let _ = caller.set_read_timeout(Some(std::time::Duration::from_millis(300)));
        let _ = caller.take(MOST).read_to_end(&mut said);
    }
    let said = String::from_utf8_lossy(&said);
    let mut lines = said.lines();
    match lines.next() {
        Some(SETTINGS) => Press::Settings,
        Some(HERE) => Press::Here(lines.map(str::to_string).collect()),
        Some(OVER) => Press::Over(Some(lines.map(str::to_string).collect())),
        Some(NOT_OVER) => Press::Over(None),
        Some(SAY) => Press::Say(lines.collect::<Vec<_>>().join(" ")),
        _ => Press::Key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_hears_of_a_drag_and_never_waits_for_more() {
        let told = |words: &str| {
            let (mut desktop, window) = UnixStream::pair().unwrap();
            desktop.write_all(words.as_bytes()).unwrap();
            desktop.shutdown(std::net::Shutdown::Write).unwrap();
            let since = std::time::Instant::now();
            let press = wanted(Ok(window));
            assert!(since.elapsed() < Duration::from_millis(100));
            press
        };
        let file = "file:///home/sam/list.txt".to_string();
        assert_eq!(
            told("over\nfile:///home/sam/list.txt"),
            Press::Over(Some(vec![file.clone()]))
        );
        assert_eq!(told("over"), Press::Over(Some(Vec::new())));
        assert_eq!(told("not over"), Press::Over(None));
        assert_eq!(
            told("here\nfile:///home/sam/list.txt"),
            Press::Here(vec![file])
        );
        assert_eq!(told(""), Press::Key);
    }
}
