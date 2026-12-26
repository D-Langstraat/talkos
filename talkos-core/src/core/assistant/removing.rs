//! `rm`, for someone's own files.
//!
//! What it takes is gone for good. The trash has the same result for whoever
//! typed it, and it gives things back. So it says what would go, and offers
//! both.

use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::engine::{out_of_the_trash, Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::exec::copies::starred;
use crate::core::exec::lexer;
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::human_size;
use crate::core::paths;

/// Counting stops here: nobody waits for an exact number.
const MOST: usize = 50_000;
const LONGEST: Duration = Duration::from_millis(400);

/// What a removal would take.
#[derive(Debug, Default, PartialEq, Eq)]
struct Contents {
    files: usize,
    folders: usize,
    bytes: u64,
    /// There is more than was counted.
    more: bool,
}

impl Contents {
    fn of(paths: &[PathBuf]) -> Self {
        let began = Instant::now();
        let mut all = Self::default();
        let mut left = paths.to_vec();
        while let Some(path) = left.pop() {
            if all.files + all.folders >= MOST || began.elapsed() > LONGEST {
                all.more = true;
                break;
            }
            let Ok(about) = path.symlink_metadata() else {
                continue;
            };
            if about.is_dir() {
                all.folders += 1;
                let inside = std::fs::read_dir(&path).into_iter().flatten().flatten();
                left.extend(inside.map(|entry| entry.path()));
            } else {
                all.files += 1;
                all.bytes += about.len();
            }
        }
        all
    }

    /// "3 empty files", "214 files, 1.2 GB", "an empty folder".
    fn in_words(&self) -> String {
        let more = if self.more { "more than " } else { "" };
        match (self.files, self.folders) {
            (0, 0 | 1) => "an empty folder".to_string(),
            (0, n) => t!("removing.empty_folders", more = more, count = n),
            (1, _) if self.bytes == 0 => "1 empty file".to_string(),
            (1, _) => format!("1 file, {}", human_size(self.bytes)),
            (n, _) if self.bytes == 0 => t!("removing.empty_files", more = more, count = n),
            (n, _) => t!(
                "removing.files",
                more = more,
                count = n,
                bytes = human_size(self.bytes)
            ),
        }
    }
}

/// The paths that a plain `rm` names, when all of them are there and belong to
/// this person. Anything less clear is left to the usual warning.
fn named(command: &str, cwd: &Path, home: &Path) -> Option<Vec<PathBuf>> {
    let script = lexer::parse(command).ok()?;
    let [one] = script.commands.as_slice() else {
        return None;
    };
    let plain = one.redirects.is_empty() && one.assignments.is_empty() && !one.background;
    if one.name() != Some("rm") || !plain || !script.substitutions.is_empty() {
        return None;
    }
    let mut paths = Vec::new();
    let mut options = true;
    for word in &one.words[1..] {
        let text = word.text.as_str();
        if options && text == "--" {
            options = false;
            continue;
        }
        if options && text.starts_with('-') {
            continue;
        }
        let at = cwd.join(paths::expand_home(text));
        if at.symlink_metadata().is_ok() {
            paths.push(at);
        } else {
            paths.extend(starred(&at)?);
        }
    }
    let same_disk = |path: &Path| {
        use std::os::unix::fs::MetadataExt;
        let disk = |p: &Path| p.symlink_metadata().map(|m| m.dev()).ok();
        disk(path) == disk(home)
    };
    let theirs = |path: &PathBuf| {
        let real = path
            .parent()
            .and_then(|folder| folder.canonicalize().ok())
            .zip(path.file_name())
            .map(|(folder, name)| folder.join(name));
        real.is_some_and(|p| p.starts_with(home) && p != home && same_disk(&p))
    };
    (!paths.is_empty() && paths.iter().all(theirs)).then_some(paths)
}

/// The things that a command names without saying where, with the whole path,
/// for a question before it changes them. `None` when it names none that is
/// there: a whole path in the command says it already.
pub(super) fn in_full(commands: &[String], cwd: &Path) -> Option<String> {
    let mut all: Vec<String> = Vec::new();
    for command in commands {
        let script = lexer::parse(command).ok()?;
        for word in script.commands.iter().flat_map(|c| c.words.iter().skip(1)) {
            let text = word.text.as_str();
            let whole = text.starts_with(['/', '~', '-']);
            let at = cwd.join(text);
            if whole || word.expands || at.symlink_metadata().is_err() {
                continue;
            }
            let at = match text {
                "." => cwd.to_path_buf(),
                _ => at,
            };
            all.push(paths::friendly(&at));
        }
    }
    all.dedup();
    match all.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        [one, two] => Some(t!("removing.and", one = one, two = two)),
        many => Some(t!(
            "removing.things_in",
            count = many.len(),
            cwd = paths::friendly(cwd)
        )),
    }
}

