//! `rm`, for someone's own files.
//!
//! What it takes is gone for good. The trash has the same result for whoever
//! typed it, and it gives things back. So it says what would go, and offers
//! both.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::engine::{out_of_the_trash, Assistant, Pending, Session};
use super::reply::Reply;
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
            (0, n) => format!("{more}{n} empty folders"),
            (1, _) if self.bytes == 0 => "1 empty file".to_string(),
            (1, _) => format!("1 file, {}", human_size(self.bytes)),
            (n, _) if self.bytes == 0 => format!("{more}{n} empty files"),
            (n, _) => format!("{more}{n} files, {}", human_size(self.bytes)),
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
        [one, two] => Some(format!("{one} and {two}")),
        many => Some(format!("{} things in {}", many.len(), paths::friendly(cwd))),
    }
}

/// "*.tmp" in the last part of a path. `None` when it fits nothing.
fn starred(at: &Path) -> Option<Vec<PathBuf>> {
    let form = at.file_name()?.to_str()?;
    if form.contains(['?', '[', '{', '$']) || !form.contains('*') {
        return None;
    }
    let parts: Vec<&str> = form.split('*').collect();
    let fits = |name: &str| {
        let (first, rest) = (parts[0], &parts[1..]);
        let Some(mut left) = name.strip_prefix(first) else {
            return false;
        };
        let (last, between) = rest.split_last().unwrap_or((&"", &[]));
        for part in between {
            match left.find(part) {
                Some(found) => left = &left[found + part.len()..],
                None => return false,
            }
        }
        left.ends_with(last)
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(at.parent()?)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| fits(name) && (!name.starts_with('.') || form.starts_with('.')))
        .map(|name| at.with_file_name(name))
        .collect();
    found.sort();
    (!found.is_empty()).then_some(found)
}

impl Assistant {
    /// Someone typed an `rm` for things of their own.
    pub(super) fn trash_or_for_good(
        &mut self,
        session: &mut Session,
        plan: &Plan,
    ) -> Option<Reply> {
        let [command] = plan.commands.as_slice() else {
            return None;
        };
        let home = self.parts.home.canonicalize().ok()?;
        let paths = named(command, &self.cwd(session), &home)?;
        let holds = Contents::of(&paths).in_words();
        let what = match paths.as_slice() {
            [only] => paths::friendly(only),
            many => format!("{} things", many.len()),
        };
        let mut trash = Plan::new(
            format!("Move {what} to the trash"),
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
            format!("Moved {what} to the trash."),
            paths.iter().map(|p| out_of_the_trash(p)).collect(),
        );
        session.pending = Some(Pending::Remove(plan.clone(), trash));
        let about = match paths.as_slice() {
            [only] if only.is_dir() => format!("{what} holds {holds}. Should it"),
            [_] => format!("That's {holds}. Should it"),
            _ => format!("That's {holds} in all. Should they"),
        };
        let text = format!("{about} go to the trash, or for good?");
        Some(
            Reply {
                asks: true,
                careful: true,
                ..Reply::say(text)
            }
            .choice("Move to the trash, where it can come back", "to the trash")
            .choice("Delete for good", "delete for good")
            .choice("No", "no")
            .details(command.clone()),
        )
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
