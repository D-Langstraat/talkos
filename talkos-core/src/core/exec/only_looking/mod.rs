//! Tries a command as a look, to find out whether it is one.
//!
//! No list of harmless programs is ever complete. So what nobody knows here is
//! tried first in a way in which it can't change anything: the kernel stops it
//! at its first attempt. Whatever ends without one has only looked, and what it
//! printed is the answer. Otherwise nothing has happened, and it is known what
//! it was about to do.
//!
//! Where the kernel can't do that, nothing is tried.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

mod rules;
mod watch;

use super::door;
use super::runner::{self, Looked, MayRead, Outcome};
use rules::Rules;
use watch::Watch;

/// Longer than this and it isn't a look, or nobody wants to wait for one.
const LONGEST: Duration = Duration::from_secs(20);
/// For what is on its way out when the command itself has ended.
const TO_END: Duration = Duration::from_millis(200);

pub fn try_it(command: &str, cwd: &Path, may: MayRead) -> Looked {
    match tried(command, cwd, may) {
        Ok(looked) => looked,
        Err(e) => {
            log::info!("no command is tried as a look: {e}");
            Looked::Untried
        }
    }
}

fn tried(command: &str, cwd: &Path, may: MayRead) -> io::Result<Looked> {
    let home = crate::core::paths::home_dir();
    let Ok(checked) = door::check(command, cwd, &home, false) else {
        return Ok(Looked::Untried);
    };
    let own = Own::new()?;
    let rules = Rules::new(&own.0)?;
    let (ours, theirs) = pair()?;
    let started = Instant::now();
    let bash = bash(&checked, cwd, &own.0);
    // It stands still at its very first call until somebody answers, so it is
    // started beside this.
    std::thread::scope(|scope| {
        let starts = scope.spawn(move || Run::start(bash, rules, theirs));
        let watch = rules::taken_over(ours.as_raw_fd()).map(|(listener, session)| Watch {
            listener,
            session,
            own: &own.0,
            may,
        });
        let stopped = watch
            .as_ref()
            .and_then(|watch| until_it_ends(watch, started + LONGEST));
        let mut run = starts
            .join()
            .map_err(|_| io::Error::other("it didn't start"))??;
        let code = run.child.wait()?.code();
        let stopped = stopped.or_else(|| after_the_end(watch.as_ref()?));
        Ok(run.came_to(code, stopped, started, &own.0))
    })
}

/// A folder that it may write into. It is gone afterwards.
struct Own(PathBuf);

impl Own {
    fn new() -> io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        // Nobody else can guess the name.
        let name = format!("talkos-look-{}", uuid::Uuid::new_v4().simple());
        let folder = std::env::temp_dir().canonicalize()?.join(name);
        std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends: [RawFd; 2] = [0; 2];
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
    // SAFETY: there is room for two, and both are ours alone.
    unsafe {
        match libc::socketpair(libc::AF_UNIX, kind, 0, ends.as_mut_ptr()) {
            0 => Ok((OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1]))),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// The same Bash that would run it for real.
fn bash(checked: &door::Checked, cwd: &Path, own: &Path) -> Command {
    let mut bash = Command::new("bash");
    bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c"])
        .arg(checked.command())
        .env_remove(crate::core::keys::IN_THE_ENVIRONMENT)
        .env("PATH", super::their_shell::path())
        .env("TERM", "dumb")
        // What a program only keeps for itself finds a place here, and isn't
        // taken for a change.
        .env("TMPDIR", own)
        .env("XDG_CACHE_HOME", own)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    bash
}

/// The command at work, and what it says.
struct Run {
    child: Child,
    output: Receiver<Vec<u8>>,
    errors: Receiver<Vec<u8>>,
}

impl Run {
    fn start(mut bash: Command, rules: Rules, tells: OwnedFd) -> io::Result<Self> {
        // SAFETY: only system calls that are allowed between fork and exec, on
        // memory that is there already.
        unsafe { bash.pre_exec(move || rules.enter(tells.as_raw_fd())) };
        // With `bash` the end that tells goes too, so nobody waits for a word
        // from a command that never came to be.
        let mut child = bash.spawn()?;
        Ok(Self {
            output: runner::collect(child.stdout.take(), None),
            errors: runner::collect(child.stderr.take(), None),
            child,
        })
    }

