// ============================================================================
// File: talkos-core/src/core/exec/keeper.rs
// Module: The Keeper (first process of a shared session)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The first process of a session that commands share, and that `sudo`
// remembers a password for. one_job.rs starts it and gives it orders.
//
//   - Whoever gives orders here has what that password opens. So the keeper
//     is this program itself and not a shell: nothing else of the same person
//     can look into it.
//   - Its orders come over a socket, which has no name and which nobody can
//     open from outside. A pipe or a file could be opened, or changed between
//     writing and reading.
//   - What it answers are short lines: "ready", "p" and a process number,
//     "n" and why it did not start, "x" and the exit code, "open" or "shut".
//   - It needs a program whose `main` calls `can_keep` and `keep`.
// ============================================================================

use super::lock;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// What the program is started with to be the keeper of a session.
pub const KEEP: &str = "--keep-a-session";

// ============================================================================
// Initialization: Starting a Keeper
// ============================================================================

/// Its end of the socket.
pub(super) const SOCKET: RawFd = 3;
/// Bash writes down here what it starts.
const TRACE: RawFd = 9;
/// While a command waits or works, the password would grow old.
const MADE_NEW: Duration = Duration::from_secs(4 * 60);
/// Longer than any command line there can be.
const LONGEST: usize = 4 * 1024 * 1024;

/// How to start this program as the keeper. Without it there are no sessions.
static STARTED_BY: OnceLock<(PathBuf, Vec<OsString>)> = OnceLock::new();

/// Says that this program can be the keeper. It is for a program whose `main`
/// hands over to [`keep`] when it is started with [`KEEP`].
pub fn can_keep() {
    // This path leads to the program that runs now, also right after an
    // update has replaced its file.
    is_started_by("/proc/self/exe".into(), vec![KEEP.into()]);
}

/// Notes how a keeper is started. Only the first call counts.
pub(super) fn is_started_by(program: PathBuf, arguments: Vec<OsString>) {
    let _ = STARTED_BY.set((program, arguments));
}

/// Returns the command that starts a keeper, with a clean environment. None if
/// this program can't be one.
pub(super) fn command() -> Option<Command> {
    let (program, arguments) = STARTED_BY.get()?;
    let mut keeper = Command::new(program);
    keeper
        .args(arguments)
        .env_remove(crate::core::keys::IN_THE_ENVIRONMENT);
    for (name, _) in std::env::vars_os() {
        if slips_something_in(&name.to_string_lossy()) {
            keeper.env_remove(&name);
        }
    }
    let theirs = std::env::var("PATH").unwrap_or_default();
    // The programs of the computer come before those of a home folder.
    keeper
        .env("PATH", format!("{THE_COMPUTERS}:{theirs}"))
        .env("TERM", "dumb");
    Some(keeper)
}

/// The folders with the programs of the computer.
const THE_COMPUTERS: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Returns true for a variable that makes a program run something else before
/// what it's there for.
fn slips_something_in(name: &str) -> bool {
    ["LD_", "BASH", "PYTHON", "PERL", "RUBY", "GCONV_", "SUDO_"]
        .iter()
        .any(|start| name.starts_with(start))
        || ["ENV", "IFS", "PS4", "SHELLOPTS", "CDPATH", "GLOBIGNORE"].contains(&name)
}

// ============================================================================
// Integration Points: The Side That Gives Orders
// ============================================================================

/// Sends one more command to the session.
///
/// `line` is for Bash and runs in `cwd`. `ends` are the open files for its
/// output, its errors and its trace. `inside` puts it under the rules of
/// [`super::lock`].
pub(super) fn order(
    to: &UnixStream,
    line: &str,
    cwd: &Path,
    ends: [RawFd; 3],
    inside: bool,
) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let cwd = cwd.as_os_str().as_bytes();
    let mut all = Vec::with_capacity(8 + cwd.len() + line.len());
    // The length of each part goes first, so the other side knows where it
    // ends.
    for part in [cwd, line.as_bytes()] {
        let long = u32::try_from(part.len()).map_err(std::io::Error::other)?;
        all.extend_from_slice(&long.to_ne_bytes());
        all.extend_from_slice(part);
    }
    // The open files travel together with one byte. One byte can't be cut in
    // two, so either all of it arrives or nothing.
    let sign = if inside { ORDER_INSIDE } else { ORDER };
    send_files(to, ends, sign)?;
    (&mut &*to).write_all(&all)
}

