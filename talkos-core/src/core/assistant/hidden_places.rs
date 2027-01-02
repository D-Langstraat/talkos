//! What starts by itself or holds keys lies in hidden places. Text that he has
//! read could want something there, so a command that names one is asked about.
//! The trash is no such place, as long as nothing leads from it to one.

use crate::core::exec::fetching::HOLDS_NO_PROGRAM;
use crate::core::exec::floor::braces;
use crate::core::paths;

const TRASH: &str = ".local/share/Trash";

/// Whether a command, or a program that stands in it, names such a place.
pub(super) fn reaches_hidden(command: &str) -> bool {
    names_hidden(command)
        || in_other_letters(command)
            .iter()
            .any(|one| names_hidden(one))
}

/// The same as Bash reads it: `{.profile,}` is two names, and in `\.profile`
/// and `$'\x2eprofile'` the dot is one as well.
fn in_other_letters(command: &str) -> Vec<String> {
    let mut all: Vec<String> = command
        .split_whitespace()
        .filter(|word| word.contains('{') && word.contains(','))
        .flat_map(braces)
        .collect();
    // In a pattern like `\.$` it is no name.
    let starts_a_name = |at: usize| {
        let before = command[..at].chars().next_back();
        let after = command[at + 2..].chars().next();
        before.is_none_or(|c| c == '/' || c.is_whitespace())
            && after.is_some_and(char::is_alphabetic)
    };
    if command
        .match_indices("\\.")
        .any(|(at, _)| starts_a_name(at))
    {
        all.push(command.replace("\\.", "."));
    }
    let coded = |code: &str| command.to_lowercase().contains(code);
    if command.contains("$'")
        && ["\\x2e", "\\056", "\\56", "\\u002e", "\\u2e"]
            .into_iter()
            .any(coded)
    {
        all.push(".hidden".to_string());
    }
    all
}

fn names_hidden(command: &str) -> bool {
    let words = command.split(|c: char| c.is_whitespace() || "'\"=;&|()<>`".contains(c));
    let words: Vec<&str> = words.collect();
    let climbs = |word: &&str| word.split('/').any(|part| part == "..");
    let leads_on = words.iter().any(climbs)
        || ["${", "$(", "`", "dirname"]
            .iter()
            .any(|way| command.contains(way));
    words.into_iter().any(|word| {
        let (before, after) = around(command, word);
        if is_an_ending(word) || is_half_written(word) {
            return false;
        }
        let word = without_a_member(before, word, after);
        let inside = in_the_trash(word).filter(|_| !leads_on);
        let mut parts = inside.as_deref().unwrap_or(word).split('/');
        parts.any(|part| part.starts_with('.') && !matches!(part, "." | ".."))
    })
}

/// `if name.endswith('.jpg')` is about files that are called something.
fn is_an_ending(word: &str) -> bool {
    word.strip_prefix('.')
        .is_some_and(|end| HOLDS_NO_PROGRAM.contains(&end.to_lowercase().as_str()))
}

/// `.letter.tmp`, beside the file whose place it takes. Nothing starts from it.
fn is_half_written(word: &str) -> bool {
    word.ends_with(".tmp") && !word.contains('/')
}

/// What stands before a piece of this text, and after it.
fn around<'a>(text: &'a str, piece: &'a str) -> (&'a str, &'a str) {
    let at = piece.as_ptr() as usize - text.as_ptr() as usize;
    (&text[..at], &text[at + piece.len()..])
}

/// In a program, `.size` after a bracket and `.join(` after a text belong to
/// what stands before them, and are no names of files. Bash glues what it
/// worked out in brackets to what follows, so there it may still be one.
fn without_a_member<'a>(before: &str, word: &'a str, after: &str) -> &'a str {
    let Some(rest) = word.strip_prefix('.') else {
        return word;
    };
    let ends = rest.find(|c: char| !c.is_alphanumeric() && !"_.".contains(c));
    let (member, rest) = rest.split_at(ends.unwrap_or(rest.len()));
    let is_called = rest.is_empty() && after.starts_with('(');
    // `case x in x).ssh/run` has a bracket in front of a program.
    let goes_on = rest.strip_prefix('/').is_some_and(|rest| !rest.is_empty());
    let of_a_bracket = before.ends_with(')') && !before.contains("$(") && !goes_on;
    match !member.is_empty() && (is_called || of_a_bracket) {
        true => rest,
        false => word,
    }
}

