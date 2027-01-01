//! "Update TalkOS to the newest version in the share folder": programs that
//! come as a file, TalkOS itself first of all.
//!
//! What is in a file is read from the file and not from its name. The newest
//! one is picked, it is said which version is in now and which one was found,
//! and after one yes it is installed. The same or an older one is only told.

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::reply::{Progress, Reply};
use crate::core::exec::lexer;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::right_name::{is_an_installer, LINKS};
use crate::core::paths;
use crate::core::this_version;
use crate::t;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

const US: &str = "talkos";
const DESKTOP_PART: &str = "/usr/share/gnome-shell/extensions/desktop@talkos/extension.js";
/// More than this in one folder, and only the newest files are read.
const MOST: usize = 40;
/// How many files are looked into at all, a few bytes of each.
const LOOKED_INTO: usize = 3000;
/// How many names are gone through on a big drive.
const GONE_THROUGH: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Nobody said where, so in the usual places.
    Any,
    Share,
    Downloads,
    Desktop,
    Drive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    Us,
    /// Any other, by a part of its name, or whatever is there.
    File(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    what: What,
    place: Place,
    only_looks: bool,
}

impl Wish {
    /// Our own newest one, wherever it lies.
    pub(super) fn for_us() -> Self {
        Self {
            what: What::Us,
            place: Place::Any,
            only_looks: false,
        }
    }

    /// Any installer whose name has this in it, or the one that is there.
    pub(super) fn for_a_file(name: Option<String>) -> Self {
        Self {
            what: What::File(name),
            place: Place::Any,
            only_looks: false,
        }
    }
}