/// Let the password go after so many seconds.
const LET_GO: u8 = b'u';
/// Is there a password that counts?
const IS_IT_OPEN: u8 = b'q';
/// A command follows.
const ORDER: u8 = b'o';
/// With the rules of [`super::lock`].
const ORDER_INSIDE: u8 = b'i';

/// Tells the keeper to let the password go after so many seconds.
///
/// Whatever is at work is finished first. What it starts after that is asked
/// for a password again.
pub(super) fn let_go_after(to: &UnixStream, seconds: u64) -> std::io::Result<()> {
    let mut all = [LET_GO; 9];
    all[1..].copy_from_slice(&seconds.to_ne_bytes());
    (&mut &*to).write_all(&all)
}

/// Asks whether a password counts right now. The keeper says "open" or
/// "shut".
pub(super) fn ask_if_open(to: &UnixStream) -> std::io::Result<()> {
    (&mut &*to).write_all(&[IS_IT_OPEN])
}

/// Returns the time since the computer started. This clock goes on while the
/// computer sleeps, and nobody can set it.
pub(super) fn since_the_start() -> Duration {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: plain system call on one local.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) };
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

// ============================================================================
// Internal Helpers: Sending Open Files
// ============================================================================

/// More bytes than the control part of a message with three descriptors needs.
const ROOM: usize = 64;

/// The memory for that control part. The kernel wants it to begin at an address
/// that can be divided by 8.
#[repr(align(8))]
struct Room([u8; ROOM]);

/// Sends three open files and one byte that says what they are for.
///
/// The kernel gives the other process its own descriptors for the same files.
/// That only works in the control part of a message (SCM_RIGHTS).
fn send_files(to: &UnixStream, files: [RawFd; 3], sign: u8) -> std::io::Result<()> {
    let mut byte = [sign];
    let mut part = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = Room([0; ROOM]);
    let size = std::mem::size_of_val(&files) as u32;
    // SAFETY: the message points at locals that outlive the call, and the room
    // for three descriptors is there.
    let sent = unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = libc::CMSG_SPACE(size) as _;
        let head = libc::CMSG_FIRSTHDR(&message);
        (*head).cmsg_level = libc::SOL_SOCKET;
        (*head).cmsg_type = libc::SCM_RIGHTS;
        (*head).cmsg_len = libc::CMSG_LEN(size) as _;
        std::ptr::copy_nonoverlapping(files.as_ptr(), libc::CMSG_DATA(head).cast(), files.len());
        libc::sendmsg(to.as_raw_fd(), &message, libc::MSG_NOSIGNAL)
    };
    match sent {
        1 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Waits for the next message and returns its first byte, with the files that
/// belong to an order. None when the other end is gone.
fn receive(from: &UnixStream) -> std::io::Result<Option<(u8, Option<[OwnedFd; 3]>)>> {
    let mut byte = [0u8];
    let mut part = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = Room([0; ROOM]);
    let mut files: [RawFd; 3] = [-1; 3];
    // SAFETY: as above. The numbers are copied only when three came.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = ROOM as _;
        // CMSG_CLOEXEC closes the files at the start of another program, from
        // the first moment on. So no command gets those of another.
        let got = libc::recvmsg(from.as_raw_fd(), &mut message, libc::MSG_CMSG_CLOEXEC);
        if got < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if got == 0 {
            return Ok(None);
        }
        if ![ORDER, ORDER_INSIDE].contains(&byte[0]) {
            return Ok(Some((byte[0], None)));
        }
        let head = libc::CMSG_FIRSTHDR(&message);
        let size = std::mem::size_of_val(&files) as u32;
        if head.is_null()
            || (*head).cmsg_type != libc::SCM_RIGHTS
            || (*head).cmsg_len as usize != libc::CMSG_LEN(size) as usize
        {
            return Err(std::io::Error::other("an order without its files"));
        }
        std::ptr::copy_nonoverlapping(
            libc::CMSG_DATA(head).cast(),
            files.as_mut_ptr(),
            files.len(),
        );
        // From here on they are closed by themselves when nobody needs them.
        let files = files.map(|fd| OwnedFd::from_raw_fd(fd));
        Ok(Some((byte[0], Some(files))))
    }
}

/// What the other side wants.
enum Said {
    Run(Order),
    LetGoAfter(u64),
    IsItOpen,
}

/// A command to run.
struct Order {
    line: OsString,
    cwd: PathBuf,
    /// Where its output, its errors and its trace go.
    ends: [OwnedFd; 3],
    inside: bool,
}

