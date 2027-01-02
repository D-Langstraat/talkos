//! What the system itself keeps Paco's commands out of.
//!
//! Reading a command first is not enough to be sure of a folder: there is
//! always one more way to write it. So a command that Paco starts for himself
//! runs with rules that the kernel holds, whatever the command does and as
//! whom. They go with it into everything it starts, `sudo` too. What a person
//! typed, and an app they opened, is outside of it.
//!
//! The rules can only be put in place by the administrator, so a small helper
//! does that ([`answer`]). All it can do is to say again which folders these
//! rules name, for whoever asks and nobody else.

use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Where the helper listens.
pub const SOCKET: &str = "/run/talkos-lock.sock";
/// The folder in the home folder that he never sees.
pub const PRIVATE: &str = "Private";
/// More than anyone has, and little enough for the kernel.
const MOST: usize = 64;
const LONGEST: u64 = 64 * 1024;

/// Folders with a rule of their own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folders {
    /// He may look, and change nothing.
    pub read_only: Vec<PathBuf>,
    /// Inside one of those, and he may change it all the same.
    pub open: Vec<PathBuf>,
    /// Not even look.
    pub closed: Vec<PathBuf>,
}

/// The rules are in place in this session.
static HOLDS: AtomicBool = AtomicBool::new(false);
/// The folders of the last try, and when that was.
static LAST: Mutex<Option<(Folders, Instant)>> = Mutex::new(None);
/// The program behind [`SOCKET`].
const HELPER: &str = "/usr/lib/talkos/lock";

thread_local! {
    static WHOSE: Cell<For> = const { Cell::new(For::Them) };
}

/// What this starts runs with these rules. Inside of a model's command
/// everything is the model's.
pub fn as_one_of<T>(whose: For, work: impl FnOnce() -> T) -> T {
    let before = WHOSE.get();
    if !matches!(before, For::AModel | For::ForLater) {
        WHOSE.set(whose);
    }
    let done = work();
    WHOSE.set(before);
    done
}