const US_TOO: &[&str] = &["talkos", "yourself", "paco", "you"];
const GETS: &[&str] = &[
    "update",
    "updated",
    "upgrade",
    "upgraded",
    "install",
    "reinstall",
    "get",
    "grab",
    "move",
    "bring",
    "switch",
    "put",
    "run",
    "go",
];
const NEWER: &[&str] = &[
    "newer", "newest", "new", "latest", "update", "updates", "date", "current", "version",
    "versions", "release", "build",
];
/// All that an update is asked for with. Anything else wants something else.
const AROUND: &[&str] = &[
    "a",
    "an",
    "the",
    "to",
    "from",
    "in",
    "on",
    "of",
    "with",
    "for",
    "at",
    "off",
    "my",
    "your",
    "i",
    "me",
    "can",
    "could",
    "would",
    "will",
    "please",
    "and",
    "then",
    "it",
    "its",
    "itself",
    "is",
    "are",
    "do",
    "does",
    "have",
    "has",
    "there",
    "theres",
    "any",
    "whats",
    "what",
    "which",
    "that",
    "this",
    "one",
    "just",
    "now",
    "time",
    "up",
    "file",
    "files",
    "package",
    "deb",
    "installer",
    "installers",
    "copy",
    "copied",
    "downloaded",
    "download",
    "check",
    "look",
    "see",
    "if",
    "hey",
    "want",
    "lets",
    "over",
    "into",
    "onto",
    "inside",
    "where",
    "saved",
    "got",
    "am",
    "running",
    "already",
    "yet",
];
const PLACES: &[(Place, &[&str])] = &[
    (Place::Share, &["share", "shared", "shares", "hgfs"]),
    (Place::Downloads, &["downloads", "downloaded"]),
    (Place::Desktop, &["desktop"]),
    (
        Place::Drive,
        &["usb", "stick", "drive", "flash", "thumb", "disk"],
    ),
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    // A whole path, as the buttons say it, with its spaces and capitals.
    let path = text.trim().strip_prefix("install ").map(str::trim);
    if let Some(path) = path.filter(|p| p.starts_with('/') && is_an_installer(Path::new(p))) {
        return Some(Wish {
            what: What::File(Some(path.to_string())),
            place: Place::Any,
            only_looks: false,
        });
    }
    // "Right now" says when, and the rules that come later may take it for more.
    let plain = super::engine::without_small_words(text);
    let text = plain.as_deref().unwrap_or(text);
    let low = text
        .to_lowercase()
        .replace(['\'', '’'], "")
        .replace("talk os", US);
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",;!?\"()".contains(c))
        .map(|w| w.trim_end_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let first = *words.first()?;
    if words.len() > 18
        || has(&[
            "delete",
            "remove",
            "uninstall",
            "dont",
            "never",
            "how",
            "why",
        ])
    {
        return None;
    }
    // "talkos_0.5.7_amd64.bin" is one, whatever the ending.
    let is_file = |w: &&&str| {
        let ends = |end: &str| w.len() > end.len() && w.ends_with(end);
        ends(".deb") || ends(".bin") || w.contains('_') && w.contains('.')
    };
    let file = words.iter().find(is_file);
    let of_place = |w: &str| w == "folder" || PLACES.iter().any(|(_, all)| all.contains(&w));
    let place = PLACES.iter().find(|(_, all)| has(all));
    let place = place.map_or(Place::Any, |(place, _)| *place);
    let gets = has(GETS);
    let asks = [
        "is", "are", "do", "does", "am", "what", "whats", "which", "any", "check", "see",
    ]
    .contains(&first)
        && !has(&["install"]);

    let named = |w: &str| file.is_some_and(|f| *f == w);
    let ours = has(US_TOO) || file.is_some_and(|f| name_in(f).starts_with(US));
    if ours {
        let number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.');
        let fits = words.iter().all(|w| {
            US_TOO.contains(w)
                || GETS.contains(w)
                || NEWER.contains(w)
                || AROUND.contains(w)
                || of_place(w)
                || number(w)
                || named(w)
        });
        // "Can you update" is about the computer, "what version are you" about
        // the one that is in.
        let us = has(&["talkos", "yourself", "paco"]) || file.is_some() || asks || has(&["for"]);
        let newer = has(&["newer", "newest", "latest", "date", "update", "updates"]);
        let what_for = match asks {
            true => newer || has(&["new"]) && place != Place::Any,
            false => gets || has(&["new", "newest", "latest"]) && place != Place::Any,
        };
        return (fits && us && what_for).then_some(Wish {
            what: What::Us,
            place,
            only_looks: asks,
        });
    }
    let a_file = file.is_some() || has(&["deb", ".deb", "installer"]);
    if !a_file || asks || !(gets || first == "open") {
        return None;
    }
    let name = match file {
        // With its capitals: folders have them, and the disk goes by them.
        Some(file) => Some(
            text.split(|c: char| c.is_whitespace() || ",;!?\"()".contains(c))
                .map(|w| w.trim_end_matches('.'))
                .find(|w| w.to_lowercase() == **file)
                .unwrap_or(file)
                .to_string(),
        ),
        None => {
            let known = |w: &&&str| {
                !(GETS.contains(w) || NEWER.contains(w) || AROUND.contains(w) || of_place(w))
            };
            let name = words.iter().find(known).map(|w| w.to_string());
            name.filter(|w| w != "open")
        }
    };
    Some(Wish {
        what: What::File(name),
        place,
        only_looks: false,
    })
}

fn name_in(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A program in a file, as the file itself says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    path: PathBuf,
    package: String,
    version: String,
}

/// The way Debian orders versions: "0.5.10" is newer than "0.5.9", and
/// "1.0~beta" older than "1.0".
fn order(a: &str, b: &str) -> Ordering {
    fn epoch(v: &str) -> (u64, &str) {
        match v.split_once(':') {
            Some((e, rest)) => (e.parse().unwrap_or(0), rest),
            None => (0, v),
        }
    }
    fn weight(c: Option<char>) -> i32 {
        match c {
            Some('~') => -1,
            None => 0,
            Some(c) if c.is_ascii_digit() => 0,
            Some(c) if c.is_ascii_alphabetic() => c as i32,
            Some(c) => c as i32 + 256,
        }
    }
    let ((ea, mut a), (eb, mut b)) = (epoch(a), epoch(b));
    if ea != eb {
        return ea.cmp(&eb);
    }
    while !a.is_empty() || !b.is_empty() {
        let digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        while !a.is_empty() && !digit(a) || !b.is_empty() && !digit(b) {
            let (ca, cb) = (a.chars().next(), b.chars().next());
            let by = weight(ca).cmp(&weight(cb));
            if by != Ordering::Equal {
                return by;
            }
            if !digit(a) {
                a = &a[ca.map_or(0, char::len_utf8)..];
            }
            if !digit(b) {
                b = &b[cb.map_or(0, char::len_utf8)..];
            }
        }
        let number = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let (na, nb) = (number(a), number(b));
        let value = |s: &str| s.trim_start_matches('0').to_string();
        let (va, vb) = (value(&a[..na]), value(&b[..nb]));
        let by = va.len().cmp(&vb.len()).then_with(|| va.cmp(&vb));
        if by != Ordering::Equal {
            return by;
        }
        (a, b) = (&a[na..], &b[nb..]);
    }
    Ordering::Equal
}

