//! `cd Typo; rm -rf *`: where a `cd` may not work, or doesn't last, what comes
//! after it happens in the folder before. So whoever judges a line judges it
//! for both.

use std::path::{Path, PathBuf};

use super::lexer::{self, After, Command};

/// The same line with each `cd` that isn't certain taken out. `None` where
/// every one of them is.
pub(super) fn without_doubtful(line: &str, cwd: &Path, home: &Path) -> Option<String> {
    if !["cd", "pushd"].iter().any(|word| line.contains(word)) {
        return None;
    }
    let all = lexer::parse(line).ok()?.commands;
    // In brackets, in a pipe and in the background it is over with them.
    let is_plain = !line.contains('(') && !line.contains("{ ");
    let is_plain = is_plain && all.iter().all(|one| !one.background);
    let in_a_pipe = |at: usize| all[at].piped_into || all.get(at + 1).is_some_and(|n| n.piped_into);
    let mut letters: Vec<char> = line.chars().collect();
    let mut here = cwd.to_path_buf();
    let mut any = false;
    for (at, one) in all.iter().enumerate() {
        let Some((word, to)) = moves(one) else {
            continue;
        };
        let there = to.and_then(|to| place(to, &here, home));
        let is_there = there.as_ref().is_some_and(|there| there.is_dir());
        let is_certain = is_there || made_before(&all[..at], to) || nothing_after(&all[at + 1..]);
        if let Some(there) = there {
            here = there;
        }
        if is_plain && !in_a_pipe(at) && is_certain {
            continue;
        }
        let from = (one.starts..letters.len()).find(|&n| {
            let ends = letters.get(n + word.len());
            letters[n..].starts_with(&word.chars().collect::<Vec<_>>())
                && ends.is_none_or(|c| !c.is_alphanumeric())
        })?;
        letters[from] = ':';
        for letter in &mut letters[from + 1..from + word.len()] {
            *letter = ' ';
        }
        any = true;
    }
    any.then(|| letters.into_iter().collect())
}

/// `cd`, also behind `builtin`, and where to. Alone it is the home folder.
fn moves(one: &Command) -> Option<(&'static str, Option<&str>)> {
    let mut words = one.words.iter().map(|word| word.text.as_str());
    let first = words.find(|word| !["builtin", "command"].contains(word))?;
    let word = ["cd", "pushd"].into_iter().find(|word| *word == first)?;
    let to = words.find(|word| !word.starts_with('-') || *word == "-");
    Some((word, Some(to.unwrap_or("~"))))
}

fn place(to: &str, here: &Path, home: &Path) -> Option<PathBuf> {
    let rest = ["~", "$HOME", "${HOME}"]
        .iter()
        .find_map(|start| to.strip_prefix(start))
        .filter(|rest| rest.is_empty() || rest.starts_with('/'));
    let there = match rest {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => here.join(to),
    };
    (to != "-" && !there.to_string_lossy().contains(['$', '*', '?', '`'])).then_some(there)
}

/// `mkdir out; cd out`
fn made_before(before: &[Command], to: Option<&str>) -> bool {
    let first = |path: &str| {
        path.trim_start_matches("./")
            .split('/')
            .next()
            .map(String::from)
    };
    let to = to.and_then(first);
    before.iter().any(|one| match one.name() {
        Some("mkdir") => one.words[1..].iter().any(|word| first(&word.text) == to),
        // From here on the first thing that fails is the last.
        Some("set") => one.words[1..].iter().any(|word| {
            word.text == "errexit" || word.text.starts_with('-') && word.text.contains('e')
        }),
        _ => false,
    })
}

/// All that follows needs it to have worked: `cd out && rm *`, or
/// `cd out || exit`.
fn nothing_after(after: &[Command]) -> bool {
    let leaves = |one: &Command| {
        one.after == After::Failure && matches!(one.name(), Some("exit" | "return" | "die"))
    };
    after.first().is_none_or(leaves)
        || after
            .iter()
            .all(|one| matches!(one.after, After::Success | After::Pipe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cd_counts_only_where_it_is_certain() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Letters/old")).unwrap();
        let read = |line: &str| without_doubtful(line, home.path(), home.path());
        for line in [
            "cd Letters; rm -rf *",
            "cd ~/Letters/old; ls",
            "cd Letters; cd old; rm *",
            "cd Typo && rm -rf *",
            "cd Typo && ls | sort",
            "cd Typo || exit 1; rm -rf *",
            "mkdir -p out/a; cd out/a; rm -rf *",
            "set -euo pipefail; cd Typo; rm -rf *",
            "cd; ls",
            "cd Typo",
            "echo cd is a word",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
        for (line, other) in [
            ("cd Typo; rm -rf *", ":  Typo; rm -rf *"),
            ("cd Typo\nrm -rf *", ":  Typo\nrm -rf *"),
            ("cd Typo && ls; rm -rf *", ":  Typo && ls; rm -rf *"),
            ("(cd Letters); rm -rf *", "(:  Letters); rm -rf *"),
            ("cd Letters | cat; rm *", ":  Letters | cat; rm *"),
            ("cd Letters & rm *", ":  Letters & rm *"),
            ("cd $there; rm *", ":  $there; rm *"),
            ("builtin cd Typo; rm *", "builtin :  Typo; rm *"),
            ("cd Typo || true; rm *", ":  Typo || true; rm *"),
        ] {
            assert_eq!(read(line).as_deref(), Some(other), "{line}");
        }
    }
}
