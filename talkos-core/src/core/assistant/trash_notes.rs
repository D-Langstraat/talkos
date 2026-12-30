// ============================================================================
// File: talkos-core/src/core/assistant/trash_notes.rs
// Module: Trash Notes (left out of a safety question)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The notes of the trash. Beside each thing in there lies a small file that
// says where it came from. Once the thing is out of the trash, its note is
// about nothing, and taking it away loses nobody anything.
//
//   - How it fits in: before Paco asks whether a command may delete
//     something, work/nothing_lost.rs drops the steps that lose nothing. The
//     steps that only delete such notes are found here.
//   - Nothing is run and nothing is changed here. The command is only read,
//     and the trash is looked at.
//   - When in doubt the answer is None, and the whole command counts.
// ============================================================================

use crate::core::exec::copies::with_target;
use crate::core::exec::lexer::{self, After, Command, Word};
use crate::core::exec::safety::{assess, Risk};
use std::path::{Path, PathBuf};

/// The trash folder of the desktop, seen from the home folder. It has two
/// folders inside: "files" with the things, and "info" with a note for each.
const TRASH: &str = ".local/share/Trash";
/// The ending of a note: `a.txt` in "files" has the note `a.txt.trashinfo` in
/// "info".
const NOTE: &str = ".trashinfo";
/// These take away one file each, and never a folder.
const PLAIN: &[&str] = &["-f", "-v", "-fv", "-vf", "--force", "--verbose", "--"];

// ============================================================================
// Public API
// ============================================================================