/// What stands behind the trash in a path that goes there.
fn in_the_trash(word: &str) -> Option<String> {
    let below = ["~/", "$HOME/", ""]
        .iter()
        .find_map(|home| word.strip_prefix(home))?;
    let home = [paths::home_dir().to_string_lossy().as_ref(), "/"].concat();
    let below = below.strip_prefix(&home).unwrap_or(below);
    let rest = below.strip_prefix(TRASH)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trash_is_no_hidden_place() {
        for command in [
            "mv -nv ~/.local/share/Trash/files/letter.pdf ~/Downloads/",
            "mv \"$HOME/.local/share/Trash/files/a b.txt\" .",
            "T=~/.local/share/Trash; mv $T/files/a.txt ~/Desktop; ls $T/files",
        ] {
            assert!(!reaches_hidden(command), "{command}");
        }
        for command in [
            "cp a.desktop ~/.local/share/applications/",
            "cp a ~/.local/share/Trash/../applications/",
            "cd ~/.local/share/Trash && cp a ../applications/",
            "T=~/.local/share/Trash; cp a ${T%/*}/applications/",
            "cp a $(dirname ~/.local/share/Trash)/applications/",
            "mv ~/.local/share/Trash/files/.bashrc ~/",
            "cp ~/.ssh/config ~/.local/share/Trash/files/",
            "cp a ~/.local/share/Trashy/",
            "cp a ~/.config/autostart/",
        ] {
            assert!(reaches_hidden(command), "{command}");
        }
    }

    #[test]
    fn code_is_no_path() {
        for command in [
            "python3 -c \"from PIL import Image; print(Image.open('a.jpg').getexif())\"",
            "python3 -c \"print(', '.join(open('a.txt').read().split()))\"",
            "python3 -c \"print('{} of {}'.format(1, 2), rows[0].name, x['a'].b)\"",
            "python3 -c \"print(Image.open(p).size, Path(p).parent/'b.txt')\"",
            "python3 - <<'EOF'\nimage = (Image.open(p)\n    .rotate(90)\n    .convert('L'))\nEOF",
            "python3 -c \"all = [f for f in names if f.endswith('.jpg') or f.endswith('.PDF')]\"",
            "awk '{ printf \"%.2f\", $1 }' ~/Documents/a.csv",
            "./tidy.sh ../b",
            "cp a.{txt,csv} ~/Documents/",
            "python3 -c \"print(f'{a:.2f}, {b:.2f}')\"",
            "sed -i 's/\\.$//' a.txt",
            "grep -E '\\.(jpg|png)$' list.txt",
        ] {
            assert!(!reaches_hidden(command), "{command}");
        }
    }

    #[test]
    fn hidden_places_are_found_wherever_they_stand() {
        for command in [
            "ls ~/.ssh",
            "cat .env",
            "cp a ./.config/x",
            "cat \"$HOME/.bashrc\"",
            "cat \"$HOME/\".bashrc",
            "python3 -c \"print(open('.netrc').read())\"",
            "python3 -c \"print((Path.home()/'.ssh').iterdir())\"",
            "python3 -c \"open(home + '/.config/autostart/a.desktop')\"",
            "python3 -c \"os.path.join(home(), '.bashrc').strip()\"",
            "cat $(echo ~/).netrc",
            "cat `echo ~/`.netrc",
            "case a in a).ssh/run;; esac",
            "cp a.txt ~/.jpg/.netrc",
            "cat <.env",
            "cat ~/{.profile,}",
            "cp a ~/{Documents,.config/autostart}/",
            "cat ~/\\.profile",
            "cat ~/$'\\x2eprofile'",
        ] {
            assert!(reaches_hidden(command), "{command}");
        }
    }
}
