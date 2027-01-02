// ============================================================================
// File: talkos-core/src/core/assistant/real_names.rs
// Module: Real Names (one look-up for every file and folder name)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "My rose beds folder" is called rose_beds, and an AI writes ~/Plots/RoseBeds
// for it. Whatever opens, reads, copies, moves, changes or deletes a file asks
// here first what the name on the disk is.
//
//   - Same name only: spaces, underscores, hyphens, capitals and "%20" make no
//     difference, and everything else does. "Rose beds 2" is another folder. A
//     wrong file is worse than none.
//   - Where: in the folder that was named, and then in the whole home folder. A
//     folder that is closed to him is never looked into.
//   - What comes of it: one is taken, several are a question, and with none he
//     says so.
//   - Not for something new: the name of a file that is made, or where a copy
//     goes, isn't looked up. Whoever calls this has to know which one it is.
// ============================================================================

use super::blanks::{several_fit, Stop};
use super::browser;
use super::engine::{Assistant, Session};
use super::meant::without_kind;
use super::understand::has_extension;
use crate::core::exec::known_names::{self, same_name, Same};
use crate::core::files::find;
use crate::core::paths;
use std::path::{Path, PathBuf};

// ============================================================================
// Types
// ============================================================================

/// What a name turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Real {
    /// This one. It is there.
    One(PathBuf),
    /// Any of these.
    Several(Vec<PathBuf>),
    Nowhere,
}

// ============================================================================
// Constants
// ============================================================================

/// How a step begins that needs a file or a folder which is there already.
const NEEDS_ONE: &[&str] = &[
    "open", "show", "read", "print", "edit", "list", "play", "look", "delete", "remove", "trash",
    "move", "copy", "rename", "run", "launch", "start",
];

/// The same for a name without a path: only with these the rest of the step is
/// one name.
const OF_ONE: &[&str] = &["open", "show", "read", "print", "edit", "delete"];

/// Where the name ends and the place begins that something goes to.
const THEN_A_PLACE: &[&str] = &[" to ", " into ", " in ", " and ", ", "];

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns where a path begins in a step: "~/", "/" or the first letter of
/// "Plots/RoseBeds". An address on the web is none.
fn where_a_path_begins(step: &str) -> Option<usize> {
    let mut at = 0;
    for word in step.split(' ') {
        let quotes = word.len() - word.trim_start_matches(['"', '\'', '`']).len();
        let plain = &word[quotes..];
        let is_one = plain.contains('/') && !plain.contains("://");
        if is_one && (plain.starts_with(['/', '~']) || browser::address(plain).is_none()) {
            return Some(at + quotes);
        }
        at += word.len() + 1;
    }
    None
}

/// Returns what the path in the rest of a step could be, the longest one first.
fn ends_of_a_path(rest: &str) -> Vec<&str> {
    let mut all = vec![rest.len()];
    all.extend(THEN_A_PLACE.iter().filter_map(|word| rest.find(word)));
    all.extend(rest.find(['"', '\'', '`']));
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    all.into_iter().map(|end| &rest[..end]).collect()
}

/// The paths as they are shown, for a question.
pub(super) fn in_words(all: &[PathBuf]) -> Vec<String> {
    all.iter().map(|path| paths::friendly(path)).collect()
}

/// The sentence for the AI when several have that name.
pub(super) fn which_of(all: &[PathBuf]) -> String {
    match several_fit(&in_words(all)) {
        Stop::Exact(says) | Stop::Why(says) => says,
    }
}

// ============================================================================
// Public API: The Look-Up
// ============================================================================