impl Assistant {
    /// Someone typed an `rm` for things of their own.
    pub(super) fn trash_or_for_good(
        &mut self,
        session: &mut Session,
        plan: &Plan,
    ) -> Option<Reply> {
        let (trash, what, paths) = self.with_the_trash(session, plan)?;
        let command = plan.commands.first()?;
        let holds = Contents::of(&paths).in_words();
        session.pending = Some(Pending::Remove(plan.clone(), trash));
        let about = match paths.as_slice() {
            [only] if only.is_dir() => t!("removing.holds_should_it", what = what, holds = holds),
            [_] => t!("removing.thats_should_it", holds = holds),
            _ => t!("removing.thats_in_all_should_they", holds = holds),
        };
        let text = t!("removing.go_to_the_trash_or_for", about = about);
        Some(
            Reply {
                asks: true,
                careful: true,
                ..Reply::say(text)
            }
            .choice(t!("removing.move_to_the_trash_where_it"), "to the trash")
            .choice(t!("removing.delete_for_good"), "delete for good")
            .choice(t!("removing.no"), "no")
            .details(command.clone()),
        )
    }

    /// Whether so much would go that Enter alone isn't enough: one of the big
    /// folders, or hundreds of files.
    pub(super) fn is_a_lot(&self, session: &Session, plan: &Plan) -> bool {
        const A_LOT: usize = 300;
        let cwd = self.cwd(session);
        let home = self.parts.home.canonicalize();
        let home = home.unwrap_or_else(|_| self.parts.home.clone());
        let all = plan.commands.iter();
        let paths: Vec<PathBuf> = all
            .filter_map(|command| named(command, &cwd, &home))
            .flatten()
            .collect();
        let big = [
            "documents",
            "downloads",
            "pictures",
            "music",
            "videos",
            "desktop",
        ];
        let is_big = |path: &PathBuf| {
            let path = path.canonicalize().unwrap_or_else(|_| path.clone());
            big.iter()
                .filter_map(|name| self.known_folder(name))
                .any(|folder| {
                    folder.starts_with(&path) || folder.canonicalize().is_ok_and(|f| f == path)
                })
        };
        paths.iter().any(is_big) || Contents::of(&paths).files > A_LOT
    }

    /// The same with the trash, for one who doesn't want to be asked.
    pub(super) fn trash_instead(&self, session: &Session, plan: &Plan) -> Option<Plan> {
        self.with_the_trash(session, plan)
            .map(|(trash, _, _)| trash)
    }

    fn with_the_trash(
        &self,
        session: &Session,
        plan: &Plan,
    ) -> Option<(Plan, String, Vec<PathBuf>)> {
        let [command] = plan.commands.as_slice() else {
            return None;
        };
        let home = self.parts.home.canonicalize().ok()?;
        let paths = named(command, &self.cwd(session), &home)?;
        let what = match paths.as_slice() {
            [only] => paths::friendly(only),
            many => t!("removing.things", count = many.len()),
        };
        let mut trash = Plan::new(
            t!("removing.move_to_the_trash", what = what),
            vec![format!(
                "gio trash -- {}",
                paths
                    .iter()
                    .map(|p| quote(&p.to_string_lossy()))
                    .collect::<Vec<_>>()
                    .join(" ")
            )],
        );
        trash = trash.with_undo(
            t!("removing.moved_to_the_trash", what = what),
            paths.iter().map(|p| out_of_the_trash(p)).collect(),
        );
        Some((trash, what, paths))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_a_removal_takes() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(home.join("shed/tools")).unwrap();
        for name in ["a.tmp", "b.tmp", "plan.txt", "shed/list", "shed/tools/saw"] {
            std::fs::write(home.join(name), "").unwrap();
        }
        let of = |command: &str| named(command, &home, &home);
        assert_eq!(of("rm -r shed").unwrap(), [home.join("shed")]);
        assert_eq!(
            of("rm *.tmp plan.txt").unwrap(),
            ["a.tmp", "b.tmp", "plan.txt"].map(|n| home.join(n))
        );
        // Not theirs, not there, or not that simple.
        for other in [
            "rm /etc/hosts",
            "rm nothing",
            "rm -r .",
            "sudo rm plan.txt",
            "rm plan.txt; ls",
            "rm $(cat list)",
            "rm -r ../",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
        let holds = |paths: &[PathBuf]| Contents::of(paths).in_words();
        assert_eq!(holds(&[home.join("shed")]), "2 empty files");
        std::fs::write(home.join("plan.txt"), "dig").unwrap();
        assert_eq!(holds(&[home.join("plan.txt")]), "1 file, 3 B");
    }
}