/// Can it get around the rules, by what it is for? One kind sets up what
/// starts by itself later, others work on a whole disk or have a service do it
/// that holds to no folder. The rules keep a model from all of that until
/// somebody said yes to just this. A command that hides it isn't found here,
/// and is kept from it.
pub fn gets_around(command: &str) -> Option<For> {
    const LATER: &[&str] = &[
        "/etc/udev",
        "/etc/init.d",
        "/etc/rc.local",
        "/etc/environment",
        "/etc/anacron",
        "/etc/dbus-1",
        "/etc/polkit-1",
        "/etc/xdg",
        "apt.conf.d",
        "motd.d",
        "dispatcher.d",
        "bash.bashrc",
        "/etc/systemd/",
        "systemd/system/",
        "systemd/user",
        "/etc/cron",
        "/spool/cron",
        "/etc/profile",
        ".bashrc",
        ".bash_aliases",
        ".bash_profile",
        ".bash_login",
        ".bash_logout",
        ".profile",
        ".zshrc",
        ".xprofile",
        ".pam_environment",
        "/autostart",
        "/environment.d",
        "/dbus-1/",
        "/etc/ld.so",
        "share/applications",
        "gnome-shell/extensions",
    ];
    // Not what only lists disks.
    const BELOW: &[&str] = &[
        "mount",
        "umount",
        "fdisk",
        "sfdisk",
        "cfdisk",
        "gdisk",
        "sgdisk",
        "parted",
        "blkid",
        "cryptsetup",
        "wipefs",
        "fsck",
        "e2fsck",
        "resize2fs",
        "tune2fs",
        "e2label",
        "badblocks",
        "dumpe2fs",
        "ddrescue",
        "testdisk",
        "photorec",
        "hdparm",
        "smartctl",
        "nvme",
        "lvm",
        "pvcreate",
        "vgcreate",
        "lvcreate",
        "lvextend",
        "mdadm",
        "losetup",
        "swapon",
        "mkswap",
        "btrfs",
        "zpool",
        "zfs",
        "ntfsfix",
        "partprobe",
        "docker",
        "podman",
        "lxc",
        "lxd",
        "incus",
        "virsh",
        "virt-install",
        "unshare",
        "nsenter",
        "bwrap",
        "chroot",
        "strace",
        "gdb",
        "ltrace",
        "modprobe",
        "insmod",
        "rmmod",
        "apparmor_parser",
        "aa-disable",
        "aa-complain",
        "aa-enforce",
    ];
    // The program of each part, and what comes right after it.
    let parts: Vec<(&str, &str)> = command
        .split([';', '|', '&', '(', '\n'])
        .filter_map(|part| {
            let mut words = part
                .split_whitespace()
                .skip_while(|word| ["sudo", "nohup", "time", "-n", "-E"].contains(word));
            let name = words.next()?.rsplit('/').next()?;
            let after = words.find(|word| !word.starts_with('-'));
            Some((name, after.unwrap_or_default()))
        })
        .collect();
    let one = |any: &[&str]| parts.iter().any(|(name, _)| any.contains(name));
    let two = |name: &str, any: &[&str]| parts.iter().any(|p| p.0 == name && any.contains(&p.1));
    const RAW: &[&str] = &[
        "/dev/sd",
        "/dev/nvme",
        "/dev/vd",
        "/dev/mmcblk",
        "/dev/mapper",
        "/dev/loop",
    ];
    if one(BELOW)
        || parts.iter().any(|(name, _)| name.starts_with("mkfs"))
        || RAW.iter().any(|disk| command.contains(disk))
        || two("flatpak", &["run"])
        || two("snap", &["run"])
    {
        return Some(For::Them);
    }
    let enables = ["enable", "reenable", "link", "edit", "set-environment"];
    let later = LATER.iter().any(|place| command.contains(place))
        || one(&[
            "crontab",
            "at",
            "batch",
            "systemd-run",
            "ldconfig",
            "update-alternatives",
        ])
        || two("systemctl", &enables);
    later.then_some(For::ForLater)
}

/// Starts a little program of ours under the rules for a look: it reads what
/// it was given, changes nothing and talks to nobody. Without the rules on
/// this computer it starts as it is.
pub fn only_a_look(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let Some(rules) = as_one_of(For::ALook, wanted) else {
        return;
    };
    // SAFETY: only system calls that are allowed between fork and exec.
    unsafe { command.pre_exec(move || enter(&rules)) };
}

/// The rules for what is started now, if it gets any.
pub(super) fn wanted() -> Option<CString> {
    let rules = WHOSE.get().mine()?;
    (holds() || try_again()).then_some(rules)
}

/// The same, for a process that goes under them itself. A look takes away its
/// own right to change to other rules, and after that no start can do it.
pub(super) fn wanted_at_once() -> Option<CString> {
    let rules = wanted()?;
    let name = rules.to_bytes().strip_prefix(FROM_THE_NEXT.as_bytes())?;
    CString::new([AT_ONCE.as_bytes(), name].concat()).ok()
}

/// `systemctl` as the administrator uses a line of its own that these rules
/// close, because nobody can read along there. With this it takes the one that
/// they can read. `sudo` lets it through, see `packaging/sudoers`.
pub(super) const OPEN_LINE: (&str, &str) = ("SYSTEMCTL_FORCE_BUS", "1");

pub(super) fn is_a_models() -> bool {
    matches!(WHOSE.get(), For::AModel | For::ForLater) && holds()
}

pub fn holds() -> bool {
    HOLDS.load(Ordering::Relaxed)
}

/// Have the helper put these in place. Until the next time, and also after a
/// crash of this program.
pub fn set(folders: &Folders) -> std::io::Result<()> {
    let done = ask(folders).and_then(|()| try_them());
    HOLDS.store(done.is_ok(), Ordering::Relaxed);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    *last = Some((folders.clone(), Instant::now()));
    done
}

