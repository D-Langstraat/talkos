// =============================================================================
// File: talkos-core/src/core/exec/own_git.rs
// Module: exec::own_git
// -----------------------------------------------------------------------------
// PURPOSE
// -----------------------------------------------------------------------------
// Says whether a folder with a git project in it has programs of its own that
// git starts when somebody only looks.
//
// - `git status` and `git diff` change nothing, so they run without a question.
//   But git reads the settings that lie in the project itself, and some of them
//   name a program: one that shows differences, one that every file goes
//   through, one that watches the folder.
// - A project that comes from somewhere else, unpacked from an archive, can
//   bring such settings along. Then "only looking" runs a stranger's program.
// - A plain clone never has them, so nearly nobody is ever asked because of
//   this.
// =============================================================================

use std::path::{Path, PathBuf};

// -----------------------------------------------------------------------------
// What counts
// -----------------------------------------------------------------------------

/// The last part of a setting whose value git starts as a program, or that
/// brings in more settings from another file.
const STARTS_ONE: &[&str] = &[
    "external",
    "command",
    "textconv",
    "clean",
    "smudge",
    "process",
    "pager",
    "editor",
    "sshcommand",
    "askpass",
    "hookspath",
    "path",
    "program",
    "driver",
    "helper",
];

/// Settings files bigger than this aren't read, and count as having one.
const MOST: u64 = 256 * 1024;

// -----------------------------------------------------------------------------
// Looking
// -----------------------------------------------------------------------------

/// Whether git, started in `folder`, would start a program that the project
/// names.
///
/// In: the folder where the command runs. Out: `true` when there is one, or
/// when that can't be told. `false` outside of any project.
pub fn starts_its_own(folder: &Path) -> bool {
    let Some(settings) = settings_of(folder) else {
        return false;
    };
    settings.iter().any(|file| match read(file) {
        Read::Nothing => false,
        Read::Text(text) => names_one(&text),
        Read::Unsure => true,
    })
}

/// The settings files of the project that `folder` lies in. Git looks for the
/// project from the folder upwards, and so does this.
fn settings_of(folder: &Path) -> Option<Vec<PathBuf>> {
    let kept = folder
        .ancestors()
        .find_map(|at| Some(at.join(".git")).filter(|git| git.exists()))
        // A folder that is only the kept part, with no files beside it.
        .or_else(|| Some(folder.to_path_buf()).filter(|at| at.join("HEAD").is_file()))?;
    let kept = match std::fs::read_to_string(&kept) {
        // A second working folder has a line that says where the rest is.
        Ok(line) if kept.is_file() => {
            let to = line.trim().strip_prefix("gitdir:")?.trim().to_string();
            kept.parent()?.join(to)
        }
        _ => kept,
    };
    let mut all = vec![kept.join("config"), kept.join("config.worktree")];
    // Such a second folder shares the settings of the first.
    if let Ok(shared) = std::fs::read_to_string(kept.join("commondir")) {
        all.push(kept.join(shared.trim()).join("config"));
    }
    Some(all)
}

/// What came of reading one file.
enum Read {
    Nothing,
    Text(String),
    /// It's there, and it can't be read or is far too big.
    Unsure,
}

/// Reads a settings file, and never waits on one that isn't a plain file.
fn read(file: &Path) -> Read {
    let Ok(about) = std::fs::metadata(file) else {
        return Read::Nothing;
    };
    if !about.is_file() || about.len() > MOST {
        return Read::Unsure;
    }
    std::fs::read_to_string(file).map_or(Read::Unsure, Read::Text)
}

/// Whether settings in git's own form name a program.
///
/// In: the text of the file. `[diff "x"]` and the lines below belong together,
/// and a name may stand behind the bracket on the same line.
fn names_one(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        let line = match line.starts_with('[') {
            true => line.rsplit_once(']').map_or("", |(_, after)| after).trim(),
            false => line,
        };
        let (name, value) = line.split_once('=').unwrap_or((line, ""));
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        match name.as_str() {
            // Yes or no is git's own watcher. Anything else is a program.
            "fsmonitor" => !["true", "false", "yes", "no", "on", "off", "0", "1", ""]
                .contains(&value.to_ascii_lowercase().as_str()),
            _ => STARTS_ONE.contains(&name.as_str()),
        }
    })
}

// -----------------------------------------------------------------------------
// Tests
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// What every clone has, and nothing in it is a program.
    const PLAIN: &str = "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\
        \tbare = false\n\tfsmonitor = true\n[remote \"origin\"]\n\
        \turl = https://example.org/kite.git\n\
        \tfetch = +refs/heads/*:refs/remotes/origin/*\n\
        [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n";

    #[test]
    fn a_project_that_brings_a_program_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("kite/src");
        std::fs::create_dir_all(&inside).unwrap();
        assert!(!starts_its_own(&inside), "no project at all");
        let git = dir.path().join("kite/.git");
        std::fs::create_dir(&git).unwrap();
        for (more, there) in [
            ("", false),
            ("[core]\n\tfsmonitor = ./watch.sh\n", true),
            ("[core] fsmonitor = ./watch.sh\n", true),
            ("[diff]\n\tEXTERNAL = ./show.sh\n", true),
            ("[diff \"pic\"]\n\ttextconv = ./show.sh\n", true),
            ("[filter \"x\"]\n\tclean = ./through.sh\n", true),
            ("[include]\n\tpath = ../more\n", true),
        ] {
            std::fs::write(git.join("config"), [PLAIN, more].concat()).unwrap();
            assert_eq!(starts_its_own(&inside), there, "{more}");
        }
    }
}

// END OF FILE
