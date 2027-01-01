// ============================================================================
// File: talkos-core/src/core/exec/known_names.rs
// Module: Known Names (commands)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Names in a command that everybody knows are filled in before it is judged.
//
//   - `rm "$HOME/Documents/old.txt"` names one file as plainly as
//     `rm ~/Documents/old.txt` does. Left as it is, nobody could say which file
//     goes, so there would be no copy of it and no way back.
//   - `cp Blue%20Boat.png trips/`: that is how a page on the web writes a space,
//     and a model writes file names the same way. When there is no such file and
//     there is one with a space, that one is meant.
//   - `cat ~/Plots/RoseBeds/list.txt`: a model also makes names up from what it
//     was told. What a command needs and isn't there is looked up under its real
//     name. Where the real one is, the caller knows; which words of a command
//     name something that has to be there already is known here.
//   - A name for something new is never looked up: what `mkdir` makes, where a
//     copy goes, where the output is written.
//   - Limit: nothing is guessed. A name that isn't there either way stays as it
//     is, and so does an address on the web.
// ============================================================================

use super::plan::quote;
use crate::core::paths;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// How a page on the web writes a space.
const A_SPACE: &str = "%20";

// ============================================================================
// Public API: The Home Folder and the Name
// ============================================================================

/// The command with the home folder and the name of the person in place of
/// `$HOME`, `${HOME}`, `$USER` and `$LOGNAME`, where Bash would put them. What
/// Bash would leave alone stays: between single quotes, behind a backslash,
/// and in a text that is handed over with `<<`.
pub fn filled_in(command: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let user = home.rsplit('/').next().unwrap_or_default().to_string();
    let plain = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))
    };
    let sets_it = ["HOME=", "USER=", "LOGNAME="]
        .iter()
        .any(|name| command.contains(name));
    if !plain(&home) || !command.contains('$') || command.contains("<<") || sets_it {
        return command.to_string();
    }
    let known: [(&str, &str); 3] = [("HOME", &home), ("USER", &user), ("LOGNAME", &user)];
    let mut out = String::with_capacity(command.len() + 16);
    let mut rest = command;
    let (mut single, mut double) = (false, false);
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        match c {
            '\\' if !single => {
                out.push(c);
                let next = after.chars().next();
                out.extend(next);
                rest = &after[next.map_or(0, char::len_utf8)..];
                continue;
            }
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '$' if !single => {
                let name = known.iter().find_map(|(name, value)| {
                    let left = match after.strip_prefix('{') {
                        Some(inside) => inside.strip_prefix(name)?.strip_prefix('}')?,
                        None => after.strip_prefix(name).filter(|left| {
                            !left.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                        })?,
                    };
                    Some((*value, left))
                });
                if let Some((value, left)) = name {
                    out.push_str(value);
                    rest = left;
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
        rest = after;
    }
    out
}

// ============================================================================
// Public API: Names with a Space
// ============================================================================

/// Returns a path with a space for each "%20" in it, where that is what the file
/// or the folder is really called. `folder` is where a path without a beginning
/// starts.
pub fn with_its_spaces(path: &str, folder: &Path) -> String {
    let parts = parts_with_a_space(path, folder, &BTreeSet::new());
    in_these(path, &parts, false)
}

/// Does the same for every name in a command, and writes the space so that Bash
/// takes the name as one word.
///
/// The copy of such a file gets the name of the file, so `cp a%20b.txt c/a%20b.txt`
/// has a space in both.
pub fn with_spaces_in_names(command: &str, folder: &Path) -> String {
    // A text that is handed over is no name.
    if !command.contains(A_SPACE) || command.contains("<<") {
        return command.to_string();
    }
    let words = raw_words(command);
    let mut real = BTreeSet::new();
    for word in &words {
        let plain = without_quotes(word);
        let all: Vec<&str> = plain.split('/').collect();
        for nth in parts_with_a_space(&plain, folder, &BTreeSet::new()) {
            real.insert(all[nth].to_string());
        }
    }
    let each = words.into_iter().map(|word| {
        let parts = parts_with_a_space(&without_quotes(word), folder, &real);
        in_these(word, &parts, true)
    });
    each.collect()
}

// ============================================================================
// Public API: The Same Name
// ============================================================================

/// How well a name fits one on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Same {
    Whole,
    /// The file has an ending, and that one wasn't said.
    WithoutEnding,
}

