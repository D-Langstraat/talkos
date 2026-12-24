//! Sees which files a command moved, made or changed, so it can be undone.
//!
//! Nothing here trusts what a command says about itself. The folders it names
//! are read before and after. A file is known by its number on the disk, which
//! stays the same when it gets a new name or place.

use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::plan::quote;
use crate::core::paths;

/// Past this, looking costs more than it is worth.
const MOST_FILES: usize = 20_000;
const DEEPEST: usize = 6;

/// A file's number on the disk.
type Id = (u64, u64);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    id: Id,
    folder: bool,
    size: u64,
    changed: (i64, i64),
}

/// The folders a command names, as they were before it ran.
#[derive(Debug)]
pub struct Witness {
    roots: Vec<PathBuf>,
    /// TalkOS writes in its own folder all the time, and never for a command.
    not: Option<PathBuf>,
    before: BTreeMap<PathBuf, Seen>,
}

/// What a command did to files.
#[derive(Debug, Default, PartialEq)]
pub struct Traces {
    /// Old place and new place.
    pub moved: Vec<(PathBuf, PathBuf)>,
    pub made: Vec<PathBuf>,
    /// Changed inside, or gone. These can't be put back.
    pub lost: Vec<PathBuf>,
}

impl Witness {
    /// `None` when the command names nothing in the home folder, or too much.
    pub fn before(command: &str, cwd: &Path, home: &Path) -> Option<Self> {
        Self::without(command, cwd, home, &paths::data_dir())
    }

    fn without(command: &str, cwd: &Path, home: &Path, own: &Path) -> Option<Self> {
        let home = home.canonicalize().ok()?;
        let not = own.canonicalize().ok().filter(|own| !home.starts_with(own));
        let mut roots: Vec<PathBuf> = Vec::new();
        for folder in folders_in(command, cwd) {
            let inside = folder.starts_with(&home) && folder != home;
            if inside && !roots.iter().any(|r| folder.starts_with(r)) {
                roots.retain(|r| !r.starts_with(&folder));
                roots.push(folder);
            }
        }
        if roots.is_empty() {
            return None;
        }
        let before = read(&roots, not.as_deref())?;
        Some(Self { roots, not, before })
    }

    pub fn after(&self) -> Option<Traces> {
        let after = read(&self.roots, self.not.as_deref())?;
        let places: HashMap<Id, &PathBuf> = after.iter().map(|(p, s)| (s.id, p)).collect();
        let known: HashMap<Id, &PathBuf> = self.before.iter().map(|(p, s)| (s.id, p)).collect();
        let mut traces = Traces::default();
        let mut carried: HashMap<&Path, &Path> = HashMap::new();
        for (old, was) in &self.before {
            let Some(new) = places.get(&was.id) else {
                traces.lost.push(old.clone());
                continue;
            };
            if *new != old {
                // What is inside a folder that moved came along with it.
                let along = old
                    .parent()
                    .and_then(|p| carried.get(p))
                    .is_some_and(|p| new.parent() == Some(p) && new.file_name() == old.file_name());
                if was.folder {
                    carried.insert(old, new);
                }
                if !along {
                    traces.moved.push((old.clone(), (*new).clone()));
                }
            }
            let now = after[*new];
            if !was.folder && (now.size, now.changed) != (was.size, was.changed) {
                traces.lost.push(old.clone());
            }
        }
        for (path, now) in &after {
            let inside_new = traces.made.iter().any(|m| path.starts_with(m));
            if !known.contains_key(&now.id) && !inside_new {
                traces.made.push(path.clone());
            }
        }
        Some(traces)
    }
}

impl Traces {
    /// Commands that put it all back, or `None` when that isn't possible.
    pub fn way_back(&self) -> Option<Vec<String>> {
        if !self.lost.is_empty() || (self.moved.is_empty() && self.made.is_empty()) {
            return None;
        }
        let shown = |p: &Path| quote(&p.to_string_lossy());
        let mut back: Vec<String> = Vec::new();
        for (old, new) in self.moved.iter().rev() {
            back.push(format!(
                "[ ! -e {0} ] && mv -n -- {1} {0}",
                shown(old),
                shown(new)
            ));
        }
        for path in self.made.iter().rev() {
            back.push(format!("gio trash -- {}", shown(path)));
        }
        Some(back)
    }

    /// The part of the way back that needs no copy: names and places, and
    /// away with what is new. What stands in the place of a lost file isn't
    /// new to anyone.
    pub fn moves_back(&self) -> Vec<String> {
        let moves = Self {
            moved: self.moved.clone(),
            made: self
                .made
                .iter()
                .filter(|made| !self.lost.contains(made))
                .cloned()
                .collect(),
            lost: Vec::new(),
        };
        moves.way_back().unwrap_or_default()
    }

