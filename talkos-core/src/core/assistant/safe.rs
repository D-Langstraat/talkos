//! A way back from every job, also when it goes wrong.
//!
//! Before a command changes, moves or deletes files, there is a copy of them
//! (see `exec::copies`). Afterwards, what really happened is written down as
//! one change, so "undo that" takes the whole job back.

use super::engine::{out_of_the_trash, Assistant, Session};
use crate::core::exec::copies::{self, Targets, Without};
use crate::core::exec::floor::Reach;
use crate::core::exec::lexer;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::safety::{Assessment, Risk};
use crate::core::exec::unwrap;
use crate::core::exec::witness::{Traces, Witness};
use crate::core::paths;
use crate::core::undo::COPY;
use crate::t;
use std::path::{Path, PathBuf};

/// How well a command is covered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Cover {
    /// It loses nothing that is there now.
    NothingToLose,
    /// A copy will be kept, and it can come back.
    Copy,
    /// There can't be a copy.
    None(Without),
    /// Not about files, or about the system's own.
    NotTheirs,
}

impl Cover {
    /// Nothing can be lost here.
    pub fn is_safe(&self) -> bool {
        matches!(self, Cover::NothingToLose | Cover::Copy)
    }

    /// Said before it is done.
    pub fn in_words(&self) -> &'static str {
        match self {
            Cover::Copy => t!("safe.ill_keep_a_copy_first_so"),
            Cover::None(Without::TooBig) => {
                t!("safe.its_too_much_to_keep_a")
            }
            Cover::NothingToLose => "",
            Cover::None(Without::Unnamed) => {
                t!("safe.i_cant_tell_which_files_it")
            }
            _ => t!("safe.i_cant_undo_this_one"),
        }
    }
}

/// What was seen before a command ran.
#[derive(Default)]
pub(super) struct Before {
    witness: Option<Witness>,
    copy: Option<String>,
    /// What goes to the trash, where it can be fetched from again.
    trashed: Vec<PathBuf>,
    /// What the command names, by its real place. Nothing when that couldn't be
    /// told.
    about: Vec<PathBuf>,
    /// A part of it goes on after the command has come back, with "&".
    goes_on: bool,
}

impl Before {
    /// Something was noted or kept to take it back with.
    pub(super) fn comes_back(&self) -> bool {
        self.witness.is_some() || self.copy.is_some()
    }
}

/// What happened, and the commands that take it back, first one first.
#[derive(Debug, Default)]
pub(super) struct After {
    pub traces: Option<Traces>,
    pub back: Vec<String>,
    /// Something was lost, and there is no copy of it.
    pub lost: bool,
}

impl Assistant {
    pub(super) fn targets(&self, commands: &[String], cwd: &Path) -> Targets {
        copies::targets(commands, cwd, &self.parts.home)
    }

    pub(super) fn cover(&self, session: &Session, plan: &Plan, rating: &Assessment) -> Cover {
        if rating.risk <= Risk::Build || rating.sudo {
            return Cover::NotTheirs;
        }
        let targets = self.targets(&plan.commands, &self.cwd(session));
        match self.parts.copies.would_keep(&targets) {
            Ok(true) => Cover::Copy,
            Ok(false) if targets.sure && !targets.files => Cover::NotTheirs,
            Ok(false) => Cover::NothingToLose,
            Err(without) => Cover::None(without),
        }
    }

    /// `python3 tidy.py`: he reads what is in it, as he does with a script for
    /// Bash, and says so when it deletes whole folders.
    pub(super) fn a_program_that_takes_folders(
        &self,
        session: &Session,
        plan: &Plan,
    ) -> Option<String> {
        const MOST: u64 = 256 * 1024;
        let cwd = self.cwd(session);
        let programs = plan.commands.iter().filter_map(|line| {
            let script = crate::core::exec::lexer::parse(line).ok()?;
            Some(script.commands.into_iter().map(|one| one.words))
        });
        programs.flatten().find_map(|mut words| {
            while let Some(off) = unwrap::off(&words) {
                match off.inside {
                    unwrap::Inside::Words(inner) => words = inner,
                    unwrap::Inside::Text(_) => return None,
                }
            }
            let file = unwrap::code_file(&words)?;
            let path = cwd.join(paths::expand_home(&file.text));
            let about = std::fs::metadata(&path).ok()?;
            if !about.is_file() || about.len() > MOST {
                return None;
            }
            let text = std::fs::read_to_string(&path).ok()?;
            unwrap::takes_folders_away(&text).then(|| file.text.clone())
        })
    }

    /// Paco never touches the copies, whatever a model comes up with.
    pub(super) fn reaches_the_copies(&self, session: &Session, plan: &Plan) -> bool {
        if plan.typed || plan.assess().risk <= Risk::ReadOnly {
            return false;
        }
        // Taking a snapshot is his own part of it, in words of his own.
        let own = |command: &&String| super::snapshots::is_own(command);
        let commands: Vec<String> = plan.commands.iter().filter(|c| !own(c)).cloned().collect();
        let reach = Reach::of(&commands, &self.cwd(session), &self.parts.home);
        super::snapshots::are_touched_by(&commands, &reach)
            || super::backup::is_touched_by(&reach)
            || self.parts.copies.are_touched_by(&reach)
    }

