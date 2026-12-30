// ============================================================================
// File: talkos-service/src/off_disk.rs
// Module: Off the Disk (private chats)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps what is only in memory from reaching the disk by another way.
//
// Memory gets onto a disk by itself in two ways: when it runs short, Linux
// moves some of it to the swap file, and when a program crashes, a report
// holds a copy of what it had in memory. While a private chat is going on,
// neither may happen to the programs that hold its words.
//
//   - Swap: Linux sorts programs into groups ("cgroups"), and each group has a
//     file with the most swap it may use. That is set to 0 and put back later.
//   - Which groups: the service, the model that runs next to it, and the
//     program that the person types in.
//   - Limit: only groups that belong to the user can be changed.
// ============================================================================

use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// Where Linux shows its groups of programs as folders.
const GROUPS: &str = "/sys/fs/cgroup";
/// The file in each of them that says how much of it may go to swap.
const LIMIT: &str = "memory.swap.max";

/// The groups of programs that may not be swapped out right now, and what
/// their limit was before.
#[derive(Default)]
pub struct OffDisk {
    before: HashMap<PathBuf, String>,
    on: bool,
}

impl OffDisk {
    /// Turns the protection on or off. Called after every request.
    ///
    /// `private` says whether the chat is a private one now, and `who` is the
    /// number of the program that made the request. Being called again with
    /// the same answer changes nothing, except that a new window is held too.
    pub fn set(&mut self, private: bool, who: Option<i32>) {
        if private {
            self.on = true;
            no_crash_report(true);
            let own = group_of(std::process::id() as i32);
            // The model runs next to us, when it is one we put there.
            let model = own
                .as_ref()
                .and_then(|own| own.parent())
                .map(|beside| beside.join("talkos-ollama.service"));
            let window = who.and_then(group_of);
            for group in [own, model, window].into_iter().flatten() {
                self.hold(&group);
            }
        // `take` reads `on` and sets it to false in one step, so the limits
        // are put back only once.
        } else if std::mem::take(&mut self.on) {
            for (group, limit) in self.before.drain() {
                let _ = std::fs::write(group.join(LIMIT), limit);
            }
            no_crash_report(false);
        }
    }

    /// Forbids swap for one group and notes what its limit was. A group that
    /// is held already, or that can not be read or changed, is left alone.
    fn hold(&mut self, group: &Path) {
        // Without this, a second call would note our own 0 as the limit from
        // before.
        if self.before.contains_key(group) {
            return;
        }
        let file = group.join(LIMIT);
        let Ok(limit) = std::fs::read_to_string(&file) else {
            return;
        };
        // Refused for a group that isn't the user's own, like that of a
        // program installed for the whole computer.
        if std::fs::write(&file, "0").is_ok() {
            self.before.insert(group.to_path_buf(), limit);
        }
    }
}

impl Drop for OffDisk {
    /// Puts everything back when the value goes away.
    fn drop(&mut self) {
        self.set(false, None);
    }
}

/// Returns the folder of the group that this program is in, or None if it is
/// gone.
fn group_of(process: i32) -> Option<PathBuf> {
    let groups = std::fs::read_to_string(format!("/proc/{process}/cgroup")).ok()?;
    group_in(&groups)
}

/// Finds the group in the text of /proc/PID/cgroup. The line that starts with
/// "0::" is the one of cgroup version 2, the only one that is used here. The
/// topmost group gives None.
fn group_in(groups: &str) -> Option<PathBuf> {
    let path = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
    (!path.is_empty()).then(|| Path::new(GROUPS).join(path))
}

/// Turns crash reports off for this process, or back on.
///
/// `on` is true when there may be no report, because it would hold a copy of
/// all that is in memory.
pub fn no_crash_report(on: bool) {
    let dumpable: libc::c_ulong = if on { 0 } else { 1 };
    // SAFETY: takes numbers only, and changes nothing but this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, dumpable, 0, 0, 0);
    }
}

/// The program at the other end of the line.
///
/// Returns its process number. The system says it, so the other side can not
/// claim another one.
pub fn who_is(stream: &UnixStream) -> Option<i32> {
    let mut who = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `who` is as big as `size` says and lives until the call returns.
    let found = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::from_mut(&mut who).cast(),
            &mut size,
        )
    };
    (found == 0 && who.pid > 0).then_some(who.pid)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Holding a group twice still puts back the limit from before, and not
    /// our own 0.
    #[test]
    fn a_limit_is_set_once_and_put_back() {
        let group = tempfile::tempdir().unwrap();
        let file = group.path().join(LIMIT);
        std::fs::write(&file, "max\n").unwrap();
        let mut off_disk = OffDisk::default();
        off_disk.on = true;
        off_disk.hold(group.path());
        off_disk.hold(group.path());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "0");
        off_disk.set(false, None);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "max\n");
    }

    /// The group is read from a real line, and the topmost group and version 1
    /// give None.
    #[test]
    fn the_group_of_a_program_is_found() {
        let text = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/talkosd.service\n";
        let group = group_in(text).unwrap();
        assert!(group.ends_with("app.slice/talkosd.service"));
        assert_eq!(group_in("0::/\n"), None);
        assert_eq!(group_in("5:cpu:/x\n"), None);
    }

    /// Both ends of this socket are in the test itself, so its own number has
    /// to come back.
    #[test]
    fn the_other_end_of_a_line_has_a_name() {
        let (one, _other) = UnixStream::pair().unwrap();
        assert_eq!(who_is(&one), Some(std::process::id() as i32));
    }
}

// END OF FILE