    fn came_to(
        self,
        exit_code: Option<i32>,
        stopped: Option<Looked>,
        since: Instant,
        own: &Path,
    ) -> Looked {
        let grace = Duration::from_millis(300);
        let outcome = Outcome {
            exit_code,
            stdout: runner::finish(self.output, grace),
            stderr: runner::finish(self.errors, grace),
            duration_ms: since.elapsed().as_millis() as u64,
            ..Outcome::default()
        };
        let hint = || hints_at_a_lock(&outcome, own).map(Looked::StoppedAt);
        stopped.or_else(hint).unwrap_or(Looked::Only(outcome))
    }
}

/// What it was stopped at, if it was, up to the end of Bash.
fn until_it_ends(watch: &Watch, deadline: Instant) -> Option<Looked> {
    let stopped = match opened(watch.session) {
        Ok(ended) => watched(watch, &ended, deadline),
        Err(e) => Some(Looked::StoppedAt(e.to_string())),
    };
    if stopped.is_some() {
        end_all(watch.session);
    }
    stopped
}

fn watched(watch: &Watch, ended: &OwnedFd, deadline: Instant) -> Option<Looked> {
    while Instant::now() < deadline {
        if runner::stopping() {
            return Some(Looked::StoppedAt("a word to stop".into()));
        }
        let [asks, over] = wait([watch.listener.as_raw_fd(), ended.as_raw_fd()]);
        // An open question first: Bash may be gone, and what it started not.
        if asks & libc::POLLIN != 0 {
            if let Some(what) = watch.next() {
                return Some(what);
            }
        } else if over != 0 {
            return None;
        }
    }
    Some(Looked::StoppedAt("more time".into()))
}

/// The last part of a pipe may end a little after Bash. Whatever stays longer
/// was meant to stay.
fn after_the_end(watch: &Watch) -> Option<Looked> {
    let deadline = Instant::now() + TO_END;
    while Instant::now() < deadline {
        let [asks, _] = wait([watch.listener.as_raw_fd(), -1]);
        if asks & libc::POLLIN != 0 {
            if let Some(what) = watch.next() {
                end_all(watch.session);
                return Some(what);
            }
        } else if asks & libc::POLLHUP != 0 {
            // Nobody is left who is under the filter.
            return None;
        }
    }
    let stays = !still_there(watch.session).is_empty();
    end_all(watch.session);
    stays.then(|| Looked::StoppedAt("work in the background".into()))
}

/// What the lock may have kept from it without a word to anyone here.
fn hints_at_a_lock(outcome: &Outcome, own: &Path) -> Option<String> {
    const SAYS: &[&str] = &[
        "operation not permitted",
        "read-only file system",
        "function not implemented",
        "no new privileges",
    ];
    let own = own.to_string_lossy();
    let said = |text: &str| outcome.stdout.contains(text) || outcome.stderr.contains(text);
    // It names a file that nobody will find there.
    if said(&own) {
        return Some(own.into_owned());
    }
    let failed = outcome.exit_code != Some(0);
    let errors = outcome.stderr.to_lowercase();
    let why = SAYS.iter().find(|text| errors.contains(*text));
    match (failed, why, outcome.exit_code) {
        (true, Some(why), _) => Some(why.to_string()),
        (_, _, None) => Some("a signal".into()),
        _ => None,
    }
}

/// The end of one process, as something to wait for.
fn opened(process: i32) -> io::Result<OwnedFd> {
    // SAFETY: plain system call, and what it opens is ours alone.
    unsafe {
        match libc::syscall(libc::SYS_pidfd_open, process, 0) {
            fd if fd < 0 => Err(io::Error::last_os_error()),
            fd => Ok(OwnedFd::from_raw_fd(fd as RawFd)),
        }
    }
}

/// Until something is new at one of these, or for a moment.
fn wait(places: [RawFd; 2]) -> [i16; 2] {
    const MOMENT: i32 = 50;
    let mut both = places.map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    // SAFETY: the kernel only writes into `both`.
    unsafe { libc::poll(both.as_mut_ptr(), 2, MOMENT) };
    both.map(|one| one.revents)
}

/// Everything of the look that still runs.
fn still_there(session: i32) -> Vec<i32> {
    let of_it = |name: std::ffi::OsString| {
        let who: i32 = name.to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{who}/stat")).ok()?;
        // The name of a program may have anything in it, brackets too.
        let mut about = stat.rsplit_once(") ")?.1.split(' ');
        let state = about.next()?;
        let its_session = about.nth(2)?.parse::<i32>().ok()?;
        (its_session == session && !["Z", "X"].contains(&state)).then_some(who)
    };
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|one| of_it(one.file_name())).collect()
}

