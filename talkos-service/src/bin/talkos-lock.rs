// ============================================================================
// File: talkos-service/src/bin/talkos-lock.rs
// Module: Folder Lock Helper (program)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Puts in place which folders Paco is kept out of, for the person who asks.
//
//   - Why a program of its own: only the administrator can load such rules, so
//     this small helper has that right and the rest of TalkOS does not.
//   - How it starts: systemd listens on a socket and starts one copy for each
//     question (packaging/talkos-lock.socket). It answers once and ends.
//   - Whom it believes: only the kernel, which says which account is at the
//     other end. Nothing in the question itself can name another person.
//   - The rules and the talk over the socket are in
//     talkos_core::core::exec::lock. This file only finds out who asks.
// ============================================================================

use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::ExitCode;

use talkos_core::core::exec::lock;

/// Answers the one question on standard input. The exit code is failure when
/// it is not clear who asks, or when the rules could not be put in place.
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
///
/// Returns the number of the account and the real path of the home folder, or
/// None if the system can not tell, or if it is the administrator.
fn who(asked: &UnixStream) -> Option<(u32, PathBuf)> {
    let mut them = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    // The size goes in as what we have room for, and the system writes back
    // how much it filled in.
    let mut long = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: plain system calls on locals. `getpwuid` answers with a place
    // in memory that its next call writes over. The path is copied out of it
    // before that, and this program has no second thread that could ask.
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

// END OF FILE