/// Reads the next message whole. Returns None when the other end is gone, and
/// an error when it makes no sense.
fn next_order(from: &UnixStream) -> std::io::Result<Option<Said>> {
    use std::os::unix::ffi::OsStringExt;
    let (inside, ends) = match receive(from)? {
        None => return Ok(None),
        Some((sign, Some(ends))) => (sign == ORDER_INSIDE, ends),
        Some((IS_IT_OPEN, _)) => return Ok(Some(Said::IsItOpen)),
        Some((LET_GO, _)) => {
            let mut seconds = [0u8; 8];
            (&mut &*from).read_exact(&mut seconds)?;
            return Ok(Some(Said::LetGoAfter(u64::from_ne_bytes(seconds))));
        }
        Some(_) => return Err(std::io::Error::other("nothing I know")),
    };
    let part = || -> std::io::Result<Vec<u8>> {
        let mut long = [0u8; 4];
        (&mut &*from).read_exact(&mut long)?;
        let long = u32::from_ne_bytes(long) as usize;
        if long > LONGEST {
            return Err(std::io::Error::other("too long"));
        }
        let mut text = vec![0; long];
        (&mut &*from).read_exact(&mut text)?;
        Ok(text)
    };
    let cwd = PathBuf::from(OsString::from_vec(part()?));
    let line = OsString::from_vec(part()?);
    Ok(Some(Said::Run(Order {
        line,
        cwd,
        ends,
        inside,
    })))
}

// ============================================================================
// Public API: Being the Keeper
// ============================================================================

