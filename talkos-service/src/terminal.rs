//! `talkos --terminal`: a thin layer between a terminal and Bash.
//!
//! It passes everything through untouched and shows TalkOS each command that
//! ended, with its output. If it can't start, the caller goes on with an
//! ordinary shell, so a problem here never costs anyone their terminal.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use talkos_core::core::assistant::commands::terminal_may_be_seen;
use talkos_core::core::exec::journal::{Journal, Record};
use talkos_core::core::exec::runner::Outcome;
use talkos_core::core::settings::Settings;
use talkos_core::core::terminal::{Feed, Seen};

use crate::protocol::ToService;

/// The exit code for "use an ordinary shell instead".
pub const NOT_STARTED: i32 = 97;

static RESIZED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_resize(_: libc::c_int) {
    RESIZED.store(true, Ordering::Relaxed);
}

/// The person's terminal in raw mode, put back however this ends.
struct Raw {
    fd: RawFd,
    before: libc::termios,
}

impl Raw {
    fn new(fd: RawFd) -> Option<Self> {
        // SAFETY: plain system calls on a descriptor that stays open for the
        // life of the process, with structs of the right type.
        unsafe {
            let mut before: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut before) != 0 {
                return None;
            }
            let mut raw = before;
            libc::cfmakeraw(&mut raw);
            (libc::tcsetattr(fd, libc::TCSANOW, &raw) == 0).then_some(Self { fd, before })
        }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { libc::tcsetattr(self.fd, libc::TCSANOW, &self.before) };
    }
}

/// Whether the user allowed it, for good or for this time.
fn may_be_seen() -> bool {
    terminal_may_be_seen(Settings::load().unwrap_or_default().terminal.watch)
}

/// Run Bash inside this terminal until it ends. Returns its exit code.
pub fn run(socket: &Path) -> i32 {
    let (stdin, stdout) = (libc::STDIN_FILENO, libc::STDOUT_FILENO);
    // SAFETY: only asks whether a descriptor is a terminal.
    let terminal = unsafe { libc::isatty(stdin) == 1 && libc::isatty(stdout) == 1 };
    let watch = may_be_seen();
    if !terminal || !watch || std::env::var_os("TALKOS_FEED").is_some() {
        return NOT_STARTED;
    }
    let word = random_word();
    let Some((mut shell, control)) = start_bash(stdin, &word) else {
        return NOT_STARTED;
    };
    let Some(raw) = Raw::new(stdin) else {
        let _ = shell.kill();
        return NOT_STARTED;
    };
    // SAFETY: the handler only sets a flag.
    unsafe {
        let handler = on_resize as extern "C" fn(libc::c_int);
        libc::signal(libc::SIGWINCH, handler as libc::sighandler_t);
    }
    pass_along(&control, &word, socket);
    drop(raw);
    shell
        .wait()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(1)
}

fn random_word() -> String {
    let mut bytes = [0u8; 12];
    let _ = File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn start_bash(stdin: RawFd, word: &str) -> Option<(Child, File)> {
    let (mut control, mut inside) = (-1, -1);
    // SAFETY: openpty fills in both descriptors on success. Each is given to
    // one owner. The size and mode come from the real terminal.
    let (control, inside) = unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        let mut mode: libc::termios = std::mem::zeroed();
        libc::ioctl(stdin, libc::TIOCGWINSZ, &mut size);
        if libc::tcgetattr(stdin, &mut mode) != 0
            || libc::openpty(
                &mut control,
                &mut inside,
                std::ptr::null_mut(),
                &mode,
                &size,
            ) != 0
        {
            return None;
        }
        libc::fcntl(control, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(inside, libc::F_SETFD, libc::FD_CLOEXEC);
        (File::from_raw_fd(control), OwnedFd::from_raw_fd(inside))
    };
    let mut bash = Command::new("bash");
    bash.arg("-i")
        .env("TALKOS_FEED", word)
        .env_remove(talkos_core::core::keys::IN_THE_ENVIRONMENT)
        .stdin(inside.try_clone().ok()?)
        .stdout(inside.try_clone().ok()?)
        .stderr(inside);
    // SAFETY: only async-signal-safe calls between fork and exec: a session of
    // its own, with the new terminal as the one it is controlled from.
    unsafe {
        bash.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Some((bash.spawn().ok()?, control))
}

fn pass_along(control: &File, word: &str, socket: &Path) {
    let mut feed = Feed::new(word);
    let mut buffer = [0u8; 16 * 1024];
    let mut typing = true;
    loop {
        if RESIZED.swap(false, Ordering::Relaxed) {
            // SAFETY: copies the size from one terminal to the other.
            unsafe {
                let mut size: libc::winsize = std::mem::zeroed();
                libc::ioctl(libc::STDIN_FILENO, libc::TIOCGWINSZ, &mut size);
                libc::ioctl(control.as_raw_fd(), libc::TIOCSWINSZ, &size);
            }
        }
        let wanted = |fd, events| libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let keys = if typing { libc::STDIN_FILENO } else { -1 };
        let mut ready = [
            wanted(control.as_raw_fd(), libc::POLLIN),
            wanted(keys, libc::POLLIN),
        ];
        // SAFETY: two valid entries. A negative descriptor is skipped.
        let count = unsafe { libc::poll(ready.as_mut_ptr(), 2, 50) };
        if count < 0 {
            // A signal, most likely the window changing size.
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if count == 0 {
            show(&feed.flush());
            continue;
        }
        if ready[0].revents != 0 {
            // Bash has ended when its side of the terminal is closed.
            let mut control = control;
            let Ok(n @ 1..) = control.read(&mut buffer) else {
                show(&feed.flush());
                return;
            };
            let (screen, ended) = feed.push(&buffer[..n]);
            show(&screen);
            for seen in ended {
                tell(seen, socket);
            }
        }
        if ready[1].revents != 0 {
            match std::io::stdin().lock().read(&mut buffer) {
                Ok(n @ 1..) => {
                    let mut control = control;
                    if control.write_all(&buffer[..n]).is_err() {
                        return;
                    }
                }
                _ => typing = false,
            }
        }
    }
}

fn show(bytes: &[u8]) {
    let mut screen = std::io::stdout().lock();
    let _ = screen.write_all(bytes);
    let _ = screen.flush();
}

/// Show TalkOS a command that ended, without holding up the prompt.
fn tell(seen: Seen, socket: &Path) {
    // Talking to TalkOS is not work of the user's to look at.
    if seen.command.split_whitespace().next() == Some("talkos") {
        return;
    }
    let outcome = Outcome {
        exit_code: Some(seen.exit_code),
        stdout: seen.output,
        ..Outcome::default()
    };
    let record = Record::new(&seen.command, Path::new(&seen.cwd), &outcome);
    let socket = socket.to_path_buf();
    std::thread::spawn(move || {
        let sent = UnixStream::connect(socket).and_then(|mut stream| {
            stream.set_write_timeout(Some(Duration::from_secs(5)))?;
            let line = serde_json::to_string(&ToService::Saw(record.clone()))?;
            stream.write_all(format!("{line}\n").as_bytes())
        });
        // Without the service it is still written down for later, when it may be.
        if sent.is_err() && Settings::load().unwrap_or_default().terminal.watch {
            Journal::default().append(&record.in_a_terminal());
        }
    });
}