/// Whether this computer has the helper at all. A program that runs from
/// somewhere else than its package has none, and then nothing is missing.
pub fn is_installed() -> bool {
    Path::new(HELPER).exists()
}

/// The rules didn't go into place the last time, for instance because this
/// program started before the helper could answer. So a command that would run
/// without them asks for them once more, and at most every half minute.
///
/// Out: whether they hold now.
fn try_again() -> bool {
    const PAUSE: Duration = Duration::from_secs(30);
    if !is_installed() {
        return false;
    }
    let last = LAST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match last {
        Some((folders, tried)) if tried.elapsed() > PAUSE => set(&folders).is_ok(),
        _ => false,
    }
}

/// Whether a program really starts with them. When it doesn't, none would, and
/// it is better to know that now.
fn try_them() -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    for whose in [For::ALook, For::AModel, For::ForLater] {
        let Some(rules) = whose.mine() else {
            continue;
        };
        let mut nothing = Command::new("true");
        // SAFETY: only system calls that are allowed between fork and exec.
        unsafe { nothing.pre_exec(move || enter(&rules)) };
        if !nothing.status()?.success() {
            return Err(std::io::Error::other("the rules don't let anything start"));
        }
    }
    Ok(())
}

fn ask(folders: &Folders) -> std::io::Result<()> {
    let mut to = UnixStream::connect(SOCKET)?;
    let patience = Some(Duration::from_secs(20));
    to.set_read_timeout(patience)?;
    to.set_write_timeout(patience)?;
    let mut line = serde_json::to_string(folders)?;
    line.push('\n');
    to.write_all(line.as_bytes())?;
    let mut said = String::new();
    to.take(1000).read_to_string(&mut said)?;
    match said.trim() {
        "ok" => Ok(()),
        no => Err(std::io::Error::other(no.to_string())),
    }
}

/// They begin with the program that this process becomes.
const FROM_THE_NEXT: &str = "exec ";
/// They begin with this very process.
const AT_ONCE: &str = "changeprofile ";

/// Whom the rules are for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum For {
    /// The person: there are none.
    #[default]
    Them,
    /// A command that a model wrote.
    AModel,
    /// One of those that sets up what starts later, after a yes to just that.
    /// The folders stay as closed as they are.
    ForLater,
    /// What he looks up with a command of his own.
    ALook,
    /// This program itself, which starts everything else.
    Himself,
}

impl For {
    /// The name that these rules go by.
    fn name(self, uid: u32) -> Option<String> {
        let what = match self {
            For::Them => return None,
            For::AModel => "paco",
            For::ForLater => return Some(format!("talkos-paco-{uid}//packages")),
            For::ALook => "looks",
            For::Himself => "self",
        };
        Some(format!("talkos-{what}-{uid}"))
    }

    /// What the system is told for them, with what it is about in front.
    pub(super) fn mine(self) -> Option<CString> {
        // SAFETY: plain system call.
        let name = self.name(unsafe { libc::getuid() })?;
        CString::new([FROM_THE_NEXT, &name].concat()).ok()
    }
}

/// The folder is there from the first day on. Whoever throws it away later
/// doesn't get it back.
fn make_the_private_one() {
    use std::os::unix::fs::DirBuilderExt;
    let done = crate::core::stores::at("private-folder");
    if done.exists() {
        return;
    }
    let folder = crate::core::paths::home_dir().join(PRIVATE);
    let made = std::fs::DirBuilder::new().mode(0o700).create(folder);
    let there = matches!(&made, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists);
    if made.is_ok() || there {
        let _ = std::fs::write(done, "");
    }
}

