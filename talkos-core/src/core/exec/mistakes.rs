// ============================================================================
// File: talkos-core/src/core/exec/mistakes.rs
// Module: Known Mistakes
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Spots well-known mistakes in Bash commands before they run.
//
//   - These are the ones that people and language models both make: the
//     command looks right, and does nothing or does harm.
//   - Each comes with the way that works, so whoever wrote the command can
//     put it right.
//   - Nothing is changed here. The answer is text for the person or the model.
//   - Limit: it is a list of known patterns and no proof that a command works.
// ============================================================================

use super::lexer::{self, Command, Script};
use crate::t;

/// Programs that wait for someone at the keyboard, and what to use instead.
const NEEDS_KEYS: &[(&str, &str)] = &[
    ("nano", "sed or a redirect"),
    ("vim", "sed or a redirect"),
    ("vi", "sed or a redirect"),
    ("less", "head or cat"),
    ("more", "head or cat"),
    ("top", "ps aux --sort=-%cpu | head"),
    ("htop", "ps aux --sort=-%cpu | head"),
    ("watch", "the command by itself"),
];

// ============================================================================
// Public API
// ============================================================================

/// Returns why another command would do more of what was probably wanted, and
/// that other command. None if there is nothing better.
///
/// The first one works as well, so the other is only offered.
pub fn better_form(command: &str) -> Option<(String, String)> {
    let script = lexer::parse(command).ok()?;
    let [one] = script.commands.as_slice() else {
        return None;
    };
    let words = plain(one);
    let (name, rest) = words.split_first()?;
    let rest = rest.join(" ");
    match *name {
        "ping" => {
            let counts = words
                .iter()
                .any(|w| w.starts_with("-c") || w.starts_with("-w") || *w == "-h" || *w == "-V");
            (!counts && !rest.is_empty()).then(|| {
                (
                    t!("mistakes.ping_goes_on_until_you_stop").to_string(),
                    command.replacen("ping ", "ping -c 4 ", 1),
                )
            })
        }
        "top" | "htop" if rest.is_empty() => Some((
            t!("mistakes.draws_a_whole_screen_of_its", name = name),
            "ps aux --sort=-%cpu | head".to_string(),
        )),
        "less" | "more" if !rest.is_empty() => Some((
            t!("mistakes.waits_for_keys_to_turn_the", name = name),
            command.replacen(name, "cat", 1),
        )),
        _ => None,
    }
}

/// Returns what is wrong with a command and what works instead, or None.
pub fn known_mistake(command: &str) -> Option<String> {
    let script = lexer::parse(command).ok()?;
    script.commands.iter().find_map(|one| {
        renames_with_a_star(one)
            .or_else(|| renames_inside_find(one))
            .or_else(|| pip_into_the_system(one))
            .or_else(|| eats_its_own_file(one, &script, command))
    })
}

/// Returns the same, plus what can't work or shouldn't be done when nobody is
/// at the keyboard. That is how a model's commands run.
pub fn known_mistake_unattended(command: &str) -> Option<String> {
    known_mistake(command).or_else(|| {
        let script = lexer::parse(command).ok()?;
        if let Some(mistake) = script
            .commands
            .iter()
            .find_map(|one| opens_to_everyone(one).or_else(|| needs_no_sudo(one)))
        {
            return Some(mistake);
        }
        script.commands.iter().find_map(|one| {
            let words = plain(one);
            let (name, rest) = words.split_first()?;
            let (_, instead) = NEEDS_KEYS.iter().find(|(known, _)| known == name)?;
            // "top -bn1" prints its list and is done.
            let prints = |word: &&str| {
                *word == "--batch" || word.starts_with('-') && word[1..].starts_with('b')
            };
            if *name == "top" && rest.iter().any(prints) {
                return None;
            }
            Some(t!(
                "mistakes.waits_for_someone_at_the_keyboard",
                name = name,
                instead = instead
            ))
        })
    })
}

// ============================================================================
// Internal Helpers: One Check for Each Mistake
// ============================================================================

