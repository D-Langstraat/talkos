//! Settings of the desktop announce themselves: their file is replaced when
//! one changes. So nothing has to look again and again, and the moment is the
//! right one.

use std::ffi::CString;
use std::io::{Error, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// Someone who pulls at a slider changes it many times.
const QUIET: Duration = Duration::from_secs(3);
const LONGEST: Duration = Duration::from_secs(30);

pub struct Watch(OwnedFd);

impl Watch {
    /// The folder with that file, usually `~/.config/dconf`.
    pub fn on(folder: &Path) -> Result<Self> {
        let folder = CString::new(folder.as_os_str().as_bytes()).map_err(Error::other)?;
        // SAFETY: plain system calls, each checked. The descriptor is owned as
        // soon as it exists.
        unsafe {
            let fd = libc::inotify_init1(libc::IN_CLOEXEC);
            if fd < 0 {
                return Err(Error::last_os_error());
            }
            let ours = OwnedFd::from_raw_fd(fd);
            let what = libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE;
            if libc::inotify_add_watch(fd, folder.as_ptr(), what) < 0 {
                return Err(Error::last_os_error());
            }
            Ok(Self(ours))
        }
    }

    fn comes_within(&self, wait: i32) -> Result<bool> {
        let mut looks = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let mut news = [0u8; 4096];
        // SAFETY: plain system calls on locals of that size.
        unsafe {
            match libc::poll(&mut looks, 1, wait) {
                0 => return Ok(false),
                n if n < 0 => return Err(Error::last_os_error()),
                _ => {}
            }
            match libc::read(looks.fd, news.as_mut_ptr().cast(), news.len()) {
                n if n < 0 => Err(Error::last_os_error()),
                _ => Ok(true),
            }
        }
    }

    /// Until something changed and it is quiet again.
    pub fn wait(&self) -> Result<()> {
        while !self.comes_within(-1)? {}
        let begun = Instant::now();
        while begun.elapsed() < LONGEST && self.comes_within(QUIET.as_millis() as i32)? {}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_heard_and_many_at_once_are_one() {
        let folder = tempfile::tempdir().unwrap();
        let watch = Watch::on(folder.path()).unwrap();
        assert!(!watch.comes_within(20).unwrap());
        for _ in 0..3 {
            let new = folder.path().join("user.1");
            std::fs::write(&new, "x").unwrap();
            std::fs::rename(&new, folder.path().join("user")).unwrap();
        }
        assert!(watch.comes_within(2000).unwrap());
        assert!(!watch.comes_within(20).unwrap());
    }
}