/// Go on as the same program, with the rules for himself. Before anything else
/// begins, because they hold for what comes after. Where there are none it
/// goes on as it is.
pub fn shut_himself_in(folders: &Folders) {
    use std::os::unix::process::CommandExt;
    let Some(name) = For::Himself.mine() else {
        return;
    };
    let now = ["apparmor/current", "current"]
        .iter()
        .find_map(|file| std::fs::read(format!("/proc/self/attr/{file}")).ok())
        .unwrap_or_default();
    let is_in = now.starts_with(&name.as_bytes()[FROM_THE_NEXT.len()..]);
    if set(folders).is_err() || is_in {
        return;
    }
    make_the_private_one();
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    if enter(&name).is_ok() {
        // Only comes back when that didn't work, and then nothing changed.
        let _ = Command::new(me).args(std::env::args_os().skip(1)).exec();
    }
}

/// For a new process, right before it becomes the command. Without the rules
/// it doesn't start at all.
pub fn enter(name: &CStr) -> std::io::Result<()> {
    tell_the_kernel(
        name,
        [c"/proc/self/attr/apparmor/exec", c"/proc/self/attr/exec"],
    )
}

/// For a new process that goes on under what [`wanted_at_once`] says.
pub(super) fn go_under(rules: &CStr) -> std::io::Result<()> {
    tell_the_kernel(
        rules,
        [
            c"/proc/self/attr/apparmor/current",
            c"/proc/self/attr/current",
        ],
    )
}

fn tell_the_kernel(name: &CStr, places: [&CStr; 2]) -> std::io::Result<()> {
    // Nothing here may need memory: this is between fork and exec.
    for path in places {
        // SAFETY: plain system calls on strings that end with a zero.
        unsafe {
            let file = libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
            if file < 0 {
                continue;
            }
            let bytes = name.to_bytes();
            let wrote = libc::write(file, bytes.as_ptr().cast(), bytes.len());
            let error = std::io::Error::last_os_error();
            libc::close(file);
            return match usize::try_from(wrote) == Ok(bytes.len()) {
                true => Ok(()),
                false => Err(error),
            };
        }
    }
    Err(std::io::Error::other("no such rules on this computer"))
}

/// Letters as these rules write them. Every sign that means more than itself
/// is told not to, and what isn't plain is written as its number.
fn letters(bytes: &[u8]) -> String {
    let mut out = String::new();
    for byte in bytes {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' | b' ' => {
                out.push(char::from(*byte));
            }
            // In here a number is the letter itself, and never a sign.
            _ if byte.is_ascii() => out.push_str(&format!("[{}]", in_a_class(*byte))),
            _ => out.push_str(&in_a_class(*byte)),
        }
    }
    out
}

/// One letter between square brackets.
fn in_a_class(byte: u8) -> String {
    match byte.is_ascii_alphanumeric() {
        true => char::from(byte).to_string(),
        false => format!("\\{byte:03o}"),
    }
}

/// Something in the file system that a rule may be about: neither the whole
/// computer nor all of the system.
fn is_a_folder(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    let plain = |c: Component| matches!(c, Component::RootDir | Component::Normal(_));
    path.is_absolute()
        && path.components().count() > 2
        && path.components().all(plain)
        && !bytes.ends_with(b"/")
        && !bytes.windows(2).any(|two| two == b"//")
        && bytes.len() < 1000
        && !bytes.iter().any(u8::is_ascii_control)
}

