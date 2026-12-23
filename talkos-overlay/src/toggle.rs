//! One window at a time: the quick key opens it, and closes it again.

use std::os::unix::net::{UnixListener, UnixStream};

use iced::futures::channel::mpsc;
use talkos_core::core::assistant::windows;
use talkos_core::core::paths;

/// For the window that takes the place of this one.
pub fn make_room() {
    let _ = std::fs::remove_file(paths::socket_path().with_file_name("talkos-overlay.sock"));
}

/// If a window is open and can be typed in, ask it to close and return `None`. Otherwise become
/// the window, and hear about later presses of the key.
pub fn first_or_close() -> Option<mpsc::UnboundedReceiver<()>> {
    let path = paths::socket_path().with_file_name("talkos-overlay.sock");
    // Behind another window or on another workspace, it is wanted, not in the
    // way.
    if path.exists() {
        let front = std::process::Command::new("sh")
            .args(["-c", &windows::front_command()])
            .output();
        if front.is_ok_and(|said| said.stdout.starts_with(b"(true")) {
            return None;
        }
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
                for _ in listener.incoming() {
                    if sender.unbounded_send(()).is_err() {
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
