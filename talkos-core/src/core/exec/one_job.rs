//! One yes is one job, and one job asks for the password once.
//!
//! `sudo` remembers who typed it for one terminal and one session, and each
//! command here gets a terminal of its own. So the commands of a job that need
//! `sudo` run one after the other in a session that they share, which is there
//! from the first of them to the end of the job. The password itself is kept
//! nowhere. When the job is over, `sudo` is told to forget it, so nothing that
//! goes on afterwards can use it.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, PipeReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use super::answers::{From as Source, Screen, Terminal};
use super::keeper;

thread_local! {
    static DEEP: Cell<usize> = const { Cell::new(0) };
    static SESSION: RefCell<Option<Arc<Session>>> = const { RefCell::new(None) };
    static WHAT_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// A folder with a pretend `sudo` in it.
    pub(super) static PRETEND: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Everything that runs in here belongs to one yes.
pub fn as_one_job<T>(work: impl FnOnce() -> T) -> T {
    /// Also when the work ends in a panic.
    struct Ends;
    impl Drop for Ends {
        fn drop(&mut self) {
            DEEP.set(DEEP.get() - 1);
            if DEEP.get() == 0 {
                drop(SESSION.take());
            }
        }
    }
    DEEP.set(DEEP.get() + 1);
    let _ends = Ends;
    work()
}

/// What a password is asked for while this runs, in a few words.
pub fn what_for<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let before = WHAT_FOR.replace(Some(what.to_string()));
    let done = work();
    WHAT_FOR.set(before);
    done
}

pub(super) fn is_for() -> Option<String> {
    WHAT_FOR.with_borrow(Clone::clone)
}

/// The session that this command shares with the rest of its job. `None` for
/// one that doesn't need it.
pub(super) fn session_for(command: &str) -> Option<Arc<Session>> {
    let needs = command
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|word| word == "sudo");
    if !needs || DEEP.get() == 0 {
        return None;
    }
    SESSION.with_borrow_mut(|session| {
        if session.as_ref().is_none_or(|s| !s.is_there()) {
            *session = Session::open()
                .inspect_err(|e| log::warn!("a job without a session of its own: {e}"))
                .ok()
                .map(Arc::new);
        }
        session.clone()
    })
}

pub(super) struct Session {
    keeper: Mutex<Child>,
    pub terminal: Terminal,
    orders: Mutex<UnixStream>,
    news: Mutex<mpsc::Receiver<String>>,
    /// Where it shows what a program writes past its output.
    shows: Arc<Mutex<Option<Arc<Mutex<Screen>>>>>,
}