    /// "3 files got a new name or place, 1 is new"
    pub fn in_words(&self) -> String {
        let count = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(one.to_string()),
            n => Some(format!("{n} {many}")),
        };
        [
            count(
                self.moved.len(),
                "one file got a new name or place",
                "files got a new name or place",
            ),
            count(self.made.len(), "one is new", "are new"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// Folders a command touches, read from its text: each path it names, and the
/// folder that path is in.
fn folders_in(command: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut found = vec![cwd.to_path_buf()];
    let words = command.split(|c: char| c.is_whitespace() || "\"';()|&<>=`".contains(c));
    for word in words.filter(|w| w.contains('/') && !w.contains("${")) {
        // Up to the first star, a path is known.
        let sure = word.split(['*', '?', '[', '{', '$']).next().unwrap_or("");
        let whole = sure.len() == word.len();
        let path = cwd.join(paths::expand_home(sure));
        if whole && path.is_dir() {
            found.push(path.clone());
        }
        let folder = if sure.ends_with('/') {
            Some(path.as_path())
        } else {
            path.parent()
        };
        found.extend(folder.filter(|f| f.is_dir()).map(Path::to_path_buf));
    }
    // "../e" and links by their real place, so one folder isn't two.
    found
        .into_iter()
        .filter_map(|f| f.canonicalize().ok())
        .collect()
}

fn read(roots: &[PathBuf], not: Option<&Path>) -> Option<BTreeMap<PathBuf, Seen>> {
    let mut all = BTreeMap::new();
    let mut waiting: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((folder, depth)) = waiting.pop() {
        for entry in std::fs::read_dir(&folder).ok()?.flatten() {
            let path = entry.path();
            if not.is_some_and(|own| path.starts_with(own)) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() && depth < DEEPEST {
                waiting.push((path.clone(), depth + 1));
            }
            all.insert(
                path,
                Seen {
                    id: (meta.dev(), meta.ino()),
                    folder: meta.is_dir(),
                    size: meta.size(),
                    changed: (meta.mtime(), meta.mtime_nsec()),
                },
            );
            if all.len() > MOST_FILES {
                return None;
            }
        }
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(command: &str, cwd: &Path) {
        assert!(Command::new("bash")
            .args(["-c", command])
            .current_dir(cwd)
            .status()
            .unwrap()
            .success());
    }

    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        run(
            "mkdir -p d/sub e; echo 1 > d/1.txt; echo 2 > d/2.txt; echo 3 > d/sub/3.txt",
            home.path(),
        );
        home
    }

    fn traces(command: &str) -> (tempfile::TempDir, Traces) {
        let home = home();
        let cwd = home.path().join("d");
        let witness = Witness::before(command, &cwd, home.path()).unwrap();
        run(command, &cwd);
        let traces = witness.after().unwrap();
        (home, traces)
    }

    #[test]
    fn what_talkos_writes_meanwhile_is_not_the_command() {
        let home = home();
        let own = home.path().join(".local/share/talkos");
        std::fs::create_dir_all(own.join("index")).unwrap();
        let look = "python3 -c \"print(open('.local/share/talkos/index/x.sqlite'))\" d/1.txt";
        let witness = Witness::without(look, home.path(), home.path(), &own).unwrap();
        std::fs::write(own.join("index/x.sqlite-shm"), "x").unwrap();
        assert_eq!(witness.after().unwrap(), Traces::default());
        run("touch d/new.txt", home.path());
        assert_eq!(witness.after().unwrap().made.len(), 1);
    }

    #[test]
    fn many_new_names_can_all_be_taken_back() {
        let (home, traces) = traces("for f in *.txt; do mv -n -- \"$f\" \"new $f\"; done");
        assert_eq!((traces.moved.len(), traces.made.len()), (2, 0));
        for command in traces.way_back().unwrap() {
            run(&command, home.path());
        }
        assert!(home.path().join("d/1.txt").exists() && home.path().join("d/2.txt").exists());
        assert!(!home.path().join("d/new 1.txt").exists());
    }

    #[test]
    fn a_folder_that_moved_is_one_change() {
        let (_home, traces) = traces("mv sub ../e/renamed");
        assert_eq!(traces.moved.len(), 1, "{traces:?}");
        assert!(traces.lost.is_empty());
    }

    #[test]
    fn new_files_go_to_the_trash() {
        let (_home, traces) = traces("cat 1.txt > copy.txt && mkdir -p x/y && touch x/y/z");
        assert_eq!(traces.made.len(), 2, "{traces:?}");
        let back = traces.way_back().unwrap();
        assert!(back.iter().all(|c| c.starts_with("gio trash")));
    }

    #[test]
    fn what_was_overwritten_or_deleted_cannot_come_back() {
        for command in ["echo new > 1.txt", "rm 2.txt", "mv 1.txt 2.txt"] {
            let (_home, traces) = traces(command);
            assert!(!traces.lost.is_empty(), "{command}");
            assert_eq!(traces.way_back(), None);
        }
    }

    #[test]
    fn looks_only_inside_the_home_folder() {
        let home = home();
        assert!(Witness::before("ls /etc", Path::new("/"), home.path()).is_none());
        assert!(Witness::before("ls", home.path(), home.path()).is_none());
    }
}