/// Returns a name without what people and models write in different ways: spaces,
/// underscores, hyphens, capitals, and a space the way the web writes it.
fn in_short(name: &str) -> String {
    let name = name.replace(A_SPACE, " ").to_lowercase();
    name.chars().filter(|c| !" _-".contains(*c)).collect()
}

/// Returns whether `real`, a file or a folder on the disk, is what was `said`.
/// None for all that only looks alike.
pub fn same_name(said: &str, real: &str, is_folder: bool) -> Option<Same> {
    let short = in_short(said);
    if short.is_empty() {
        return None;
    }
    if short == in_short(real) {
        return Some(Same::Whole);
    }
    let (stem, _) = real.rsplit_once('.').filter(|_| !is_folder)?;
    (short == in_short(stem)).then_some(Same::WithoutEnding)
}

// ============================================================================
// Public API: What a Command Needs
// ============================================================================

/// Every name after these has to be there.
const NEEDS_ALL: &[&str] = &[
    "cat",
    "less",
    "more",
    "head",
    "tail",
    "ls",
    "stat",
    "file",
    "du",
    "wc",
    "tac",
    "nl",
    "od",
    "xxd",
    "strings",
    "realpath",
    "readlink",
    "sort",
    "diff",
    "cmp",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "rm",
    "rmdir",
    "trash",
    "trash-put",
    "xdg-open",
    "cd",
    "tree",
];
/// All but the last, which is where it goes.
const NOT_THE_LAST: &[&str] = &["cp", "mv", "ln", "rsync"];
/// All but the first, which is what to look for or how to set it.
const NOT_THE_FIRST: &[&str] = &["grep", "sed", "chmod", "chown"];
/// Only the first.
const ONLY_THE_FIRST: &[&str] = &["unzip", "pdftotext"];
/// These make what comes after them.
const MAKES: &[&str] = &["mkdir", "touch"];
/// These make nothing at all.
const MAKES_NOTHING: &[&str] = &[
    "echo", "printf", "true", "test", "[", "pwd", "date", "sleep",
];

/// Where the real one is. None if it is nowhere, and `Err` says why nobody can
/// tell.
type LookUp<'a> = &'a dyn Fn(&str, &Path) -> Result<Option<PathBuf>, String>;