/// Finds a `chmod` such as `o+w`: a model mixes up plus and minus, and then
/// anyone may write. Returns what to say, or None.
fn opens_to_everyone(one: &Command) -> Option<String> {
    let words = plain(one);
    let at = words.iter().position(|w| *w == "chmod")?;
    // The first word that is no option. "-w" begins with a minus and is a mode
    // all the same, so only the letters of real options are passed over.
    let mode = words[at + 1..].iter().find(|w| {
        !w.starts_with("--")
            && w.trim_start_matches('-')
                .contains(|c: char| !"RcfvHLP".contains(c))
    })?;
    let digits = !mode.is_empty() && mode.chars().all(|c| ('0'..='7').contains(&c));
    let open = if digits {
        mode.chars()
            .last()
            .and_then(|c| c.to_digit(8))
            // The last digit is for everyone else, and the 2 in it is the right
            // to write.
            .is_some_and(|others| others & 2 != 0)
    } else {
        mode.split(',').any(|part| {
            part.split_once(['+', '=']).is_some_and(|(who, what)| {
                !who.contains('-') && (who.contains('o') || who.contains('a')) && what.contains('w')
            })
        })
    };
    open.then(|| t!("mistakes.chmod_lets_everyone_on_this_computer", mode = mode))
}

/// Finds `sudo` for files in the home folder. Everything there belongs to the
/// user already, and with sudo it would end up belonging to root.
fn needs_no_sudo(one: &Command) -> Option<String> {
    if one.words.first()?.text != "sudo" {
        return None;
    }
    let words = plain(one);
    let name = *words.first()?;
    let on_files = [
        "find", "chmod", "mv", "cp", "mkdir", "touch", "ls", "cat", "rmdir", "ln", "tee", "zip",
        "tar",
    ];
    let mut places = words[1..]
        .iter()
        .filter(|w| w.starts_with(['/', '~']))
        .peekable();
    places.peek()?;
    (on_files.contains(&name) && places.all(|w| w.starts_with("~/")))
        .then(|| "Files in the home folder need no sudo. Leave it out.".to_string())
}

/// Finds `mv *.txt *.md`: Bash fills in the stars first, so mv sees a list of
/// files and takes the last one for a folder.
fn renames_with_a_star(one: &Command) -> Option<String> {
    let words = plain(one);
    let name = *words.first().filter(|n| ["mv", "cp"].contains(n))?;
    let last = one.words.last()?;
    let files = words.iter().skip(1).filter(|w| !w.starts_with('-')).count();
    let starred = last.expands && without_expansions(&last.text).contains('*');
    (files > 1 && starred).then(|| t!("mistakes.cant_give_many_files_new_names", name = name))
}

/// Finds `find ... -exec mv {} new-{} \;`: `{}` is a whole path, not just a
/// name.
fn renames_inside_find(one: &Command) -> Option<String> {
    let words = plain(one);
    let runs = words
        .iter()
        .position(|w| *w == "-exec" || *w == "-execdir")?;
    let glued = words[runs..]
        .iter()
        .any(|w| w.ends_with("{}") && w.len() > 2 && !w.contains('/'));
    (words.first() == Some(&"find") && glued).then(|| {
        "In find, {} is the whole path, so putting text in front of it doesn't make a new \
         name. It takes a loop over the files, like \
         for f in *.txt; do mv -n -- \"$f\" \"new-$f\"; done"
            .to_string()
    })
}

/// Finds `sort list > list`, which empties the list before sort reads it.
fn eats_its_own_file(one: &Command, script: &Script, command: &str) -> Option<String> {
    let target = one
        .redirects
        .iter()
        .find(|r| !r.append)?
        .target
        .text
        .as_str();
    if target.starts_with("/dev/") {
        return None;
    }
    // Earlier commands in the same pipe read at the same time.
    let same_pipe = command.contains('|') && !command.contains(['&', ';', '\n']);
    let reads = |c: &Command| {
        let name = plain(c).first().copied().unwrap_or_default();
        !["echo", "printf"].contains(&name) && plain(c).iter().skip(1).any(|w| *w == target)
    };
    let eats = reads(one) || (same_pipe && script.commands.iter().any(reads));
    eats.then(|| {
        t!(
            "mistakes.bash_empties_before_the_command_reads",
            target = target
        )
    })
}

/// Returns a word without its `${...}` parts. `"${f%/*}/new"` has a star that
/// Bash uses up before mv sees it.
fn without_expansions(word: &str) -> String {
    let mut kept = String::new();
    // How many `${` are open. Only what stands outside of all of them is kept.
    let mut depth = 0;
    let mut letters = word.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '$' if letters.peek() == Some(&'{') => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => kept.push(c),
            _ => {}
        }
    }
    kept
}