impl Assistant {
    /// Returns what is really called `said`. A path without a beginning starts in
    /// `from` or in the home folder.
    ///
    /// Something that has exactly this name is taken without looking further.
    /// Outside of the home folder nothing else is tried.
    pub(super) fn really_called(&self, said: &str, from: &Path) -> Real {
        let home = &self.parts.home;
        let wants_a_folder = said.ends_with('/');
        let plain = said.trim().trim_end_matches('/');
        if plain.is_empty() {
            return Real::Nowhere;
        }
        let path = paths::expand_home(plain);
        let here = from.join(&path);
        let there = home.join(&path);
        if let Some(one) = [&here, &there].into_iter().find(|one| is_there(one)) {
            return Real::One(one.clone());
        }
        let closed = self.closed_ones();
        // Where it was said to be, letter by letter as far as that goes.
        for named in [&here, &there] {
            match self.one_step_at_a_time(named, wants_a_folder, &closed) {
                Real::Nowhere => {}
                found => return found,
            }
        }
        match here.starts_with(home) || there.starts_with(home) {
            true => self.anywhere_at_home(&path, wants_a_folder, &closed),
            false => Real::Nowhere,
        }
    }

    /// Goes down a path from the home folder, and takes the folder with the same
    /// name wherever one is spelled in another way.
    fn one_step_at_a_time(&self, path: &Path, folder: bool, closed: &[PathBuf]) -> Real {
        let Ok(below) = path.strip_prefix(&self.parts.home) else {
            return Real::Nowhere;
        };
        let mut so_far = self.parts.home.clone();
        let count = below.components().count();
        for (nth, part) in below.components().enumerate() {
            if is_closed(&so_far, closed) {
                return Real::Nowhere;
            }
            let next = so_far.join(part);
            if is_there(&next) {
                so_far = next;
                continue;
            }
            let needs_a_folder = folder || nth + 1 < count;
            let said = part.as_os_str().to_string_lossy();
            let entries = std::fs::read_dir(&so_far).into_iter().flatten().flatten();
            let all = entries.filter_map(|entry| {
                let is_folder = entry.path().is_dir();
                let name = entry.file_name().to_string_lossy().into_owned();
                let hides = name.starts_with('.') && !said.starts_with('.');
                let fits = !hides && (is_folder || !needs_a_folder);
                let same = fits.then(|| same_name(&said, &name, is_folder)).flatten()?;
                Some((same, entry.path()))
            });
            match the_best(all.collect()) {
                Real::One(one) => so_far = one,
                other => return other,
            }
        }
        match is_closed(&so_far, closed) {
            true => Real::Nowhere,
            false => Real::One(so_far),
        }
    }

    /// Looks for the name through the whole home folder. Of several, those count
    /// whose folder was named as well.
    fn anywhere_at_home(&self, path: &Path, folder: bool, closed: &[PathBuf]) -> Real {
        let Some(said) = path.file_name().map(|name| name.to_string_lossy()) else {
            return Real::Nowhere;
        };
        if said.starts_with('.') {
            return Real::Nowhere;
        }
        let parent = path.parent().and_then(Path::file_name);
        let parent = parent
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !matches!(name.as_str(), "." | ".." | "~"));
        let named = path.parent().unwrap_or(Path::new(""));
        let path_is_right = self.parts.home.join(named).is_dir();
        let is_in_it = |path: &Path| {
            let above = path.parent().and_then(Path::file_name);
            let above = above.map(|name| name.to_string_lossy().into_owned());
            above
                .zip(parent.as_deref())
                .is_some_and(|(above, parent)| same_name(parent, &above, true).is_some())
        };
        let mut all = Vec::new();
        let mut has_the_folder = false;
        find::each_below(&self.parts.home, closed, &mut |path, _, about| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let is_folder = about.is_dir();
            has_the_folder |= is_folder
                && parent
                    .as_deref()
                    .is_some_and(|parent| same_name(parent, &name, true).is_some());
            if is_folder || !folder {
                if let Some(same) = same_name(&said, &name, is_folder) {
                    all.push((same, path.to_path_buf()));
                }
            }
        });
        // The folder they mean is somewhere else. If it has nothing like that,
        // one from a third place is not theirs.
        let is_elsewhere = has_the_folder && !path_is_right;
        if is_elsewhere || all.iter().any(|(_, path)| is_in_it(path)) {
            all.retain(|(_, path)| is_in_it(path));
        }
        the_best(all)
    }
}

fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn is_closed(path: &Path, closed: &[PathBuf]) -> bool {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    closed.iter().any(|one| real.starts_with(one))
}

/// The whole name counts more than one without its ending.
fn the_best(all: Vec<(Same, PathBuf)>) -> Real {
    let whole = all.iter().any(|(same, _)| *same == Same::Whole);
    let mut best: Vec<PathBuf> = all
        .into_iter()
        .filter(|(same, _)| !whole || *same == Same::Whole)
        .map(|(_, path)| path)
        .collect();
    best.sort();
    match best.len() {
        0 => Real::Nowhere,
        1 => Real::One(best.remove(0)),
        _ => Real::Several(best),
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the path that is meant, for a tool that reads or changes a file.
    /// One that is nowhere stays as it is, and the tool says so. `Err` asks which
    /// of several.
    pub(super) fn with_its_real_name(&self, said: &str, from: &Path) -> Result<PathBuf, String> {
        match self.really_called(said, from) {
            Real::One(path) => Ok(path),
            Real::Several(all) => Err(which_of(&all)),
            Real::Nowhere => Ok(paths::expand_home(said)),
        }
    }

    /// Returns a command with the names of files as they are on the disk, before
    /// anything judges it: `$HOME` filled in, a space for "%20", and the real name
    /// of what the command needs. `Err` asks which of several.
    pub(super) fn with_real_names(
        &self,
        session: &Session,
        command: &str,
    ) -> Result<String, String> {
        let from = self.cwd(session);
        let command = known_names::filled_in(command, &self.parts.home);
        let command = known_names::with_spaces_in_names(&command, &from);
        known_names::with_what_is_there(&command, &from, &|said, from| match self
            .really_called(said, from)
        {
            Real::One(path) => Ok(Some(path)),
            Real::Several(all) => Err(which_of(&all)),
            Real::Nowhere => Ok(None),
        })
    }

    /// Returns a step that will be done later, like "open ~/Plots/RoseBeds", with
    /// the real name in it. A step that names no file stays as it is.
    ///
    /// `Err` is why it can't be kept: it is nowhere, or it could be several.
    pub(super) fn step_with_real_names(&self, step: &str) -> Result<String, String> {
        let home = self.parts.home.clone();
        let first = step.split_whitespace().next().unwrap_or_default();
        let first = first.to_lowercase();
        if !NEEDS_ONE.contains(&first.as_str()) {
            return Ok(step.to_string());
        }
        if let Some(at) = where_a_path_begins(step) {
            let rest = step[at..].trim_end_matches(['.', '"', '\'', '`', ' ']);
            for said in ends_of_a_path(rest) {
                match self.really_called(said, &home) {
                    Real::One(path) => {
                        let after = &step[at + said.len()..];
                        return Ok([&step[..at], &paths::friendly(&path), after].concat());
                    }
                    Real::Several(all) => return Err(which_of(&all)),
                    Real::Nowhere => {}
                }
            }
            let shortest = ends_of_a_path(rest).pop().unwrap_or(rest);
            return Err(super::work::there_is_no(shortest.trim()));
        }
        // "Open my rose beds folder": a folder or a file, and no program.
        let named = step.trim()[first.len()..].trim().trim_end_matches('.');
        let named = named.trim_matches(['"', '\'', '`']);
        let (name, kind) = without_kind(named);
        let is_a_folder = kind.is_some();
        let is_a_file = has_extension(name) && browser::address(name).is_none();
        if !OF_ONE.contains(&first.as_str()) || !(is_a_folder || is_a_file) {
            return Ok(step.to_string());
        }
        if self.known_folder(&name.to_lowercase()).is_some() {
            return Ok(step.to_string());
        }
        let said = match is_a_folder {
            true => [name, "/"].concat(),
            false => name.to_string(),
        };
        match self.really_called(&said, &home) {
            Real::One(path) => Ok([first.as_str(), " ", &paths::friendly(&path)].concat()),
            Real::Several(all) => Err(which_of(&all)),
            Real::Nowhere => Err(super::work::there_is_no(named)),
        }
    }
}

// END OF FILE