/// What looks like one by its name and isn't one, or not yet: half of a copy,
/// a page that was saved in its place.
fn looks_like_one(path: &Path, part: Option<&str>) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
    match part {
        Some(part) => {
            name.contains(part) && ends(&[".deb", ".bin", ".part", ".crdownload", ".download"])
        }
        None => ends(&[".deb"]),
    }
}

/// The files in a folder and the folders in it, the likely ones and then the
/// newest first.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut left = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, deep)) = left.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if all.len() >= GONE_THROUGH {
                break;
            }
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if path.is_dir() && !hidden && deep < 2 {
                left.push((path, deep + 1));
            } else if let Ok(about) = path.metadata() {
                if about.is_file() {
                    let likely = looks_like_one(&path, None);
                    all.push((likely, about.modified().ok(), path));
                }
            }
        }
    }
    all.sort_by(|a, b| b.cmp(a));
    let all = all.into_iter().take(LOOKED_INTO);
    all.map(|(_, _, path)| path).collect()
}

/// The part on the desktop, as it is on the disk now. `None` for a plan that
/// puts no file of ours in.
pub(super) fn desktop_part(plan: &Plan) -> Option<Vec<u8>> {
    let (package, _) = put_in_by(plan)?;
    (package == US).then(|| std::fs::read(DESKTOP_PART).unwrap_or_default())
}

/// The package and version that a plan installs from a file, by the name of
/// that file.
/// In a new folder that nobody else can have put something into, and that the
/// installer may look into.
fn a_copy_of(file: &Path, name: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let id = uuid::Uuid::new_v4().simple().to_string();
    let folder = PathBuf::from(format!("{LINKS}{}", &id[..8]));
    std::fs::DirBuilder::new().mode(0o755).create(&folder)?;
    let copy = folder.join(name);
    std::fs::copy(file, &copy)?;
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o644))?;
    Ok(copy)
}

fn put_in_by(plan: &Plan) -> Option<(String, String)> {
    let script = lexer::parse(plan.commands.last()?).ok()?;
    let last = script.commands.last()?;
    let words: Vec<&str> = last.words.iter().map(|w| w.text.as_str()).collect();
    let installs = words.contains(&"install") || words.contains(&"-i");
    let mut files = words.iter().filter(|w| w.ends_with(".deb"));
    let (Some(file), None, true) = (files.next(), files.next(), installs) else {
        return None;
    };
    let mut parts = name_in(file).strip_suffix(".deb")?.split('_');
    Some((parts.next()?.to_string(), parts.next()?.to_string()))
}

/// What the button says for whoever doesn't log out right away. By then he has
/// restarted, so it has to say all of it.
const LATER: &str = "finish the update when i sign in again";

pub(super) fn finishes_later(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case(LATER)
}

impl Assistant {
    /// One file, and that it is an installer has been seen.
    pub(super) fn install_this(
        &mut self,
        session: &mut Session,
        path: &Path,
        progress: OnProgress,
    ) -> Reply {
        let wish = Wish {
            what: What::File(Some(path.to_string_lossy().into_owned())),
            place: Place::Any,
            only_looks: false,
        };
        self.installers(session, &wish, "", progress)
    }