    pub(super) fn look_first(
        &self,
        commands: &[String],
        cwd: &Path,
        rating: &Assessment,
    ) -> Result<Before, Box<(Without, Before)>> {
        if rating.risk <= Risk::Build || rating.sudo {
            return Ok(Before::default());
        }
        let targets = self.targets(commands, cwd);
        let files = targets.all();
        let witness = Witness::of(&commands.join(" && "), cwd, &self.parts.home, &files);
        // The witness knows them by their real place.
        let in_place = |path: &PathBuf| {
            let folder = path.parent()?.canonicalize().ok()?;
            Some(folder.join(path.file_name()?))
        };
        let trashed: Vec<PathBuf> = match commands.iter().any(|one| one.contains("--empty")) {
            true => Vec::new(),
            false => targets.trashed.iter().filter_map(in_place).collect(),
        };
        let before = |copy| Before {
            witness,
            copy,
            trashed,
            about: files.iter().filter_map(in_place).collect(),
            goes_on: commands.iter().any(|line| goes_on_behind(line)),
        };
        match self.parts.copies.keep(&targets, self.is_private()) {
            Ok(copy) => Ok(before(copy)),
            // Whoever relied on it has to hear about that before it runs.
            Err(why) => {
                self.log("INFO", &format!("no copy first: {why:?}"));
                Err(Box::new((why, before(None))))
            }
        }
    }

    pub(super) fn look_after(&self, before: Before) -> After {
        let mut traces = before.witness.and_then(|w| w.after());
        if let Some(traces) = &mut traces {
            seen_in_the_trash(traces, &before.trashed);
        }
        let mut back = traces.as_ref().map_or_else(Vec::new, Traces::moves_back);
        let moved = traces.as_ref().map_or(&[][..], |t| t.moved.as_slice());
        // A folder that was emptied and taken away is there again before
        // something goes back into it.
        let mut gone: Vec<&Path> = moved.iter().filter_map(|(old, _)| old.parent()).collect();
        gone.retain(|folder| !folder.exists());
        gone.sort_unstable();
        gone.dedup();
        for folder in gone {
            back.insert(
                0,
                ["mkdir -p -- ", &quote(&folder.to_string_lossy())].concat(),
            );
        }
        // Nothing is gone yet when it goes on behind, so all of it stays kept.
        let copied = before
            .copy
            .filter(|name| before.goes_on || self.parts.copies.settle(name, moved));
        let lost = traces.as_ref().map_or(&[][..], |t| t.lost.as_slice());
        let in_the_trash = |file: &PathBuf| {
            let whole = before.trashed.iter().find(|one| file.starts_with(one));
            whole.is_some_and(|one| one.symlink_metadata().is_err())
        };
        let went = before.trashed.iter().filter(|one| lost.contains(one));
        let went = went.filter(|one| in_the_trash(one));
        back.extend(went.map(|one| out_of_the_trash(one)));
        // Each other one that is gone or changed has to be in the copy.
        // Another program can write in the same folder at that time. What it
        // changed is no reason to give up the way back for this.
        let somebody_elses = |file: &PathBuf| {
            let named = before.about.iter().any(|one| file.starts_with(one));
            !before.about.is_empty() && !named && file.symlink_metadata().is_ok()
        };
        let files: Vec<PathBuf> = lost
            .iter()
            .filter(|file| !in_the_trash(file) && !somebody_elses(file))
            .cloned()
            .collect();
        let lost = !files.is_empty()
            && !copied
                .as_ref()
                .is_some_and(|name| self.parts.copies.hold(name, &files));
        if let Some(name) = copied {
            back.push(format!("{COPY}{name}"));
        }
        After { traces, back, lost }
    }
}

/// Whether a part of this line is sent to the background. One that can't be
/// read may well do so.
fn goes_on_behind(line: &str) -> bool {
    lexer::parse(line).map_or(true, |script| {
        script.commands.iter().any(|one| one.background)
    })
}

/// Where the command names the trash, a file is seen to arrive there. It comes
/// out of it the way anything does, and the notes beside it are nobody's files.
fn seen_in_the_trash(traces: &mut Traces, trashed: &[PathBuf]) {
    let is_there = |path: &Path| path.to_string_lossy().contains("/share/Trash/");
    traces.made.retain(|path| !is_there(path));
    let lost = &mut traces.lost;
    traces.moved.retain(|(old, new)| {
        let went = is_there(new) && trashed.contains(old);
        if went {
            lost.push(old.clone());
        }
        !went
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_runs_on_behind_is_seen() {
        for line in ["rm -r big &", "(rm -r big) & echo ok", "sleep 1 & rm a"] {
            assert!(goes_on_behind(line), "{line}");
        }
        for line in ["rm -r big && echo ok", "rm 'a & b'", "rm a 2>&1"] {
            assert!(!goes_on_behind(line), "{line}");
        }
    }

    #[test]
    fn what_went_to_the_trash_isnt_lost() {
        let path = |text: &str| PathBuf::from(text);
        let trash = "/home/ana/.local/share/Trash";
        let mut traces = Traces {
            moved: vec![
                (
                    path("/home/ana/a.txt"),
                    path(&[trash, "/files/a.txt"].concat()),
                ),
                (path("/home/ana/b.txt"), path("/home/ana/c/b.txt")),
            ],
            made: vec![
                path(&[trash, "/info/a.txt.trashinfo"].concat()),
                path("/home/ana/new"),
            ],
            lost: Vec::new(),
        };
        seen_in_the_trash(&mut traces, &[path("/home/ana/a.txt")]);
        assert_eq!(traces.moved.len(), 1);
        assert_eq!(traces.made, [path("/home/ana/new")]);
        assert_eq!(traces.lost, [path("/home/ana/a.txt")]);
    }
}