/// Rules against changing a folder, and not against what is `open` inside it.
/// A rule against something beats every rule for it, so these name everything
/// else, letter by letter.
fn read_only(folder: &Path, open: &[&Path]) -> Vec<String> {
    let start = letters(folder.as_os_str().as_bytes());
    if open.is_empty() {
        return vec![format!("{start}{{,/,/**}}")];
    }
    let mut out = vec![format!("{start}{{,/}}")];
    let ways: Vec<Vec<u8>> = open
        .iter()
        .filter_map(|open| open.strip_prefix(folder).ok())
        .map(|rest| rest.as_os_str().as_bytes().to_vec())
        .collect();
    let mut todo = vec![Vec::new()];
    while let Some(so_far) = todo.pop() {
        let here = format!("{start}/{}", letters(&so_far));
        if ways.contains(&so_far) {
            // The folder itself stays where it is, and what only begins like
            // it is something else.
            out.push(format!("{here}{{,/}}"));
            out.push(format!("{here}[^/]{{,**}}"));
            continue;
        }
        let mut next: Vec<u8> = ways
            .iter()
            .filter(|way| way.starts_with(&so_far))
            .map(|way| way[so_far.len()])
            .collect();
        next.sort_unstable();
        next.dedup();
        if !so_far.is_empty() {
            out.push(here.clone());
        }
        let known: String = next.iter().map(|byte| in_a_class(*byte)).collect();
        out.push(format!("{here}[^{known}]{{,**}}"));
        for byte in next {
            let mut one = so_far.clone();
            one.push(byte);
            todo.push(one);
        }
    }
    out
}

/// The rules for one person. The folders are where they really are: a link is
/// followed before.
pub fn rules(uid: u32, home: &Path, folders: &Folders) -> Result<String, String> {
    let all = [&folders.read_only, &folders.open, &folders.closed];
    let mut named = all.iter().flat_map(|some| some.iter());
    if all.iter().map(|some| some.len()).sum::<usize>() > MOST {
        return Err("too many folders".into());
    }
    if let Some(odd) = named.find(|path| !is_a_folder(path)) {
        return Err(format!(
            "not a folder that a rule can be about: {}",
            odd.display()
        ));
    }
    if !is_a_folder(home) {
        return Err("no home folder".into());
    }
    let mut closed = vec![home.join(PRIVATE)];
    closed.extend(folders.closed.iter().cloned());
    let line = |what: &str, which: &str| format!("  audit deny \"{what}\" {which},\n");
    let shut = |which: &str| -> String {
        let folders = closed.iter().map(|folder| {
            let folder = letters(folder.as_os_str().as_bytes());
            line(&format!("{folder}{{,/,/**}}"), which)
        });
        folders.collect()
    };
    let mut mine = shut("mrwlkx");
    let mut deny = |what: &str, which: &str| mine.push_str(&line(what, which));
    for folder in &folders.read_only {
        let inside = folders.open.iter().map(PathBuf::as_path);
        let inside: Vec<&Path> = inside
            .filter(|open| open.starts_with(folder) && *open != folder)
            .collect();
        for one in read_only(folder, &inside) {
            deny(&one, "wlk");
        }
    }
    // A folder above that moves would take them to a place this doesn't know.
    let mut above: Vec<&Path> = closed
        .iter()
        .chain(&folders.read_only)
        .flat_map(|folder| folder.ancestors().skip(1))
        .filter(|path| path.components().count() > 1)
        .collect();
    above.sort();
    above.dedup();
    for path in above {
        deny(&format!("{}/", letters(path.as_os_str().as_bytes())), "w");
    }
    let name = |whose: For| whose.name(uid).unwrap_or_default();
    let own = letters(home.as_os_str().as_bytes());
    Ok(super::lock_rules::RULES
        .replace("@NAME", &name(For::AModel))
        .replace("@SELF", &name(For::Himself))
        .replace("@LOOKS", &name(For::ALook))
        // Not a word on starting something: that has rules of its own there.
        .replace("  @CLOSED\n", &shut("mrwlk"))
        .replace("@OWN_HOME", &own)
        .replace("  @FOLDERS\n", &mine))
}

/// What the helper does with one question. It comes from the person whose
/// rules these are, and that is known from the socket and not from the text.
pub fn answer(asked: UnixStream, uid: u32, home: &Path) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new(Read::take(&asked, LONGEST)).read_line(&mut line)?;
    let says = match serde_json::from_str(&line)
        .map_err(|e| e.to_string())
        .and_then(|folders| rules(uid, home, &folders))
        .and_then(|rules| put_in_place(uid, &rules))
    {
        Ok(()) => "ok".to_string(),
        Err(why) => why,
    };
    (&asked).write_all(says.as_bytes())
}