/// Returns a command with the real name for everything that it needs and that
/// isn't there as it is written. `from` is the folder where it will run.
///
/// Only programs that are known here are changed. After one that may have made
/// something new, nothing is looked up any more.
pub fn with_what_is_there(command: &str, from: &Path, real: LookUp) -> Result<String, String> {
    if command.contains("<<") || command.contains(['`', '#']) || command.contains("$(") {
        return Ok(command.to_string());
    }
    let words = raw_words(command);
    let mut out: Vec<String> = words.iter().map(|word| word.to_string()).collect();
    let mut from = from.to_path_buf();
    let mut made: Vec<PathBuf> = Vec::new();
    for one in each_command(&words) {
        let named = |at: &usize| without_quotes(words[*at]);
        let mut at = one
            .words
            .iter()
            .copied()
            .skip_while(|at| words[*at] == "sudo");
        let Some(program) = at.next().map(|at| named(&at)) else {
            continue;
        };
        let mut rest: Vec<usize> = at.collect();
        if program == "find" {
            // After the folders it says what to look for.
            let end = rest
                .iter()
                .position(|at| words[*at].starts_with(['-', '(', '!', '\\']));
            rest.truncate(end.unwrap_or(rest.len()));
        }
        let puts_first = rest
            .iter()
            .any(|at| words[*at].starts_with("-t") || words[*at].starts_with("--target"));
        rest.retain(|at| !words[*at].starts_with('-'));
        let program = program.as_str();
        // "gio trash a.txt", "gio copy a.txt b/"
        let of_gio = match program {
            "gio" if !rest.is_empty() => named(&rest.remove(0)),
            _ => String::new(),
        };
        let (needs, makes) = match program {
            _ if NEEDS_ALL.contains(&program) || program == "find" => (rest, vec![]),
            _ if NOT_THE_LAST.contains(&program) && !puts_first => {
                let last = rest.pop();
                (rest, last.into_iter().collect())
            }
            _ if NOT_THE_FIRST.contains(&program) => (rest.split_off(rest.len().min(1)), vec![]),
            _ if ONLY_THE_FIRST.contains(&program) => {
                rest.truncate(1);
                (rest, vec![])
            }
            _ if MAKES.contains(&program) => (vec![], rest),
            _ if MAKES_NOTHING.contains(&program) => (vec![], vec![]),
            "gio" => match of_gio.as_str() {
                "open" | "trash" | "remove" | "cat" | "info" | "list" | "tree" => (rest, vec![]),
                "copy" | "move" => {
                    let last = rest.pop();
                    (rest, last.into_iter().collect())
                }
                _ => break,
            },
            _ => break,
        };
        // The copy of a file gets the name of the file.
        let mut renamed: Vec<(String, String)> = Vec::new();
        for at in needs {
            let said = named(&at);
            let whole = from.join(paths::expand_home(&said));
            let is_new = made.iter().any(|made| whole.starts_with(made));
            let is_there = whole.symlink_metadata().is_ok();
            let found = match is_new || is_there || !can_be_a_name(words[at], &said) {
                true => None,
                false => real(&said, &from)?,
            };
            if let Some(found) = &found {
                out[at] = for_bash(found);
                renamed.push((last_part(&said), last_part(&found.to_string_lossy())));
            }
            if program == "cd" {
                from = found.unwrap_or(whole);
            }
        }
        for at in makes {
            let said = named(&at);
            let whole = from.join(paths::expand_home(&said));
            let name = last_part(&said);
            let real = renamed.iter().find(|(said, _)| *said == name);
            if let Some((_, real)) = real.filter(|_| !whole.exists()) {
                out[at] = for_bash(&whole.with_file_name(real));
            }
            made.push(whole);
        }
        made.extend(
            one.writes
                .iter()
                .map(|at| from.join(paths::expand_home(&named(at)))),
        );
    }
    Ok(out.concat())
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// The words of one program, and the files that its output goes to, counted in
/// what [`raw_words`] returns.
#[derive(Default)]
struct One {
    words: Vec<usize>,
    writes: Vec<usize>,
}

/// Parts the words where one program ends and the next begins.
fn each_command(words: &[&str]) -> Vec<One> {
    let mut all = vec![One::default()];
    let mut goes_to_a_file = false;
    for (at, word) in words.iter().enumerate() {
        match *word {
            ";" | "|" | "&" | "(" | ")" | "\n" => all.push(One::default()),
            "<" | ">" => goes_to_a_file = true,
            word if word.trim().is_empty() => {}
            _ => {
                let one = all.last_mut().expect("there is always one");
                let is_a_number = word.chars().all(|c| c.is_ascii_digit());
                // The 2 of "2>" and the 1 of "&1".
                let of_an_arrow = is_a_number && matches!(words.get(at + 1), Some(&(">" | "<")));
                match std::mem::take(&mut goes_to_a_file) {
                    true => one.writes.push(at),
                    false if of_an_arrow => {}
                    false => one.words.push(at),
                }
            }
        }
    }
    all
}

/// Whether a word of a command can be the name of a file. A pattern, a variable
/// and a number are none.
fn can_be_a_name(raw: &str, said: &str) -> bool {
    !raw.contains(['*', '?', '[', '{', '$'])
        && !said.contains("://")
        && said.chars().any(char::is_alphabetic)
}

/// Returns the last part of a path.
fn last_part(path: &str) -> String {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or_default().to_string()
}

/// Returns a path the way it stands in a command, with "~" for the home folder.
fn for_bash(path: &Path) -> String {
    match path.strip_prefix(paths::home_dir()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => ["~/", &quote(&rest.to_string_lossy())].concat(),
        Err(_) => quote(&path.to_string_lossy()),
    }
}

/// Returns which parts of a path, counted between its slashes, are called that
/// with a space and not with "%20". A part in `known` is one of them anyway.
fn parts_with_a_space(path: &str, folder: &Path, known: &BTreeSet<String>) -> Vec<usize> {
    if !path.contains(A_SPACE) || path.contains("://") {
        return Vec::new();
    }
    let is_there = |parts: &[String]| {
        let path = paths::expand_home(&parts.join("/"));
        folder.join(path).symlink_metadata().is_ok()
    };
    let mut so_far: Vec<String> = Vec::new();
    let mut found = Vec::new();
    for (nth, part) in path.split('/').enumerate() {
        so_far.push(part.to_string());
        if !part.contains(A_SPACE) || is_there(&so_far) {
            continue;
        }
        so_far[nth] = part.replace(A_SPACE, " ");
        match known.contains(part) || is_there(&so_far) {
            true => found.push(nth),
            false => so_far[nth] = part.to_string(),
        }
    }
    found
}

/// Writes a space for "%20" in these parts of a path. In a command, one that
/// stands outside of quotes gets a backslash, or Bash would part the word there.
fn in_these(word: &str, parts: &[usize], in_bash: bool) -> String {
    if parts.is_empty() {
        return word.to_string();
    }
    let mut out = String::with_capacity(word.len());
    let mut quotes = Quotes::default();
    let (mut nth, mut rest) = (0, word);
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix(A_SPACE).filter(|_| parts.contains(&nth)) {
            out.push_str(match in_bash && !quotes.are_open() {
                true => "\\ ",
                false => " ",
            });
            rest = after;
            continue;
        }
        quotes.goes_by(c);
        nth += usize::from(c == '/');
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Whether what comes next in a command stands between quotes.
#[derive(Default)]
struct Quotes {
    single: bool,
    double: bool,
    /// The sign before was a backslash that counts.
    escaped: bool,
}

impl Quotes {
    fn are_open(&self) -> bool {
        self.single || self.double
    }

    /// Takes in the next sign. Returns whether that sign is one of the quotes or
    /// a backslash, and so no part of the name.
    fn goes_by(&mut self, c: char) -> bool {
        if std::mem::take(&mut self.escaped) {
            return false;
        }
        match c {
            '\\' if !self.single => self.escaped = true,
            '\'' if !self.double => self.single = !self.single,
            '"' if !self.single => self.double = !self.double,
            _ => return false,
        }
        true
    }
}

/// Parts a command where a word begins or ends. All pieces put together are the
/// command again.
fn raw_words(command: &str) -> Vec<&str> {
    let mut quotes = Quotes::default();
    let mut all = Vec::new();
    let mut from = 0;
    for (at, c) in command.char_indices() {
        let kept = quotes.are_open() || quotes.escaped;
        quotes.goes_by(c);
        if !kept && (c.is_whitespace() || ";|&<>()".contains(c)) {
            let end = at + c.len_utf8();
            all.extend([&command[from..at], &command[at..end]]);
            from = end;
        }
    }
    all.push(&command[from..]);
    all
}

/// Returns a word of a command the way the program gets it.
fn without_quotes(word: &str) -> String {
    let mut quotes = Quotes::default();
    word.chars().filter(|c| !quotes.goes_by(*c)).collect()
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_everybody_knows_is_filled_in() {
        let filled = |command: &str| filled_in(command, Path::new("/home/ines"));
        for (command, is) in [
            ("rm \"$HOME/a b.txt\"", "rm \"/home/ines/a b.txt\""),
            ("rm -- ${HOME}/a.txt", "rm -- /home/ines/a.txt"),
            ("ls $HOME", "ls /home/ines"),
            ("id $USER", "id ines"),
            // Bash leaves these alone, or knows better.
            ("echo '$HOME'", "echo '$HOME'"),
            ("echo \\$HOME", "echo \\$HOME"),
            ("echo $HOMES", "echo $HOMES"),
            ("rm \"$f\"", "rm \"$f\""),
            ("HOME=/tmp; rm $HOME/a", "HOME=/tmp; rm $HOME/a"),
            ("cat <<E > a\n$HOME\nE", "cat <<E > a\n$HOME\nE"),
            ("echo \"it's $HOME\"", "echo \"it's /home/ines\""),
        ] {
            assert_eq!(filled(command), is);
        }
        let odd = filled_in("rm $HOME/a", Path::new("/home/a b"));
        assert_eq!(odd, "rm $HOME/a", "Bash would part it there");
    }

    /// A name with "%20" becomes the one with a space, where only that one is
    /// there. Everything else stays letter for letter.
    #[test]
    fn a_space_of_the_web_is_a_space() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        std::fs::create_dir_all(home.join("boat trip/old")).unwrap();
        for name in ["Blue Boat.png", "one%20two.txt", "it's here.txt"] {
            std::fs::write(home.join(name), "x").unwrap();
        }
        for (command, is) in [
            (
                "cp Blue%20Boat.png boat%20trip/",
                "cp Blue\\ Boat.png boat\\ trip/",
            ),
            (
                "cp \"Blue%20Boat.png\" 'boat%20trip/Blue%20Boat.png'; ls",
                "cp \"Blue Boat.png\" 'boat trip/Blue Boat.png'; ls",
            ),
            // It is called that.
            ("rm one%20two.txt", "rm one%20two.txt"),
            // There is no such file either way.
            ("rm red%20boat.png", "rm red%20boat.png"),
            ("mkdir boat%20trip/a%20b", "mkdir boat\\ trip/a%20b"),
            (
                "wget https://example.com/Blue%20Boat.png",
                "wget https://example.com/Blue%20Boat.png",
            ),
            ("date +%H%20", "date +%H%20"),
            ("ls \"it's%20here.txt\"", "ls \"it's here.txt\""),
        ] {
            assert_eq!(with_spaces_in_names(command, home), is);
        }
        let plain = |path: &str| with_its_spaces(path, home);
        assert_eq!(plain("boat%20trip/old"), "boat trip/old");
        assert_eq!(plain("one%20two.txt"), "one%20two.txt");
        assert_eq!(plain("nothing%20here.txt"), "nothing%20here.txt");
    }

    /// Only the way it is written may differ.
    #[test]
    fn a_name_that_looks_alike_is_another() {
        for (said, real, same) in [
            ("RoseBeds", "rose_beds", Some(Same::Whole)),
            ("rose beds", "Rose-Beds", Some(Same::Whole)),
            ("rose%20beds", "rose beds", Some(Same::Whole)),
            ("Garden_Plan.ODT", "garden plan.odt", Some(Same::Whole)),
            ("garden plan", "garden_plan.odt", Some(Same::WithoutEnding)),
            ("rose beds", "rose_beds_2", None),
            ("rose beds", "rose bedding", None),
            ("garden plan.odt", "garden_plan.pdf", None),
            ("___", "_", None),
        ] {
            assert_eq!(same_name(said, real, false), same, "{said} {real}");
        }
        assert_eq!(same_name("trip", "trip.old", true), None, "a folder");
    }

    /// What has to be there is looked up, and what is new stays as it is.
    #[test]
    fn only_what_a_command_needs_is_looked_up() {
        let home = tempfile::tempdir().unwrap();
        let from = home.path();
        std::fs::write(from.join("here.txt"), "x").unwrap();
        let real = |said: &str, _: &Path| match said {
            "RoseBeds" | "~/Plots/RoseBeds" => Ok(Some("/big/rose_beds".into())),
            "Plan.odt" => Ok(Some("/big/my plan.odt".into())),
            "two" => Err("which".to_string()),
            _ => Ok(None),
        };
        for (command, is) in [
            ("ls ~/Plots/RoseBeds", "ls /big/rose_beds"),
            ("cat here.txt Plan.odt", "cat here.txt '/big/my plan.odt'"),
            (
                "rm -r \"RoseBeds\" 2>/dev/null",
                "rm -r /big/rose_beds 2>/dev/null",
            ),
            (
                "find RoseBeds -name Plan.odt",
                "find /big/rose_beds -name Plan.odt",
            ),
            ("grep Plan.odt Plan.odt", "grep Plan.odt '/big/my plan.odt'"),
            ("gio trash RoseBeds", "gio trash /big/rose_beds"),
            ("cd RoseBeds && ls", "cd /big/rose_beds && ls"),
            // Where it goes, and what is made.
            ("cp here.txt RoseBeds", "cp here.txt RoseBeds"),
            (
                "mkdir RoseBeds && ls RoseBeds",
                "mkdir RoseBeds && ls RoseBeds",
            ),
            (
                "echo hi > RoseBeds; cat RoseBeds",
                "echo hi > RoseBeds; cat RoseBeds",
            ),
            (
                "make-it RoseBeds; ls RoseBeds",
                "make-it RoseBeds; ls RoseBeds",
            ),
            ("head -n 5 here.txt", "head -n 5 here.txt"),
            ("ls RoseBeds*", "ls RoseBeds*"),
        ] {
            let got = with_what_is_there(command, from, &real);
            assert_eq!(got.as_deref(), Ok(is));
        }
        // The copy is called what the file is called.
        let got = with_what_is_there("cp Plan.odt new/Plan.odt", from, &real).unwrap();
        assert!(got.ends_with("/new/my plan.odt'"), "{got}");
        assert_eq!(
            with_what_is_there("cat two", from, &real),
            Err("which".into())
        );
    }
}

// END OF FILE