impl Session {
    fn open() -> std::io::Result<Self> {
        let (terminal, theirs) = Terminal::open()?;
        let (orders, its) = UnixStream::pair()?;
        #[cfg(test)]
        keeper::tests::set_up();
        let mut keeper = keeper::command()
            .ok_or_else(|| std::io::Error::other("nothing here can keep a session"))?;
        keeper
            .stdin(Stdio::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(test)]
        {
            keeper::tests::mark(&mut keeper);
            if let Some(home) = PRETEND.with_borrow(Clone::clone) {
                let path = std::env::var("PATH").unwrap_or_default();
                keeper
                    .env("HOME", &home)
                    .env("PATH", format!("{}:{path}", home.display()));
            }
        }
        let socket = its.as_raw_fd();
        // SAFETY: only system calls that are allowed between fork and exec, on
        // a descriptor that is open at that point.
        unsafe {
            keeper.pre_exec(move || {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // What a command leaves running goes on after the session.
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                let there = match socket {
                    keeper::SOCKET => libc::fcntl(socket, libc::F_SETFD, 0),
                    _ => libc::dup2(socket, keeper::SOCKET),
                };
                match there {
                    -1 => Err(std::io::Error::last_os_error()),
                    _ => Ok(()),
                }
            });
        }
        let started = keeper.spawn()?;
        drop(keeper);
        drop(its);
        let news = orders.try_clone()?;
        let (tells, told) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(news).lines().map_while(Result::ok) {
                if tells.send(line).is_err() {
                    break;
                }
            }
        });
        let shows: Arc<Mutex<Option<Arc<Mutex<Screen>>>>> = Arc::default();
        let mut reader = terminal.reader()?;
        let shown = Arc::clone(&shows);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            // Reading fails once nothing has the other end any more.
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                let now = shown.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(screen) = now {
                    let mut screen = screen.lock().unwrap_or_else(|e| e.into_inner());
                    screen.feed(&String::from_utf8_lossy(&buffer[..n]), Source::Terminal);
                }
            }
        });
        let session = Self {
            keeper: Mutex::new(started),
            terminal,
            orders: Mutex::new(orders),
            news: Mutex::new(told),
            shows,
        };
        // Nothing goes to it before nobody can look into it any more.
        match session.next_news()?.as_str() {
            "ready" => Ok(session),
            other => Err(std::io::Error::other(format!("it says {other}"))),
        }
    }

    fn next_news(&self) -> std::io::Result<String> {
        let news = self.news.lock().unwrap_or_else(|e| e.into_inner());
        news.recv_timeout(Duration::from_secs(5))
            .map_err(|_| std::io::Error::other("the session says nothing"))
    }

    pub fn show(&self, screen: Option<Arc<Mutex<Screen>>>) {
        *self.shows.lock().unwrap_or_else(|e| e.into_inner()) = screen;
    }

    fn is_there(&self) -> bool {
        let mut keeper = self.keeper.lock().unwrap_or_else(|e| e.into_inner());
        matches!(keeper.try_wait(), Ok(None))
    }

    /// Start one more command in it.
    pub fn start(self: &Arc<Self>, command: &str, cwd: &Path) -> std::io::Result<Started> {
        let (out, its_out) = std::io::pipe()?;
        let (err, its_err) = std::io::pipe()?;
        let (trace, its_trace) = std::io::pipe()?;
        {
            let orders = self.orders.lock().unwrap_or_else(|e| e.into_inner());
            let ends = [&its_out, &its_err, &its_trace].map(AsRawFd::as_raw_fd);
            keeper::order(&orders, command, cwd, ends)?;
        }
        let said = self.next_news()?;
        let pid = said
            .strip_prefix("p ")
            .and_then(|pid| pid.parse().ok())
            .ok_or_else(|| std::io::Error::other(said.trim_start_matches("n ").to_string()))?;
        Ok(Started {
            pid,
            session: Arc::clone(self),
            pipes: Some([out, err, trace]),
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The keeper hears that nobody is there any more, has the password
        // forgotten and goes. What a command left running on purpose stays.
        let orders = self.orders.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = orders.shutdown(std::net::Shutdown::Both);
        let keeper = self.keeper.get_mut().unwrap_or_else(|e| e.into_inner());
        wait_for(keeper);
    }
}

/// Until it has gone by itself. When it takes too long it is ended, and what
/// `sudo` remembers is worth nothing without it.
fn wait_for(keeper: &mut Child) {
    let since = Instant::now();
    while matches!(keeper.try_wait(), Ok(None)) {
        if since.elapsed() > Duration::from_secs(3) {
            let _ = keeper.kill();
            let _ = keeper.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A command at work in the session.
pub(super) struct Started {
    pub pid: u32,
    session: Arc<Session>,
    /// Its output, its errors, and what Bash started.
    pub pipes: Option<[PipeReader; 3]>,
}

impl Started {
    pub fn ended(&self) -> Option<Option<i32>> {
        let news = self.session.news.lock().unwrap_or_else(|e| e.into_inner());
        match news.try_recv() {
            Ok(line) => Some(line.strip_prefix("x ").and_then(|code| code.parse().ok())),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        }
    }

    /// Nothing helped: it goes, and the session with it.
    pub fn kill(&self) {
        let orders = &self.session.orders;
        let orders = orders.lock().unwrap_or_else(|e| e.into_inner());
        let _ = orders.shutdown(std::net::Shutdown::Both);
        drop(orders);
        let keeper = &self.session.keeper;
        let mut keeper = keeper.lock().unwrap_or_else(|e| e.into_inner());
        let group = keeper.id() as i32;
        // It hasn't been waited for before the end of this, so the number
        // still belongs to it.
        let since = Instant::now();
        while !has_ended(group) && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: plain system call.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
        let _ = keeper.wait();
    }
}

/// Ended, and only waiting to be noticed.
fn has_ended(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|state| state.contains(") Z "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Says each time that it was told to forget.
    const SUDO: &str = "#!/bin/bash\n[ \"$1\" = -k ] && echo forgot >> \"$HOME/told\"\nexit 0\n";

    fn is_running(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|state| !state.contains(") Z "))
    }

    fn a_session(home: &Path) -> Arc<Session> {
        let sudo = home.join("sudo");
        std::fs::write(&sudo, SUDO).unwrap();
        std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        PRETEND.set(Some(home.to_path_buf()));
        let session = Arc::new(Session::open().unwrap());
        PRETEND.set(None);
        session
    }

    /// A command that never ends holds nothing up. The password is taken back,
    /// and what was left running stays.
    #[test]
    fn a_stuck_session_still_forgets_the_password() {
        for from_outside in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let session = a_session(home.path());
            let ask =
                "sleep 60 > /dev/null 2>&1 & echo $! > left; sleep 50 & echo $! > stuck; wait";
            let at_work = session.start(ask, home.path()).unwrap();
            let read = |name: &str| std::fs::read_to_string(home.path().join(name));
            while read("stuck").is_err() {
                std::thread::sleep(Duration::from_millis(10));
            }
            if from_outside {
                at_work.kill();
            }
            drop(at_work);
            drop(session);
            assert!(read("told").unwrap().contains("forgot"));
            for name in ["left", "stuck"] {
                let pid = read(name).unwrap();
                // SAFETY: started right here.
                let there = unsafe { libc::kill(pid.trim().parse().unwrap(), libc::SIGKILL) };
                assert!(from_outside || there == 0, "{name} is gone");
            }
        }
    }

    /// Whoever could give it an order would have what the password opens.
    #[test]
    fn nobody_else_gives_it_orders() {
        let home = tempfile::tempdir().unwrap();
        let session = a_session(home.path());
        let keeper = session.keeper.lock().unwrap().id();
        let socket = format!("/proc/{keeper}/fd/{}", keeper::SOCKET);
        // It takes its place a moment after it was started. By then it is
        // closed to everyone but the administrator, who can still see it.
        let begun = std::time::Instant::now();
        let nothing_there = || {
            let seen = std::fs::symlink_metadata(&socket);
            seen.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        while nothing_there() {
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
        let opened = std::fs::OpenOptions::new().write(true).open(&socket);
        assert!(opened.is_err());
        // What it starts doesn't have it either, and it is still well.
        let mut at_work = session
            .start("ls /proc/self/fd; echo $PPID", home.path())
            .unwrap();
        let mut all = String::new();
        let [mut out, ..] = at_work.pipes.take().unwrap();
        out.read_to_string(&mut all).unwrap();
        // `ls` itself has the folder open, as number 3.
        assert_eq!(all, format!("0\n1\n2\n3\n9\n{keeper}\n"));
        assert!(is_running(&keeper.to_string()));
    }
}