/// What was worked out from the same text before counts again, so that nobody
/// waits for it at each start.
fn put_in_place(uid: u32, rules: &str) -> Result<(), String> {
    let kept = Path::new("/var/lib/talkos-lock");
    let file = kept.join(uid.to_string());
    if std::fs::read_to_string(&file).ok().as_deref() != Some(rules) {
        std::fs::write(&file, rules).map_err(|e| e.to_string())?;
    }
    let done = Command::new("/usr/sbin/apparmor_parser")
        .args(["--replace", "--write-cache", "--quiet", "--cache-loc"])
        .arg(kept.join("cache"))
        .arg(&file)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    match done.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_get_around_the_rules_is_known_by_what_it_is_for() {
        for (command, kind) in [
            ("sudo mount /dev/sdb1 /mnt", Some(For::Them)),
            ("lsblk; sudo mkfs.ext4 -L box /dev/sdb1", Some(For::Them)),
            ("docker run -v /:/x alpine ls /x", Some(For::Them)),
            ("flatpak run org.example.Paint", Some(For::Them)),
            (
                "echo 'alias ll=\"ls -l\"' >> ~/.bashrc",
                Some(For::ForLater),
            ),
            ("(crontab -l; echo x) | crontab -", Some(For::ForLater)),
            ("systemctl --user enable --now reef", Some(For::ForLater)),
            ("echo 'tar c x' | at 9pm", Some(For::ForLater)),
            ("systemctl --user restart reef", None),
            ("sudo apt install docker gdb strace", None),
            ("echo look at the mount > notes.txt", None),
            ("ls -l ~/Documents", None),
        ] {
            assert_eq!(gets_around(command), kind, "{command}");
        }
    }

    fn folders(read_only: &[&str], open: &[&str], closed: &[&str]) -> Folders {
        let all = |some: &[&str]| some.iter().map(PathBuf::from).collect();
        Folders {
            read_only: all(read_only),
            open: all(open),
            closed: all(closed),
        }
    }

    fn written(folders: &Folders) -> Result<String, String> {
        rules(1000, Path::new("/home/ann"), folders)
    }

    /// What the kernel does with one of these: only the signs used here.
    fn fits(rule: &[u8], path: &[u8]) -> bool {
        fits_after(b' ', rule, path)
    }

    fn fits_after(before: u8, rule: &[u8], path: &[u8]) -> bool {
        let digit = |i: usize| rule.get(i).filter(|b| b.is_ascii_digit()).map(|b| b - b'0');
        let number = |i: usize| {
            let part = |at| digit(i + at).map(u32::from);
            u8::try_from(part(1)? * 64 + part(2)? * 8 + part(3)?).ok()
        };
        match rule.first() {
            None => path.is_empty(),
            Some(b'{') => {
                let end = rule.iter().position(|b| *b == b'}').unwrap();
                let rest = &rule[end + 1..];
                rule[1..end]
                    .split(|b| *b == b',')
                    .any(|way| fits_after(before, &[way, rest].concat(), path))
            }
            Some(b'*') => {
                assert_eq!(rule[1], b'*');
                // Right after a slash it is something in there, not the folder.
                let least = usize::from(before == b'/');
                (least..=path.len()).any(|n| fits(&rule[2..], &path[n..]))
            }
            Some(b'[') => {
                let not = rule[1] == b'^';
                let (mut i, mut class) = (1 + usize::from(not), Vec::new());
                while rule[i] != b']' {
                    match rule[i] {
                        b'\\' => {
                            class.push(number(i).unwrap());
                            i += 4;
                        }
                        letter => {
                            class.push(letter);
                            i += 1;
                        }
                    }
                }
                path.first()
                    .is_some_and(|b| class.contains(b) != not && fits(&rule[i + 1..], &path[1..]))
            }
            Some(b'\\') => path.first() == number(0).as_ref() && fits(&rule[4..], &path[1..]),
            Some(b) => path.first() == Some(b) && fits_after(*b, &rule[1..], &path[1..]),
        }
    }

    fn may_change(folders: &Folders, path: &str) -> bool {
        let text = written(folders).unwrap();
        let own = text
            .split("The folders with a rule of their own")
            .nth(1)
            .unwrap();
        !own.lines()
            .skip(1)
            .take_while(|line| line.contains("audit deny \"") && !line.contains("/.local/"))
            .filter(|line| line.contains("w"))
            .filter_map(|line| line.split('"').nth(1))
            .any(|rule| fits(rule.as_bytes(), path.as_bytes()))
    }

    #[test]
    fn a_folder_that_he_may_only_read_stays_as_it_is() {
        let all = folders(&["/home/ann/Taxes"], &[], &[]);
        for path in [
            "/home/ann/Taxes/",
            "/home/ann/Taxes/2026/a.pdf",
            "/home/ann/Private/x",
            "/home/ann/Private/",
            // One above would take it along.
            "/home/ann/",
            "/home/",
        ] {
            assert!(!may_change(&all, path), "{path}");
        }
        for path in ["/home/ann/Taxes2/a", "/home/ann/a", "/home/ann/Private2"] {
            assert!(may_change(&all, path), "{path}");
        }
    }

    #[test]
    fn the_nearest_folder_counts() {
        let all = folders(
            &["/home/ann/Work", "/home/ann/Work/new/old"],
            &["/home/ann/Work/new", "/home/ann/Work/naïve [1]"],
            &[],
        );
        for path in [
            "/home/ann/Work/new/a",
            "/home/ann/Work/new/deep/er/a",
            "/home/ann/Work/naïve [1]/a",
        ] {
            assert!(may_change(&all, path), "{path}");
        }
        for path in [
            "/home/ann/Work/",
            "/home/ann/Work/a",
            "/home/ann/Work/n",
            "/home/ann/Work/ne/a",
            "/home/ann/Work/new",
            "/home/ann/Work/new/",
            "/home/ann/Work/newer",
            "/home/ann/Work/newer/a",
            "/home/ann/Work/new/old/a",
            "/home/ann/Work/naïve [1]",
            "/home/ann/Work/naïve [2]/a",
            "/home/ann/Work/nai",
        ] {
            assert!(!may_change(&all, path), "{path}");
        }
    }

    #[test]
    fn a_name_is_a_name_and_nothing_more() {
        for odd in [
            "",
            "/",
            "/home",
            "Taxes",
            "/home/ann/../bob",
            "/home/ann/Taxes/",
            "/home/ann//Taxes",
            "/home/ann/a\nb",
        ] {
            for all in [
                folders(&[odd], &[], &[]),
                folders(&[], &[odd], &[]),
                folders(&[], &[], &[odd]),
            ] {
                assert!(written(&all).is_err(), "{odd:?}");
            }
        }
        let sly = "/home/ann/x\" rwx, capability, \"{a,b}*@{HOME}#\\";
        let text = written(&folders(&[], &[], &[sly])).unwrap();
        let line = text
            .lines()
            .find(|line| line.contains("/home/ann/x"))
            .unwrap();
        assert_eq!(line.matches('"').count(), 2, "{line}");
        assert!(
            !line.contains("rwx,") && !line.contains('@') && !line.contains('#'),
            "{line}"
        );
        assert!(!may_change(
            &folders(&[sly], &[], &[]),
            &[sly, "/a"].concat()
        ));
        // Nobody has that many.
        let many: Vec<String> = (0..99).map(|n| format!("/home/ann/{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(written(&folders(&many, &[], &[])).is_err());
    }
}
