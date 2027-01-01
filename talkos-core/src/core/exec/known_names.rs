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
//   - Limit: nothing is guessed. A name that isn't there either way stays as it
//     is, and so does an address on the web.
// ============================================================================

use crate::core::paths;
use std::collections::BTreeSet;
use std::path::Path;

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
// Internal Helpers
// ============================================================================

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
}

// END OF FILE
