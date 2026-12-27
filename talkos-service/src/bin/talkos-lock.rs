//! Puts in place which folders Paco is kept out of, for the person who asks.
//! Started by the system for one question at a time, see
//! `talkos_core::core::exec::lock`.

use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::ExitCode;

use talkos_core::core::exec::lock;

fn main() -> ExitCode {
    // SAFETY: the system puts the socket there and nothing else here uses it.
    let asked = unsafe { UnixStream::from_raw_fd(0) };
    let Some((uid, home)) = who(&asked) else {
        return ExitCode::FAILURE;
    };
    match lock::answer(asked, uid, &home) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// The person at the other end, as the system knows them, and their home.
fn who(asked: &UnixStream) -> Option<(u32, PathBuf)> {
    let mut them = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut long = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: plain system calls on locals. The name is copied before anything
    // else asks for one.
    unsafe {
        let got = libc::getsockopt(
            asked.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::from_mut(&mut them).cast(),
            &mut long,
        );
        // Nobody works as the administrator all day.
        if got != 0 || them.uid == 0 {
            return None;
        }
        let entry = libc::getpwuid(them.uid);
        if entry.is_null() || (*entry).pw_dir.is_null() {
            return None;
        }
        let home = std::ffi::CStr::from_ptr((*entry).pw_dir);
        let home = std::fs::canonicalize(home.to_str().ok()?).ok()?;
        Some((them.uid, home))
    }
}
