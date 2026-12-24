//! One window at a time: the quick key opens it, and closes it again.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use iced::futures::channel::mpsc;
use talkos_core::core::assistant::windows;
use talkos_core::core::paths;

/// For the window that takes the place of this one.
pub fn make_room() {
    let _ = std::fs::remove_file(paths::socket_path().with_file_name("talkos-overlay.sock"));
}

/// What the window is called for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// The quick key.
    Key,
    /// "TalkOS settings" in the list of apps.
    Settings,
}

/// If a window is open, tell it what is wanted and return `None`: it closes
/// for the key when it can be typed in. Otherwise become the window, and hear
/// about later presses.
pub fn first_or_tell(press: Press) -> Option<mpsc::UnboundedReceiver<Press>> {
    let path = paths::socket_path().with_file_name("talkos-overlay.sock");
    if press == Press::Settings {
        if let Ok(mut open) = UnixStream::connect(&path) {
            let _ = open.write_all(SETTINGS);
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

const SETTINGS: &[u8] = b"settings";

fn wanted(caller: std::io::Result<UnixStream>) -> Press {
    let mut said = Vec::new();
    if let Ok(caller) = caller {
        // Nobody holds the window up.
        let _ = caller.set_read_timeout(Some(std::time::Duration::from_millis(300)));
        let _ = caller.take(16).read_to_end(&mut said);
    }
    if said == SETTINGS {
        Press::Settings
    } else {
        Press::Key
    }
}