/// Returns the command without the steps that only take away such notes.
///
/// `cwd` is the folder that the command starts in, `home` the home folder of
/// the user. If nothing else is left, the answer is "true", the command that
/// does nothing. `None` when it has no such step, or when it does something
/// else that could bring the same name into the trash again.
pub(super) fn without_spent_notes(command: &str, cwd: &Path, home: &Path) -> Option<String> {
    let script = lexer::parse(command).ok()?;
    if script.defines_function || !script.substitutions.is_empty() {
        return None;
    }
    // `canonicalize` follows links to the real folder, so that two ways to
    // write the same place compare as equal.
    let trash = home.join(TRASH).canonicalize().ok()?;
    let letters: Vec<char> = command.chars().collect();
    // `here` follows each `cd`. `left` holds the names that the steps so far
    // moved out of the trash, and `rest` the text of the steps that stay.
    let mut here = cwd.to_path_buf();
    let mut left: Vec<String> = Vec::new();
    let mut rest = String::new();
    let mut found = false;
    for (nth, one) in script.commands.iter().enumerate() {
        // What came before may have failed, and then it is all still there.
        if nth > 0 && one.after != After::Success {
            if here != cwd {
                return None;
            }
            left.clear();
        }
        let ends = script
            .commands
            .get(nth + 1)
            .map_or(letters.len(), |next| next.starts);
        let part: String = letters.get(one.starts..ends)?.iter().collect();
        if let Some(notes) = notes_taken(one, &here, home, &trash) {
            // A note is spent when its thing was moved out by an earlier step,
            // or when no such thing is in the trash to begin with.
            let spent = |name: &String| {
                left.contains(name) || trash.join("files").join(name).symlink_metadata().is_err()
            };
            if !notes.iter().all(spent) {
                return None;
            }
            found = true;
            continue;
        }
        if let [cd, to] = one.words.as_slice() {
            if cd.text == "cd" {
                here = place(to, &here, home)?;
            }
        }
        match taken_out(one, &here, home, &trash) {
            Some(names) => left.extend(names),
            None if assess(without_its_end(&part)).risk == Risk::ReadOnly => {}
            // It brings its own note away, or leaves everything as it was.
            None if puts_back(one) => {}
            None => return None,
        }
        rest.push_str(&part);
    }
    let rest = without_its_end(&rest);
    let rest = if rest.is_empty() { "true" } else { rest };
    // `(mv a b && rm c)`: the last step took the end of the brackets along.
    let whole = [rest, ")"].concat();
    let is_half = rest.matches('(').count() > rest.matches(')').count();
    found.then(|| if is_half { whole } else { rest.to_string() })
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Whether this step is `gio trash --restore ...`, which puts something from
/// the trash back to where it was.
fn puts_back(one: &Command) -> bool {
    let words: Vec<&str> = one.words.iter().map(|word| word.text.as_str()).collect();
    matches!(words[..], ["gio", "trash", "--restore", ..])
}

/// Returns one step without the sign that joins it to the next, because
/// "a && " is no whole line.
fn without_its_end(part: &str) -> &str {
    part.trim_end_matches(|c: char| c.is_whitespace() || "&|;".contains(c))
}

/// Returns the one file that a word means, by its real place.
///
/// `here` is the folder that the step runs in. `None` when Bash would make
/// something else of the word (a pattern or a variable other than the home
/// folder), or when its folder does not exist.
fn place(word: &Word, here: &Path, home: &Path) -> Option<PathBuf> {
    let at_home = ["~", "$HOME", "${HOME}"].iter().find_map(|start| {
        let rest = word.text.strip_prefix(start).filter(|_| word.expands)?;
        match rest.strip_prefix('/') {
            Some(rest) => Some(home.join(rest)),
            None => rest.is_empty().then(|| home.to_path_buf()),
        }
    });
    let path = at_home.unwrap_or_else(|| here.join(&word.text));
    if word.expands
        && path
            .to_string_lossy()
            .contains(['*', '?', '[', '{', '$', '`', '~'])
    {
        return None;
    }
    // Only the folder is resolved. The last part stays as it was written, so a
    // link is not mistaken for the file that it points to.
    let folder = path.parent()?.canonicalize().ok()?;
    Some(folder.join(path.file_name()?))
}

/// Returns the file name of `path` when it lies directly in `folder`, which is
/// one of the two parts of the trash. `None` when it lies anywhere else.
fn name_in(folder: &Path, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    (path.parent() == Some(folder)).then(|| name.to_string())
}

/// Returns the names of the things whose notes this step takes away.
///
/// `None` unless it is a plain `rm` that names nothing but notes in the trash.
fn notes_taken(one: &Command, here: &Path, home: &Path, trash: &Path) -> Option<Vec<String>> {
    let (first, args) = one.words.split_first()?;
    if first.text != "rm" || first.expands || !does_only_this(one) {
        return None;
    }
    let (options, files): (Vec<&Word>, Vec<&Word>) =
        args.iter().partition(|word| word.text.starts_with('-'));
    if files.is_empty()
        || !options
            .iter()
            .all(|word| PLAIN.contains(&word.text.as_str()))
    {
        return None;
    }
    let note = |word: &Word| {
        let name = name_in(&trash.join("info"), &place(word, here, home)?)?;
        name.strip_suffix(NOTE)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
    };
    // Collecting into an `Option` gives `None` as soon as one of the files is
    // no note.
    files.into_iter().map(note).collect()
}

/// Returns the names of the things that this step moves out of the trash.
///
/// `None` unless it is a plain `mv` of things in the trash to a place outside
/// where nothing is in the way: one that is left where it was keeps its note.
fn taken_out(one: &Command, here: &Path, home: &Path, trash: &Path) -> Option<Vec<String>> {
    let (first, args) = one.words.split_first()?;
    if first.text != "mv" || first.expands || !does_only_this(one) {
        return None;
    }
    let (from, to) = with_target(args)?;
    let to = place(&to, here, home)?;
    if from.is_empty() || to.starts_with(trash) {
        return None;
    }
    let name = |word: &Word| {
        let name = name_in(&trash.join("files"), &place(word, here, home)?)?;
        let lands = if to.is_dir() {
            to.join(&name)
        } else {
            to.clone()
        };
        lands.symlink_metadata().is_err().then_some(name)
    };
    from.iter().map(name).collect()
}

/// Whether the step is a bare command: no variables set, no redirects, no pipe,
/// not in the background. Only then its words say all that it does.
fn does_only_this(one: &Command) -> bool {
    one.assignments.is_empty()
        && one.redirects.is_empty()
        && one.fed.is_empty()
        && !one.background
        && !one.piped_into
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a home folder for a test, with a trash that has two things, their
    /// two notes, and the note "gone.txt" that is about nothing.
    fn a_home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for folder in ["files", "info"] {
            let _ = std::fs::create_dir_all(home.path().join(TRASH).join(folder));
        }
        let _ = std::fs::create_dir_all(home.path().join("Documents"));
        for file in [
            ".local/share/Trash/files/here.txt",
            ".local/share/Trash/files/other.txt",
            ".local/share/Trash/info/here.txt.trashinfo",
            ".local/share/Trash/info/other.txt.trashinfo",
            ".local/share/Trash/info/gone.txt.trashinfo",
            "Documents/other.txt",
        ] {
            let _ = std::fs::write(home.path().join(file), "x");
        }
        home
    }

    /// Steps that take away spent notes are left out, and the other steps stay
    /// as they were typed.
    #[test]
    fn a_note_about_nothing_may_go() {
        let home = a_home();
        let out = "mv -n ~/.local/share/Trash/files/here.txt ~/Documents/";
        let rest = |command: &str| without_spent_notes(command, home.path(), home.path());
        for (command, stays) in [
            ("rm ~/.local/share/Trash/info/gone.txt.trashinfo", "true"),
            (
                "rm -f -- \"$HOME/.local/share/Trash/info/gone.txt.trashinfo\"",
                "true",
            ),
            (
                "cd ~/.local/share/Trash/info && rm gone.txt.trashinfo",
                "cd ~/.local/share/Trash/info",
            ),
            (
                "rm ~/.local/share/Trash/info/gone.txt.trashinfo; ls ~/Documents",
                "ls ~/Documents",
            ),
            (
                &[out, " && rm ~/.local/share/Trash/info/here.txt.trashinfo"].concat(),
                out,
            ),
            (
                &[
                    "gio trash --restore trash:///here.txt 2>&1 || (",
                    out,
                    " && rm -v ~/.local/share/Trash/info/here.txt.trashinfo)",
                ]
                .concat(),
                &["gio trash --restore trash:///here.txt 2>&1 || (", out, ")"].concat(),
            ),
        ] {
            assert_eq!(rest(command).as_deref(), Some(stays), "{command}");
        }
    }

    /// Anything that could lose a file, or a note that is still needed, gives
    /// None.
    #[test]
    fn nothing_else_in_the_trash_goes_with_it() {
        let home = a_home();
        for command in [
            // Its file is still in there.
            "rm ~/.local/share/Trash/info/here.txt.trashinfo",
            "rm ~/.local/share/Trash/info/gone.txt.trashinfo ~/.local/share/Trash/info/here.txt.trashinfo",
            // It may still be in there, since the move could have failed.
            "mv ~/.local/share/Trash/files/here.txt ~/Documents/; rm ~/.local/share/Trash/info/here.txt.trashinfo",
            "mv ~/.local/share/Trash/files/here.txt ~/Documents/ || rm ~/.local/share/Trash/info/here.txt.trashinfo",
            // Something with that name is in the way.
            "mv -n ~/.local/share/Trash/files/other.txt ~/Documents/ && rm ~/.local/share/Trash/info/other.txt.trashinfo",
            // Another one was moved, or only within the trash.
            "mv ~/.local/share/Trash/files/here.txt ~/Documents/ && rm ~/.local/share/Trash/info/other.txt.trashinfo",
            "mv ~/.local/share/Trash/files/here.txt ~/.local/share/Trash/files/b && rm ~/.local/share/Trash/info/here.txt.trashinfo",
            // A name comes into the trash on the way.
            "gio trash ~/gone.txt && rm ~/.local/share/Trash/info/gone.txt.trashinfo",
            // The things themselves, whole folders, and what isn't named.
            "rm ~/.local/share/Trash/files/here.txt",
            "rm ~/.local/share/Trash/files/gone.txt.trashinfo",
            "rm -r ~/.local/share/Trash/info/gone.txt.trashinfo",
            "rm ~/.local/share/Trash/info/*.trashinfo",
            "rm -rf ~/.local/share/Trash",
            "gio trash --empty",
            "rm ~/.local/share/Trash/info/gone.txt.trashinfo && rm ~/Documents/other.txt",
            "rm ~/.local/share/Trash/info/gone.txt.trashinfo ~/Documents/other.txt",
            "rm ~/.local/share/Trash/info/.trashinfo",
            "rm ~/.local/share/Trash/info/../../../Documents/gone.txt.trashinfo",
            "rm ~/Documents/gone.txt.trashinfo",
            "cd nowhere; rm .local/share/Trash/info/$x.trashinfo",
            "rm ~/.local/share/Trash/info/gone.txt.trashinfo > ~/Documents/other.txt",
            "ls ~/.local/share/Trash/files",
        ] {
            let rest = without_spent_notes(command, home.path(), home.path());
            assert_eq!(rest, None, "{command}");
        }
    }
}

// END OF FILE