    fn folders_of(&self, place: Place) -> Vec<PathBuf> {
        let home = |name| self.parts.home.join(name);
        let drives = || (self.parts.drives)().into_iter();
        let is_share = |p: &PathBuf| p.ends_with("hgfs");
        let shares = || {
            // The share folder of someone who called it that, or connected
            // it in another way.
            let own = ["Share", "share", "Shared", "shared", "Public"].map(home);
            drives().filter(is_share).chain(own).collect::<Vec<_>>()
        };
        match place {
            Place::Share => shares(),
            Place::Downloads => vec![home("Downloads")],
            Place::Desktop => vec![home("Desktop")],
            Place::Drive => drives().filter(|p| !is_share(p)).collect(),
            Place::Any => {
                let mut all = vec![home("Downloads"), home("Desktop")];
                all.extend(shares());
                all.extend(drives().filter(|p| !is_share(p) && !p.ends_with("gvfs")));
                all
            }
        }
    }

    fn read_installer(&self, path: &Path) -> Option<Found> {
        let said = self.look_up(&format!(
            "dpkg-deb -W --showformat='${{Package}}\\t${{Version}}\\n' {}",
            quote(&path.to_string_lossy())
        ));
        let (package, version) = said.stdout.trim().split_once('\t')?;
        Some(Found {
            path: path.to_path_buf(),
            package: package.to_string(),
            version: version.to_string(),
        })
    }