/// Finds pip installing into the system. Since 23.04 Ubuntu keeps pip out of
/// the Python it depends on itself.
fn pip_into_the_system(one: &Command) -> Option<String> {
    let words = plain(one);
    let rest = match words.as_slice() {
        ["pip" | "pip3", rest @ ..] | ["python" | "python3", "-m", "pip", rest @ ..] => rest,
        _ => return None,
    };
    let wanted = rest.iter().skip(1).find(|w| !w.starts_with('-'))?;
    let allowed = [
        "--break-system-packages",
        "-r",
        "-t",
        "--target",
        "--dry-run",
    ]
    .iter()
    .any(|o| rest.contains(o));
    if rest.first() != Some(&"install") || allowed {
        return None;
    }
    Some(format!(
        "The system protects its own Python, so pip can't install into it. Either \
         sudo apt-get install -y python3-{wanted}, or a virtual environment: \
         python3 -m venv .venv && .venv/bin/pip install {wanted}"
    ))
}

/// Returns the words of a command as text, without a `sudo` in front.
fn plain(one: &Command) -> Vec<&str> {
    one.words
        .iter()
        .map(|w| w.text.as_str())
        .skip_while(|w| *w == "sudo")
        .collect()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that renaming many files at once is noticed.
    #[test]
    fn spots_renames_that_cannot_work() {
        for command in [
            "mv report-*.pdf 2026-report-*.pdf",
            "cd ~/Downloads && mv *.txt *.md",
            "sudo mv *.JPG *.jpg",
            "find . -name '*.pdf' -exec mv {} 2026-{} \\;",
        ] {
            let said = known_mistake(command).expect(command);
            assert!(said.contains("for f in"), "{said}");
        }
    }

    /// Checks that opening files to everyone is noticed, and that other modes
    /// are fine.
    #[test]
    fn nobody_opens_files_to_everyone_by_mistake() {
        for command in [
            "chmod o+w ~/notes.txt",
            "chmod -R 777 ~/Documents",
            "find ~/Documents -type f -exec chmod a+rw {} +",
        ] {
            let said = known_mistake_unattended(command).expect(command);
            assert!(said.contains("a-w"), "{said}");
        }
        assert!(known_mistake_unattended("sudo chmod a-w ~/notes.txt").is_some());
        for command in [
            "chmod a-w ~/notes.txt",
            "find ~/Documents -type f -exec chmod a-w {} +",
            "chmod 644 a.txt",
            "chmod u+x run.sh",
            "chmod +x run.sh",
            "sudo cp ~/hosts /etc/hosts",
        ] {
            assert_eq!(known_mistake_unattended(command), None, "{command}");
        }
    }

    /// Checks that reading and writing the same file is noticed, also through a
    /// pipe.
    #[test]
    fn spots_a_file_that_would_be_emptied() {
        assert!(known_mistake("sort list.txt > list.txt").is_some());
        assert!(known_mistake("cat a.txt | sort > a.txt").is_some());
    }

    /// Checks that `top` is fine when it only prints its list.
    #[test]
    fn top_may_print_its_list() {
        for command in ["top -bn1 | head -5", "top -b -n 1", "top -n 1 -b"] {
            assert_eq!(known_mistake_unattended(command), None, "{command}");
        }
        assert!(known_mistake_unattended("top").is_some());
        assert!(known_mistake_unattended("htop").is_some());
    }

    /// Checks that commands that work are not taken for a mistake.
    #[test]
    fn lets_good_commands_through() {
        for command in [
            "mv *.pdf Archive/",
            "mv notes.txt 'plan *.txt'",
            "for f in *.pdf; do mv -n -- \"$f\" \"2026-$f\"; done",
            "for f in ~/x/*.pdf; do mv -n -- \"$f\" \"${f%/*}/2026-${f##*/}\"; done",
            ".venv/bin/pip install requests",
            "pip install -r requirements.txt",
            "pip list",
            "find . -name '*.pdf' -exec mv {} ~/pdfs/ \\;",
            "sort list.txt > sorted.txt",
            "sort list.txt >> list.txt.log",
            "echo a.txt > a.txt",
            "sort a.txt > b.txt && mv b.txt a.txt",
        ] {
            assert_eq!(known_mistake(command), None, "{command}");
        }
    }

    /// Checks that pip is told about Ubuntu's own packages.
    #[test]
    fn keeps_pip_out_of_ubuntus_own_python() {
        for command in [
            "pip3 install requests",
            "python3 -m pip install -U requests",
        ] {
            let said = known_mistake(command).expect(command);
            assert!(said.contains("python3-requests"), "{said}");
        }
    }

    /// Checks that `less` is only a mistake without a person.
    #[test]
    fn a_page_viewer_is_only_wrong_when_nobody_is_there() {
        assert_eq!(known_mistake("less notes.txt"), None);
        assert!(known_mistake_unattended("less notes.txt").is_some());
    }
}

// END OF FILE