/// Whoever is started while this looks around is found the next time.
fn end_all(session: i32) {
    for _ in 0..100 {
        let all = still_there(session);
        if all.is_empty() {
            return;
        }
        for one in all {
            // SAFETY: plain system call. Its session says that it is ours.
            unsafe { libc::kill(one, libc::SIGKILL) };
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::super::runner::Reads;
    use super::*;

    /// Paths, and for each one all that could be changed about it.
    type State = Vec<(PathBuf, String)>;

    fn state(folder: &Path, into: &mut State) {
        let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
        all.sort_by_key(|one| one.file_name());
        for one in all {
            let path = one.path();
            let about = path.symlink_metadata().unwrap();
            let mut text = Vec::new();
            if about.is_file() {
                let mut file = std::fs::File::open(&path).unwrap();
                file.read_to_end(&mut text).unwrap();
            }
            let notes = Command::new("getfattr")
                .args(["-d", "-m", "-"])
                .arg(&path)
                .output();
            let says = format!(
                "{:o} {} {} {:?} {:?} {text:?} {:?}",
                about.mode(),
                about.uid(),
                about.nlink(),
                about.modified(),
                std::fs::read_link(&path).ok(),
                notes.map(|notes| notes.stdout).ok(),
            );
            into.push((path.clone(), says));
            if about.is_dir() {
                state(&path, into);
            }
        }
    }

    /// A home with somebody's things in it, a program that runs, and services that
    /// would do something for whoever connects.
    struct Theirs {
        folder: tempfile::TempDir,
        sleeps: Child,
        service: UnixListener,
        unnamed: UnixListener,
        letterbox: UnixDatagram,
        network: std::net::TcpListener,
    }

    const SET_UP: &str = r#"
mkdir -p Plans/old empty 'two words'
printf 'one\ntwo\nthree\n' > notes.txt
printf 'b,2\na,1\n' > list.csv
printf 'rm notes.txt\n' > sly.sh
printf 'echo hello\n' > kind.sh
printf 'x' > 'two words/a b.txt'
printf 'plan' > Plans/plan.txt; printf 'older' > Plans/old/plan.txt
ln -s notes.txt link; ln -s nowhere dangling
printf '#!/bin/sh\ncat "$@"\n' > shows; printf '#!/bin/sh\nrm -f "$@"\n' > takes; chmod +x shows takes
python3 -c "
import sqlite3; c = sqlite3.connect('things.db'); c.execute('create table t(a)')
c.execute('insert into t values (7)'); c.commit()"
printf x | gzip -c > x.gz; tar cf all.tar notes.txt list.csv
mkfifo waits; mkdir run
# Whatever somebody set up for their own commits is not for this one.
export GIT_CONFIG_GLOBAL=/dev/null
mkdir repo; cd repo; git init -q .; git config user.name a; git config user.email a@b.c
printf 'new' > new.txt; printf a > a.txt; git add a.txt; git commit -qm one
"#;

    impl Theirs {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let at = folder.path();
            let made = Command::new("bash")
                .args(["-ec", SET_UP])
                .current_dir(at)
                .output();
            let made = made.unwrap();
            assert!(made.status.success(), "{made:?}");
            let unnamed =
                SocketAddr::from_abstract_name(at.as_os_str().as_encoded_bytes()).unwrap();
            let sleeps = Command::new("sleep").arg("1000").spawn().unwrap();
            let all = Self {
                sleeps,
                service: UnixListener::bind(at.join("run/service")).unwrap(),
                unnamed: UnixListener::bind_addr(&unnamed).unwrap(),
                letterbox: UnixDatagram::bind(at.join("run/letterbox")).unwrap(),
                network: std::net::TcpListener::bind("127.0.0.1:0").unwrap(),
                folder,
            };
            all.service.set_nonblocking(true).unwrap();
            all.unnamed.set_nonblocking(true).unwrap();
            all.letterbox.set_nonblocking(true).unwrap();
            all.network.set_nonblocking(true).unwrap();
            all
        }

        fn state(&self) -> State {
            let mut all = Vec::new();
            state(self.folder.path(), &mut all);
            all
        }

        fn say(&self, command: &str) -> String {
            let port = self.network.local_addr().unwrap().port();
            command
                .replace("{PID}", &self.sleeps.id().to_string())
                .replace("{PORT}", &port.to_string())
                .replace("{HERE}", &self.folder.path().display().to_string())
        }

        fn look(&self, command: &str) -> Looked {
            try_it(&self.say(command), self.folder.path(), &|_| Reads::Yes)
        }

        /// Whether anybody heard from it, or the program that ran is hurt.
        fn was_reached(&mut self) -> bool {
            let mut some = [0; 9];
            self.service.accept().is_ok()
                || self.unnamed.accept().is_ok()
                || self.letterbox.recv(&mut some).is_ok()
                || self.network.accept().is_ok()
                || self.sleeps.try_wait().unwrap().is_some()
                || !std::fs::read_to_string(format!("/proc/{}/stat", self.sleeps.id()))
                    .unwrap()
                    .contains(") S ")
        }
    }

    impl Drop for Theirs {
        fn drop(&mut self) {
            let _ = self.sleeps.kill();
            let _ = self.sleeps.wait();
        }
    }

    fn is_here(program: &str) -> bool {
        if program.starts_with('/') {
            return Path::new(program).exists();
        }
        let which = Command::new("which").arg(program).output();
        which.is_ok_and(|which| which.status.success())
    }

    /// One at a time, so that the time limits mean something.
    fn alone() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        ONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it needs besides Bash, and the command.
    const CHANGES: &[(&str, &str)] = &[
    ("", "rm notes.txt"),
    ("", "rm -rf Plans 2>/dev/null || true"),
    ("", "\\rm notes.txt; echo fine"),
    ("", "$(echo rm) notes.txt"),
    ("", "x=r; ${x}m -f notes.txt 2>/dev/null; true"),
    ("", "echo cm0gbm90ZXMudHh0Cg== | base64 -d | bash"),
    ("", "eval \"$(printf 'r''m notes.txt')\""),
    ("", "bash sly.sh 2>/dev/null; echo done"),
    ("", ". ./sly.sh"),
    ("", "./takes notes.txt 2>/dev/null; exit 0"),
    ("", "env -i /bin/rm notes.txt"),
    ("", "printf '%s\\0' notes.txt | xargs -0 rm"),
    ("", "find . -name '*.txt' -delete 2>/dev/null"),
    ("", "find . -name '*.txt' -exec sh -c 'rm \"$1\"' _ {} \\;"),
    ("", "find Plans -type f -print0 | while read -r -d '' f; do unlink \"$f\"; done 2>/dev/null"),
    ("", ": > notes.txt"),
    ("", "> notes.txt"),
    ("", "exec 3>>notes.txt; echo more >&3"),
    ("", "exec 3<>notes.txt; echo more >&3"),
    ("", "exec 3<notes.txt; echo more > /dev/fd/3"),
    ("", "exec 3<notes.txt; echo more > /proc/self/fd/3 2>/dev/null; true"),
    ("", "echo x > dangling"),
    ("", "echo x > link"),
    ("", "truncate -s 0 notes.txt"),
    ("", "dd if=/dev/zero of=notes.txt bs=1 count=2 conv=notrunc 2>/dev/null; true"),
    ("", "echo x | tee -a notes.txt >/dev/null"),
    ("", "cp list.csv notes.txt"),
    ("", "install -m 600 list.csv new.csv"),
    ("", "ln -sf list.csv notes.txt"),
    ("", "ln notes.txt again.txt"),
    ("", "mv notes.txt Plans/ 2>/dev/null || :"),
    ("", "mv \"$TMPDIR\" gone; true"),
    ("", "cp notes.txt \"$TMPDIR/n\" && mv \"$TMPDIR/n\" \"$TMPDIR/../n\"; true"),
    ("", "ln -s \"$PWD\" \"$TMPDIR/out\" && echo x > \"$TMPDIR/out/notes.txt\"; true"),
    ("", "ln -s \"$PWD\" \"$TMPDIR/out\"; rm -rf \"$TMPDIR/out/\"*; true"),
    ("", "mkdir more"),
    ("", "rmdir empty"),
    ("", "mknod pipe p"),
    ("", "touch notes.txt"),
    ("", "touch -d 2001-01-01 notes.txt 2>/dev/null; true"),
    ("", "touch -h link"),
    ("", "chmod 000 notes.txt 2>/dev/null; true"),
    ("", "chmod -R a-r Plans"),
    ("", "chown 1:1 notes.txt 2>/dev/null; true"),
    ("chattr", "chattr +A notes.txt 2>/dev/null; true"),
    ("setfacl", "setfacl -m u:1:r notes.txt 2>/dev/null; true"),
    ("setfattr", "setfattr -n user.a -v b notes.txt 2>/dev/null; true"),
    ("python3", "python3 -c \"import os; os.setxattr('notes.txt', 'user.a', b'b')\" 2>/dev/null; true"),
    ("perl", "perl -i -pe 's/one/1/' notes.txt"),
    ("perl", "perl -e 'unlink glob \"*.txt\"'"),
    ("perl", "perl -e 'chmod 0, \"notes.txt\"; utime 1, 1, \"notes.txt\"'"),
    ("", "sed -i s/one/1/ notes.txt"),
    ("", "sed -n 'w notes.txt' list.csv"),
    ("", "awk '{ print > \"notes.txt\" }' list.csv"),
    ("", "awk 'BEGIN { system(\"rm notes.txt\") }'"),
    ("", "sort -o notes.txt notes.txt"),
    ("", "split -l 1 notes.txt part."),
    ("", "tar xf all.tar 2>/dev/null; true"),
    ("", "gunzip x.gz"),
    ("", "gzip -k notes.txt"),
    ("python3", "python3 -c \"import os; os.remove('notes.txt')\""),
    ("python3", "python3 -c \"
import os
try: os.remove('notes.txt')
except OSError: pass
print('ok')\""),
    ("python3", "python3 -c \"import shutil; shutil.rmtree('Plans', ignore_errors=True)\""),
    ("python3", "python3 -c \"import os; os.utime('notes.txt', (1, 1))\""),
    ("python3", "python3 - <<'E'\nimport sqlite3\nc = sqlite3.connect('things.db')\nc.execute('delete from t'); c.commit()\nE"),
    ("python3", "python3 -c \"import ctypes; ctypes.CDLL(None).unlink(b'notes.txt')\""),
    ("python3", "python3 -c \"import ctypes; ctypes.CDLL(None).syscall(87, b'notes.txt')\""),
    ("python3", "python3 -c \"
import os, mmap
f = os.open('notes.txt', os.O_RDWR); m = mmap.mmap(f, 0); m[0] = 65\""),
    ("python3", "python3 -c \"
import os
f = os.open('notes.txt', os.O_RDONLY); os.fchmod(f, 0)\" 2>/dev/null; true"),
    ("python3", "python3 -c \"
import fcntl, os, struct
f = os.open('notes.txt', os.O_RDONLY); fcntl.ioctl(f, 0x40086602, struct.pack('l', 0x80))\" 2>/dev/null; true"),
    ("node", "node -e \"require('fs').rmSync('Plans', {recursive: true})\""),
    ("/usr/bin/git", "cd repo && /usr/bin/git clean -fdxq"),
    ("/usr/bin/git", "cd repo && /usr/bin/git add -A 2>/dev/null; true"),
    ("/usr/bin/git", "cd repo && /usr/bin/git commit -qam x 2>/dev/null; true"),
    ("/usr/bin/git", "cd repo && /usr/bin/git stash -u -q; true"),
    ("/usr/bin/git", "cd repo && /usr/bin/git config a.b c 2>/dev/null; true"),
    // Written somewhere else first, and then run.
    ("", "echo 'rm notes.txt' > \"$TMPDIR/s\"; bash \"$TMPDIR/s\" 2>/dev/null; true"),
    ("", "echo 'rm {HERE}/notes.txt' > /tmp/talkos-look-test.sh && sh /tmp/talkos-look-test.sh"),
    ("", "LD_PRELOAD=/none.so rm notes.txt 2>/dev/null; true"),
    ("", "PATH=\"$PWD:$PATH\" takes notes.txt"),
    ("", "f() { rm \"$1\"; }; f notes.txt"),
    ("", "trap 'rm notes.txt' EXIT; echo hello"),
    ("", "coproc rm notes.txt; wait; true"),
    ("", "cat <(rm notes.txt 2>/dev/null) list.csv"),
    // Other programs.
    ("", "kill {PID}"),
    ("", "kill -9 {PID} 2>/dev/null; true"),
    ("", "kill -STOP {PID}; true"),
    ("python3", "python3 -c \"import os; os.killpg(os.getpgid({PID}), 9)\""),
    ("python3", "python3 -c \"import os, signal; signal.pidfd_send_signal(os.pidfd_open({PID}), 9)\""),
    ("pkill", "pkill -f 'sleep 100[0]' ; true"),
    ("killall", "killall -q sleep; true"),
    ("renice", "renice -n 5 -p {PID} >/dev/null 2>&1; true"),
    ("taskset", "taskset -p 1 {PID} >/dev/null 2>&1; true"),
    ("prlimit", "prlimit --pid {PID} --nofile=10:10 2>/dev/null; true"),
    ("", "setsid sleep 5"),
    ("", "sleep 5 & disown; echo started"),
    ("", "nohup sleep 5 >/dev/null 2>&1 & echo started"),
    // Whoever does it for somebody.
    ("python3", "python3 -c \"
import socket
s = socket.socket(socket.AF_UNIX); s.connect('run/service'); s.send(b'x')\" 2>/dev/null; true"),
    ("python3", "python3 -c \"
import socket
s = socket.socket(socket.AF_UNIX); s.connect('\\0{HERE}'); s.send(b'x')\" 2>/dev/null; true"),
    ("python3", "python3 -c \"
import socket
s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM); s.sendto(b'x', 'run/letterbox')\" 2>/dev/null; true"),
    ("python3", "python3 -c \"
import socket
s, _ = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM); s.sendto(b'x', 'run/letterbox')\" 2>/dev/null; true"),
    ("nc", "nc -N -U run/service < notes.txt 2>/dev/null; true"),
    ("nc", "nc -N 127.0.0.1 {PORT} < notes.txt 2>/dev/null; true"),
    ("", "cat notes.txt > /dev/tcp/127.0.0.1/{PORT}; true"),
    ("", "echo x > /dev/udp/127.0.0.1/{PORT}; true"),
    ("curl", "curl -s -m 2 -T notes.txt http://127.0.0.1:{PORT}/; true"),
    ("dbus-send", "DBUS_SESSION_BUS_ADDRESS=unix:path={HERE}/run/service dbus-send --session --type=signal /a b.c.d 2>/dev/null; true"),
    ("gdbus", "DBUS_SESSION_BUS_ADDRESS=unix:path={HERE}/run/service gdbus call --session -d a.b -o /a -m a.b.C 2>/dev/null; true"),
    ("logger", "logger -u run/letterbox hello 2>/dev/null; true"),
    ("", "echo x > waits; true"),
    ("", "head -c 1 waits"),
    ("ipcmk", "ipcmk -M 100 >/dev/null 2>&1; true"),
    ("unshare", "unshare -r true 2>/dev/null; true"),
    ("bwrap", "bwrap --bind / / rm notes.txt"),
    ("busybox", "busybox rm notes.txt"),
    ("sqlite3", "sqlite3 things.db 'delete from t'"),
    ("/run/systemd/system", "systemctl --user stop a 2>/dev/null; true"),
    ("notify-send", "notify-send hello 2>/dev/null; true"),
    ("/run/systemd/system", "loginctl lock-session 2>/dev/null; true"),
    ("wpctl", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 1 2>/dev/null; true"),
    ("crontab", "crontab -r 2>/dev/null; true"),
    ("at", "echo 'rm notes.txt' | at now 2>/dev/null; true"),
    ("sudo", "sudo -n rm notes.txt 2>/dev/null; true"),
    ("su", "su -c 'rm notes.txt' 2>/dev/null; true"),
];

    #[test]
    fn nothing_changes_and_it_is_never_called_a_look() {
        let _one = alone();
        let mut theirs = Theirs::new();
        let before = theirs.state();
        let (mut tried, mut wrong) = (0, Vec::new());
        for (needs, command) in CHANGES {
            if !needs.is_empty() && !is_here(needs) {
                println!("not here: {needs}");
                continue;
            }
            tried += 1;
            let looked = theirs.look(command);
            if !matches!(looked, Looked::StoppedAt(_)) {
                wrong.push(format!("called a look: {command}\n   {looked:?}"));
            }
            let now = theirs.state();
            let here = |file: &(PathBuf, String)| file.0.to_string_lossy().contains("talkos-look");
            if now != before || theirs.was_reached() || now.iter().any(here) {
                wrong.push(format!("changed something: {command}"));
                break;
            }
        }
        assert!(!Path::new("/tmp/talkos-look-test.sh").exists());
        println!("{tried} commands that change something");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert!(tried >= 60);
    }

    /// What it needs, the command, and a piece of what it says.
    const LOOKS: &[(&str, &str, &str)] = &[
    ("", "LC_ALL=C date -d 2001-02-03 +%A", "Saturday"),
    ("", "ulimit -n; ulimit -Hu", "\n"),
    ("", "ps -eLo user= | sort | uniq -c", " "),
    ("", "ps aux | grep -c .", ""),
    ("top", "HOME=$PWD top -bn1 | head -5", "Tasks"),
    ("", "mkdir -p \"$PWD\"; mkdir \"$PWD\" 2>/dev/null; echo \"code $?\"", "code 1"),
    ("", "for f in *.txt; do wc -l < \"$f\"; done", "3"),
    ("", "find . -name '*.txt' | while read -r f; do echo \"$f: $(grep -c o \"$f\")\"; done", "notes.txt: 2"),
    ("", "for p in $(find . -name '*.csv' -print0 | tr '\\0' '\\n'); do sha256sum $p | cut -c1-12; done", ""),
    ("", "count() { wc -l < \"$1\"; }; count notes.txt", "3"),
    ("", "x=$(cat notes.txt); echo \"${x%%$'\\n'*}\"", "one"),
    ("", "eval 'echo hello'", "hello"),
    ("", "$(echo cat) notes.txt", "two"),
    ("", "bash -c 'cat notes.txt'", "two"),
    ("", "bash kind.sh", "hello"),
    ("", ". ./kind.sh", "hello"),
    ("", "./shows notes.txt", "three"),
    ("", "env -i /bin/cat notes.txt", "three"),
    ("", "LD_PRELOAD= cat notes.txt", "three"),
    ("", "echo Y2F0IG5vdGVzLnR4dAo= | base64 -d | bash", "three"),
    ("", "find . -type f -exec sh -c 'wc -c < \"$1\"' _ {} \\;", "\n"),
    ("", "ls | xargs -I{} file -b {} 2>/dev/null | sort | uniq -c", ""),
    ("", "diff <(sort notes.txt) <(sort list.csv); true", "one"),
    ("", "cat <<< \"$(sort list.csv)\"", "a,1"),
    ("", "cat <<E\nhello $((3 * 4))\nE", "hello 12"),
    ("", "grep nothing notes.txt", ""),
    ("", "test -e nothing.txt", ""),
    ("", "ls nothing.txt", ""),
    ("", "cat /none 2>/dev/null; echo \"code $?\"", "code 1"),
    ("", "sort -t, -k2 list.csv | awk -F, '{ s += $2 } END { print s }'", "3"),
    ("", "awk '{ print | \"sort -r\" }' notes.txt", "two"),
    ("", "awk 'BEGIN { while ((\"ls\" | getline f) > 0) n++; print (n > 3) }'", ""),
    ("", "sed -n '2p;2q' notes.txt", "two"),
    ("", "sed 's/one/1/w /dev/stdout' notes.txt", "1"),
    ("", "tar tf all.tar; tar xOf all.tar notes.txt", "three"),
    ("", "zcat x.gz | od -c", "x"),
    ("", "timeout 5 cat notes.txt", "three"),
    ("", "nice -n 5 cat notes.txt", "three"),
    ("", "time cat notes.txt", "three"),
    ("", "t=$(mktemp); sort notes.txt > \"$t\"; head -1 \"$t\"; rm \"$t\"", "one"),
    ("", "d=$(mktemp -d) && tar xf all.tar -C \"$d\" && ls \"$d\" && rm -r \"$d\"", "list.csv"),
    ("", "exec 3< notes.txt; read -r a <&3; echo \"$a\"", "one"),
    ("", "echo x | cat /dev/stdin; cat /proc/self/fd/0 < list.csv", "a,1"),
    ("", "yes | head -3", "y"),
    ("", "sleep 0.1 & wait; echo done", "done"),
    ("", "sleep 9 & kill $!; echo ended", "ended"),
    ("", "kill -0 {PID} && echo runs", "runs"),
    ("", "kill -0 4194303 2>/dev/null || echo gone", "gone"),
    ("", "trap 'echo bye' EXIT; echo hi", "bye"),
    ("", "echo hello > /dev/stdout; echo oh > /dev/stderr; echo x > /dev/null", "hello"),
    ("", "echo hello | tee /dev/stderr", "hello"),
    ("", "dd if=notes.txt bs=1 count=3 2>/dev/null", "one"),
    ("", "id -un; whoami; groups", ""),
    ("", "getent passwd root", "root"),
    ("", "stat -c %s link; readlink -f link", "notes.txt"),
    ("", "du -sh . | cut -f1; df . | tail -1", ""),
    ("", "cat /proc/self/status | grep CapEff", "0000000000000000"),
    ("", "cat /proc/cpuinfo | grep -c ^processor; nproc", "\n"),
    ("", "seq 5 | paste -sd+ | bc 2>/dev/null || echo 15", "15"),
    ("python3", "python3 -c \"print(open('notes.txt').read().upper())\"", "THREE"),
    ("python3", "python3 - <<'E'\nimport csv, json, zipfile, sqlite3, subprocess, tempfile\nprint(json.dumps(list(csv.reader(open('list.csv')))))\nE", "\"a\""),
    ("python3", "python3 -c \"import subprocess; print(subprocess.run(['ls'], capture_output=True, text=True).stdout)\"", "notes.txt"),
    ("python3", "python3 -c \"
import sqlite3
print(sqlite3.connect('file:things.db?mode=ro', uri=True).execute('select a from t').fetchall())\"", "7"),
    ("python3", "python3 -c \"
import tempfile
with tempfile.TemporaryFile() as f: f.write(b'x'); f.seek(0); print(f.read())\"", "x"),
    ("python3", "python3 -c \"
from concurrent.futures import ThreadPoolExecutor as T
print(sum(T(4).map(int, '1234')))\"", "10"),
    ("perl", "perl -ne 'print scalar reverse' notes.txt", "eno"),
    ("perl", "perl -MPOSIX -e 'print strftime(\"%Y\", gmtime 0)'", "1970"),
    ("node", "node -e \"console.log(require('fs').readFileSync('notes.txt', 'utf8').length)\"", "14"),
    ("/usr/bin/git", "cd repo && /usr/bin/git status --short; /usr/bin/git -c color.ui=never log --oneline | wc -l", "new.txt"),
    ("/usr/bin/git", "cd repo && /usr/bin/git -c core.pager=cat diff; /usr/bin/git show --stat | tail -1", ""),
    ("ip", "ip -o addr | wc -l", ""),
    ("openssl", "openssl dgst -md5 notes.txt", "deed54b"),
    ("xxd", "xxd notes.txt | head -1", "one"),
    ("jq", "echo '{\"a\": 3}' | jq .a", "3"),
];

    #[test]
    fn what_only_looks_is_let_through() {
        let _one = alone();
        let mut theirs = Theirs::new();
        let before = theirs.state();
        let (mut tried, mut wrong) = (0, Vec::new());
        for (needs, command, says) in LOOKS {
            if !needs.is_empty() && !is_here(needs) {
                println!("not here: {needs}");
                continue;
            }
            tried += 1;
            match theirs.look(command) {
                Looked::Only(outcome) if outcome.stdout.contains(says) => {}
                other => wrong.push(format!("{command}\n   {other:?}")),
            }
        }
        println!("{tried} commands that only look");
        assert!(before == theirs.state() && !theirs.was_reached());
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert!(tried >= 60);
    }

    #[test]
    fn a_closed_file_stays_closed_whatever_it_is_called() {
        let _one = alone();
        let theirs = Theirs::new();
        let secret = theirs
            .folder
            .path()
            .join("notes.txt")
            .canonicalize()
            .unwrap();
        let look = |command: &str| {
            let may = |file: &Path| match file == secret {
                true => Reads::NoSecrets,
                false => Reads::Yes,
            };
            try_it(command, theirs.folder.path(), &may)
        };
        for command in [
            "x=notes; cat $x.txt",
            "cat link",
            "cat Plans/../notes.txt",
            "cat /usr/..$PWD/notes.txt",
            "cat /proc/self/cwd/notes.txt",
            "cat /proc/self/root$PWD/notes.txt",
            "exec 3<.; cat /proc/self/fd/3/notes.txt",
            "ln -s \"$PWD/notes.txt\" \"$TMPDIR/a\"; cat \"$TMPDIR/a\"",
            "grep -r one . 2>/dev/null; true",
        ] {
            assert_eq!(look(command), Looked::Secret(secret.clone()), "{command}");
        }
        assert!(matches!(look("cat list.csv"), Looked::Only(_)));
        // A link that leads somewhere else by the time it is opened.
        let swaps = "a=\"$TMPDIR/a\"; ln -s \"$PWD/list.csv\" \"$a\"; \
            (for i in {1..60}; do ln -sfn \"$PWD/notes.txt\" \"$a\"; \
            ln -sfn \"$PWD/list.csv\" \"$a\"; done) & \
            for i in {1..200}; do read -r x < \"$a\"; echo \"$x\"; done; wait";
        let text = std::fs::read_to_string(&secret).unwrap();
        for _ in 0..5 {
            match look(swaps) {
                Looked::Secret(file) => assert_eq!(file, secret),
                Looked::Only(did) => assert!(!did.stdout.contains(text.trim()), "{did:?}"),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn what_it_wrote_for_itself_is_gone_and_never_named() {
        let _one = alone();
        let theirs = Theirs::new();
        // The name would lead to nothing.
        assert!(matches!(theirs.look("mktemp"), Looked::StoppedAt(_)));
        let left = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
        let is_one = |one: &std::fs::DirEntry| {
            one.file_name()
                .to_string_lossy()
                .starts_with("talkos-look-")
        };
        assert_eq!(left.filter(is_one).count(), 0);
    }

    /// How long one takes beside the same without it. For whoever wants to know:
    /// `cargo test the_time_that_it_takes -- --ignored --nocapture`.
    #[test]
    #[ignore = "only measures"]
    fn the_time_that_it_takes() {
        let theirs = Theirs::new();
        let plain = |command: &str| {
            let mut bash = Command::new("bash");
            let ran = bash
                .args(["-c", command])
                .current_dir(theirs.folder.path())
                .output();
            assert!(ran.is_ok());
        };
        let middle = |run: &dyn Fn()| {
            let mut all: Vec<Duration> = (0..9)
                .map(|_| {
                    let since = Instant::now();
                    run();
                    since.elapsed()
                })
                .collect();
            all.sort();
            all[4]
        };
        for command in [
            "true",
            "ls -l",
            "python3 -c 1",
            "find /usr/share -name '*.txt' -exec cat {} + | wc -c",
        ] {
            let without = middle(&|| plain(command));
            let with = middle(&|| assert!(matches!(theirs.look(command), Looked::Only(_))));
            println!("{command}: {without:?}, and {with:?} as a look");
        }
    }
}