    pub(super) fn installers(
        &mut self,
        session: &mut Session,
        wish: &Wish,
        said: &str,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("installers.looking").into()));
        let paths: Vec<PathBuf> = match &wish.what {
            What::File(Some(name)) if name.contains('/') => {
                vec![self.written_out(name)]
            }
            _ => {
                let folders = self.folders_of(wish.place);
                folders.iter().flat_map(|f| files_in(f)).collect()
            }
        };
        let part = match &wish.what {
            What::Us => Some(US.to_string()),
            What::File(name) => name.as_ref().map(|n| name_in(n).to_lowercase()),
        };
        let part = part.as_deref();
        let (real, others): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|path| is_an_installer(path));
        let near = others.iter().find(|path| looks_like_one(path, part));
        let near = near.map(|path| paths::friendly(path));
        let named = |path: &Path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            part.is_none_or(|part| name.to_lowercase().contains(part))
        };
        // Those with the right name first, should there be very many.
        let (first, rest): (Vec<_>, Vec<_>) = real.into_iter().partition(|path| named(path));
        let read: Vec<_> = first
            .iter()
            .chain(&rest)
            .take(MOST)
            .map(|path| (path, self.read_installer(path)))
            .collect();
        let half = read.iter().find(|(path, one)| one.is_none() && named(path));
        let half = half.map(|(path, _)| paths::friendly(path)).or(near);
        let (mut found, strange): (Vec<Found>, Vec<Found>) = read
            .into_iter()
            .filter_map(|(_, one)| one)
            .partition(|f| match wish.what {
                What::Us => f.package == US,
                _ => named(&f.path) || part.is_some_and(|part| f.package.contains(part)),
            });
        if wish.what == What::Us {
            found.sort_by(|a, b| order(&b.version, &a.version));
        }
        if found.is_empty() {
            return self.no_installer(session, wish, said, half, &strange);
        }
        if wish.what != What::Us && found.len() > 1 && !self.are_one_program(&found) {
            return self.which_installer(&found);
        }
        if wish.what != What::Us {
            found.sort_by(|a, b| order(&b.version, &a.version));
        }
        let mut reply = self.install_from(session, &found[0], wish.only_looks, progress);
        // The newest one may be the one that is still being copied.
        if let (false, Some(file)) = (reply.asks, half) {
            reply.text.push(' ');
            reply
                .text
                .push_str(&t!("installers.cant_be_read", file = file));
        }
        reply
    }

    fn written_out(&self, name: &str) -> PathBuf {
        match name.strip_prefix("~/") {
            Some(rest) => self.parts.home.join(rest),
            None => PathBuf::from(name),
        }
    }

    fn are_one_program(&self, found: &[Found]) -> bool {
        found.iter().all(|f| f.package == found[0].package)
    }

    fn which_installer(&self, found: &[Found]) -> Reply {
        let mut reply = Reply::ask_back(t!("installers.which_one"));
        for one in found.iter().take(5) {
            reply = reply.choice(
                format!("{} {}", one.package, one.version),
                format!("install {}", one.path.to_string_lossy()),
            );
        }
        reply
    }

    fn no_installer(
        &mut self,
        session: &mut Session,
        wish: &Wish,
        said: &str,
        unreadable: Option<String>,
        strange: &[Found],
    ) -> Reply {
        if let Some(file) = unreadable {
            return Reply::sorry(t!("installers.cant_be_read", file = file));
        }
        // A virtual machine's shared folder is gone after each restart.
        let connected = (self.parts.drives)().iter().any(|p| p.ends_with("hgfs"));
        let may_be_there = matches!(wish.place, Place::Share | Place::Any);
        if may_be_there && !connected && self.has_a_share() {
            let plan = Self::connect_plan();
            let commands = plan.commands.join("\n");
            session.pending = Some(Pending::First(plan, said.to_string()));
            return Reply::ask(t!("installers.connect_first"), "yes").details(commands);
        }
        let (place, us) = (self.place_in_words(wish.place), wish.what == What::Us);
        if wish.place == Place::Share && !connected {
            return Reply::sorry(t!("installers.no_share"));
        }
        let mut reply = match us {
            true => Reply::say(t!(
                "installers.nothing_newer_of_me",
                place = place,
                version = this_version()
            )),
            false => Reply::sorry(t!("installers.none_there", place = place)),
        };
        // What was there instead, so nobody has to go and look.
        let mut names: Vec<&str> = strange.iter().map(|one| one.package.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        if !names.is_empty() {
            let more = names.len().saturating_sub(3);
            names.truncate(3);
            let names = names.join(", ");
            reply.text += &match more {
                0 => t!("installers.only_others", names = names),
                _ => t!(
                    "installers.only_others_and_more",
                    names = names,
                    more = more
                ),
            };
        }
        if us && !wish.only_looks {
            reply = reply.choice(t!("installers.update_the_rest"), "update everything");
        }
        reply
    }

    fn place_in_words(&self, place: Place) -> &'static str {
        match place {
            Place::Any => t!("installers.the_usual_places"),
            Place::Share => t!("installers.the_shared_folder"),
            Place::Downloads => t!("installers.your_downloads"),
            Place::Desktop => t!("installers.the_desktop"),
            Place::Drive => t!("installers.the_drives"),
        }
    }

    fn install_from(
        &mut self,
        session: &mut Session,
        one: &Found,
        only_looks: bool,
        progress: OnProgress,
    ) -> Reply {
        let us = one.package == US;
        let now = match us {
            true => this_version().to_string(),
            false => {
                let said = self.look_up(&format!(
                    "dpkg-query -W -f='${{Version}}' {} 2>/dev/null",
                    quote(&one.package)
                ));
                said.stdout.trim().to_string()
            }
        };
        let folder = one.path.parent().map(paths::friendly).unwrap_or_default();
        let how = order(&one.version, &now);
        if !now.is_empty() && how != Ordering::Greater {
            let same = how == Ordering::Equal;
            let reply = Reply::say(match (us, same) {
                (true, true) => t!("installers.i_am_that", version = now, folder = folder),
                (true, false) => t!(
                    "installers.i_am_newer",
                    version = now,
                    found = one.version,
                    folder = folder
                ),
                (false, true) => t!("installers.is_that", name = one.package, version = now),
                (false, false) => t!(
                    "installers.is_newer",
                    name = one.package,
                    version = now,
                    found = one.version
                ),
            });
            return match us && !only_looks {
                true => reply.choice(t!("installers.update_the_rest"), "update everything"),
                false => reply,
            };
        }
        // The installer runs as another user, who may not look into a share
        // or a home folder. So it gets a copy, in a new folder that nobody
        // else can have put something into.
        // A file can say anything about itself, so the name is kept plain.
        let plain = |text: &str| -> String {
            let fits = |c: char| c.is_ascii_alphanumeric() || "+-~".contains(c);
            text.chars()
                .map(|c| if fits(c) { c } else { '.' })
                .collect()
        };
        let name = format!("{}_{}.deb", plain(&one.package), plain(&one.version));
        // It is copied before the question, and what is installed is the copy
        // that was looked at. The file itself may be another one by then.
        let copy = match a_copy_of(&one.path, &name) {
            Ok(copy) => copy,
            Err(e) => return Reply::sorry(t!("installers.no_copy", e = e)),
        };
        let is_the_same = self
            .read_installer(&copy)
            .is_some_and(|it| it.package == one.package && it.version == one.version);
        if !is_the_same {
            return Reply::sorry(t!("installers.it_changed"));
        }
        let copy = quote(&copy.to_string_lossy());
        let summary = match (us, now.is_empty()) {
            (true, _) => t!(
                "installers.update_me",
                from = now,
                to = one.version,
                folder = folder
            ),
            (false, true) => t!(
                "installers.install",
                name = one.package,
                version = one.version,
                folder = folder
            ),
            (false, false) => t!(
                "installers.update",
                name = one.package,
                from = now,
                to = one.version,
                folder = folder
            ),
        };
        let mut plan = Plan::new(summary, vec![format!("sudo apt-get install -y {copy}")]);
        plan.show_first = true;
        if us {
            let same = self.look_up(&format!(
                "dpkg-deb --fsys-tarfile {copy} | tar -xO .{DESKTOP_PART} | cmp -s - {DESKTOP_PART}"
            ));
            self.needs_a_new_sign_in.set(!same.success());
        }
        let mut reply = self.propose(session, plan, progress);
        if reply.asks {
            // It can be installed over, so there is no reason to warn, but a
            // file deserves a word, whatever it calls itself.
            let text = reply.text.replace(t!("safe.i_cant_undo_this_one"), "");
            reply.text = [&text, t!("installers.only_if_you_trust_it")].concat();
            reply.choices.retain(|choice| choice.say != "always");
        }
        if us && reply.asks {
            reply.text.push_str(match self.needs_a_new_sign_in.get() {
                true => t!("installers.log_out_after"),
                false => t!("installers.no_log_out"),
            });
        }
        if only_looks && reply.asks {
            reply.text = [t!("installers.yes_there_is"), &reply.text].concat();
        }
        reply
    }

    /// What to say once it is in. `None` for any other plan.
    pub(super) fn after_an_installer(&self, plan: &Plan) -> Option<Reply> {
        let (package, version) = put_in_by(plan)?;
        if package != US {
            return Some(
                Reply::say(t!("installers.is_in", name = package, version = version))
                    .choice(t!("engine.uninstall_it"), format!("uninstall {package}")),
            );
        }
        // One message with one thing to do, or with none.
        Some(match self.needs_a_new_sign_in.get() {
            true => Reply::say(t!("installers.in_after_a_log_out", version = version))
                .choice(t!("installers.log_out_now"), "log out")
                .choice(t!("installers.later"), LATER),
            false => Reply::say(t!("installers.i_am_in", version = version))
                .choice(t!("news.whats_new"), "what's new"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = understand(text).map_or("-".to_string(), |wish| {
                let what = match wish.what {
                    What::Us => "talkos",
                    What::File(_) => "deb",
                };
                let place = format!("{:?}", wish.place).to_lowercase();
                let look = if wish.only_looks { " look" } else { "" };
                format!("{what} {place}{look}")
            });
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/installers.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/installers_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    #[test]
    fn versions_are_ordered_like_ubuntu_does() {
        for (older, newer) in [
            ("0.5.2", "0.5.3"),
            ("0.5.9", "0.5.10"),
            ("0.5.3", "1.0"),
            ("1.0~beta", "1.0"),
            ("1.0", "1.0-1"),
            ("1.0-1ubuntu2", "1.0-1ubuntu10"),
            ("9.0", "1:0.1"),
            ("1.0", "1.0a"),
            ("1.2", "1.10"),
        ] {
            assert_eq!(order(older, newer), Ordering::Less, "{older} {newer}");
            assert_eq!(order(newer, older), Ordering::Greater, "{older} {newer}");
        }
        assert_eq!(order("0.5.03", "0.5.3"), Ordering::Equal);
    }
}