/// Makes this process one that others can't look into. It has to come before
/// it says that it's there.
fn close_the_curtains() -> std::io::Result<()> {
    // SAFETY: plain system calls.
    unsafe {
        // A process that is not "dumpable" can't be read by other programs of
        // the same person. The socket is not handed on to what it starts.
        if libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) != 0
            || libc::fcntl(SOCKET, libc::F_SETFD, libc::FD_CLOEXEC) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        /// A handler that does nothing, so the signal does not end the keeper.
        extern "C" fn nothing(_: libc::c_int) {}
        // Ctrl+C is for what it started. A handler is gone after exec, so that
        // gets it the usual way.
        libc::signal(
            libc::SIGINT,
            nothing as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
    Ok(())
}

/// Is the first process of a session until whoever started it is done, and
/// never returns. Its terminal is at 0, and the socket at 3.
pub fn keep() -> ! {
    let ended = close_the_curtains().and_then(|()| {
        // SAFETY: that is where the one who started this has put it, and
        // nothing else here knows of the number.
        let socket = unsafe { UnixStream::from_raw_fd(SOCKET) };
        keep_on(&socket)
    });
    std::process::exit(i32::from(ended.is_err()));
}

/// Works through the orders until the other side is gone, or the time is over
/// and nothing runs any more.
///
/// It returns an error only when it can't answer any more.
fn keep_on(socket: &UnixStream) -> std::io::Result<()> {
    let say = |text: String| (&mut &*socket).write_all(text.as_bytes());
    say("ready\n".into())?;
    // `made_new` is when the password was typed or made new, and `making` is
    // the `sudo` that does that. `until` is when it has to be forgotten.
    let mut made_new = Instant::now();
    let mut making: Option<Child> = None;
    let mut at_work: Option<Child> = None;
    // Nothing to forget before the first command.
    let mut begun = false;
    let mut until: Option<Duration> = None;
    loop {
        // 1. Has the command ended? Then the other side hears its exit code.
        if let Some(status) = at_work.as_mut().and_then(|c| c.try_wait().transpose()) {
            at_work = None;
            let code = status?
                .code()
                .map_or(String::new(), |code| code.to_string());
            say(format!("x {code}\n"))?;
        }
        if let Some(Ok(Some(_)) | Err(_)) = making.as_mut().map(Child::try_wait) {
            making = None;
        }
        // 2. Is the time over? Then the password goes at once, and the keeper
        //    itself when the last command is through.
        if until.is_some_and(|until| since_the_start() >= until) {
            if begun {
                begun = false;
                forget();
            }
            if at_work.is_none() {
                return Ok(());
            }
        }
        // 3. Has it been a while? "sudo -n -v" makes the time start again and
        //    never asks.
        if begun && making.is_none() && made_new.elapsed() >= MADE_NEW {
            made_new = Instant::now();
            making = sudo(&["-n", "-v"]).ok();
        }
        // 4. Wait for an order. Without news it goes round again: every 4
        //    milliseconds while something runs, so its end is noticed at once,
        //    and else every 2 seconds.
        let wait = if at_work.is_some() || making.is_some() {
            4
        } else {
            2000
        };
        let mut looks = libc::pollfd {
            fd: socket.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: plain system call on one local.
        if unsafe { libc::poll(&mut looks, 1, wait) } <= 0 {
            continue;
        }
        let order = match next_order(socket).unwrap_or_default() {
            Some(Said::Run(order)) => order,
            Some(Said::LetGoAfter(seconds)) => {
                let at = since_the_start().saturating_add(Duration::from_secs(seconds));
                // It can only get shorter.
                until = Some(until.map_or(at, |until| until.min(at)));
                continue;
            }
            Some(Said::IsItOpen) => {
                let counts = begun
                    && sudo(&["-n", "-v"])
                        .and_then(|mut looks| looks.wait())
                        .is_ok_and(|status| status.success());
                say(if counts { "open\n" } else { "shut\n" }.into())?;
                continue;
            }
            // Whoever wanted something is gone, or is done. What still runs
            // goes on, and has nobody's password any more.
            None => {
                if begun {
                    forget();
                }
                return Ok(());
            }
        };
        if !begun {
            begun = true;
            made_new = Instant::now();
        }
        match start(order) {
            Ok(child) => {
                say(format!("p {}\n", child.id()))?;
                at_work = Some(child);
            }
            Err(e) => say(format!("n {}\n", e.to_string().replace('\n', " ")))?,
        }
    }
}

/// Has `sudo` forget the password of this session, and waits until it has.
fn forget() {
    let _ = sudo(&["-k"]).and_then(|mut forgets| forgets.wait());
}

/// Starts `sudo` for the keeper itself. Nobody sees what it says.
fn sudo(arguments: &[&str]) -> std::io::Result<Child> {
    Command::new("sudo")
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// Starts Bash with an order, and returns the process.
///
/// It is started without the files that people adapt their own Bash with.
fn start(order: Order) -> std::io::Result<Child> {
    let [out, err, trace] = order.ends;
    let mut bash = Command::new("bash");
    bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c"])
        .arg(&order.line)
        .current_dir(&order.cwd)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    // Everything that needs memory is done here. Between fork and exec only
    // plain system calls are allowed.
    let writes = trace.as_raw_fd();
    let rules = order.inside.then(|| lock::For::AModel.mine()).flatten();
    if rules.is_some() {
        bash.env(lock::OPEN_LINE.0, lock::OPEN_LINE.1);
    }
    // SAFETY: only a system call that is allowed between fork and exec, on a
    // descriptor that is open at that point.
    unsafe {
        bash.pre_exec(move || {
            // When it is that number already, dup2 does nothing and it would
            // close at the start of Bash.
            let kept = match writes {
                TRACE => libc::fcntl(TRACE, libc::F_SETFD, 0),
                _ => libc::dup2(writes, TRACE),
            };
            match kept {
                -1 => Err(std::io::Error::last_os_error()),
                // The rules come last, because nothing before them has to fit
                // them.
                _ => rules.as_deref().map_or(Ok(()), lock::enter),
            }
        });
    }
    bash.spawn()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const AS_A_KEEPER: &str = "TALKOS_TEST_KEEPS_A_SESSION";

    /// The tests are their own keeper: this one, started with a mark.
    pub fn set_up() {
        let me = std::env::current_exe().unwrap();
        let this = "core::exec::keeper::tests::keeps_a_session_when_told_to";
        is_started_by(
            me,
            ["--exact", this, "--nocapture"]
                .map(OsString::from)
                .to_vec(),
        );
    }

    /// Marks the command as one that starts a keeper, see `set_up`.
    pub fn mark(keeper: &mut Command) {
        keeper.env(AS_A_KEEPER, "1");
    }

    /// Is no real test: started with the mark it is the keeper, and else it
    /// does nothing.
    #[test]
    fn keeps_a_session_when_told_to() {
        if std::env::var_os(AS_A_KEEPER).is_some() {
            keep();
        }
    }

    /// Checks which variables are taken out of the environment and which stay.
    #[test]
    fn nothing_is_slipped_in_by_a_name() {
        for name in [
            "LD_PRELOAD",
            "BASH_ENV",
            "BASH_FUNC_sudo%%",
            "PS4",
            "PYTHONPATH",
        ] {
            assert!(slips_something_in(name), "{name}");
        }
        for name in ["LANG", "HOME", "DISPLAY", "https_proxy", "XDG_RUNTIME_DIR"] {
            assert!(!slips_something_in(name), "{name}");
        }
    }
}

// END OF FILE
