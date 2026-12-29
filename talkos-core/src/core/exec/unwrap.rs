//! What a command really starts.
//!
//! `sudo -u me nice -n 5 env A=1 rm x` is `rm x` with three things in front of
//! it. Whoever judges a command has to see the same one: the rating, the floor
//! under the home folder, and the copies that are kept before a change. So it
//! is worked out in one place, and quotes are gone by the time it gets here.

use super::lexer::{Fed, Word};
use super::only_reads::{self, Does};
use std::path::Path;

/// Something that starts another program: its options, and how many words of
/// its own come before that program.
struct Wrapper {
    names: &'static [&'static str],
    /// Letters that stand alone, and letters that take a value.
    alone: &'static str,
    valued: &'static str,
    /// The same as whole words. A `=` at the end takes a value.
    long: &'static [&'static str],
    skip: usize,
}

const WRAPPERS: &[Wrapper] = &[
    Wrapper {
        names: &["sudo", "doas", "pkexec"],
        alone: "AbBEHiknNPsS",
        valued: "CDghpRrTtuU",
        long: &[
            "askpass",
            "background",
            "bell",
            "preserve-env",
            "set-home",
            "login",
            "shell",
            "non-interactive",
            "stdin",
            "reset-timestamp",
            "keep-cwd",
            "disable-internal-agent",
            "user=",
            "group=",
            "prompt=",
            "host=",
            "chdir=",
            "chroot=",
            "role=",
            "type=",
            "close-from=",
            "command-timeout=",
            "other-user=",
        ],
        skip: 0,
    },
    Wrapper {
        names: &[
            "command", "builtin", "nohup", "busybox", "toybox", "chronic", "unbuffer",
        ],
        alone: "p",
        valued: "",
        long: &[],
        skip: 0,
    },
    Wrapper {
        names: &["exec"],
        alone: "cl",
        valued: "a",
        long: &[],
        skip: 0,
    },
    Wrapper {
        names: &["time"],
        alone: "pvq",
        valued: "f",
        long: &["portability", "verbose", "quiet", "format="],
        skip: 0,
    },
    Wrapper {
        names: &["nice"],
        alone: "0123456789",
        valued: "n",
        long: &["adjustment="],
        skip: 0,
    },
    Wrapper {
        names: &["ionice"],
        alone: "t",
        valued: "cn",
        long: &["ignore", "class=", "classdata="],
        skip: 0,
    },
    Wrapper {
        names: &["stdbuf"],
        alone: "",
        valued: "ioe",
        long: &["input=", "output=", "error="],
        skip: 0,
    },
    Wrapper {
        names: &["setsid"],
        alone: "cfw",
        valued: "",
        long: &["ctty", "fork", "wait"],
        skip: 0,
    },
    Wrapper {
        names: &["timeout"],
        alone: "vfp",
        valued: "sk",
        long: &[
            "preserve-status",
            "foreground",
            "verbose",
            "signal=",
            "kill-after=",
        ],
        skip: 1,
    },
    Wrapper {
        names: &["env"],
        alone: "i0v",
        valued: "uCSa",
        long: &[
            "ignore-environment",
            "null",
            "debug",
            "unset=",
            "chdir=",
            "split-string=",
            "argv0=",
        ],
        skip: 0,
    },
    Wrapper {
        names: &["xargs"],
        alone: "0rtpxoil",
        valued: "InPLdasE",
        long: &[
            "null",
            "no-run-if-empty",
            "verbose",
            "interactive",
            "exit",
            "open-tty",
            "arg-file=",
            "delimiter=",
            "max-lines=",
            "max-args=",
            "replace=",
            "max-procs=",
            "max-chars=",
        ],
        skip: 0,
    },
    Wrapper {
        names: &["flock"],
        alone: "sxeunoF",
        valued: "wE",
        long: &[
            "shared",
            "exclusive",
            "nonblock",
            "close",
            "no-fork",
            "timeout=",
            "wait=",
        ],
        skip: 1,
    },
    Wrapper {
        names: &["systemd-inhibit"],
        alone: "",
        valued: "",
        long: &["what=", "who=", "why=", "mode=", "no-pager"],
        skip: 0,
    },
    Wrapper {
        names: &["systemd-run"],
        alone: "qGdPt",
        valued: "pEu",
        long: &[
            "user",
            "scope",
            "quiet",
            "collect",
            "wait",
            "pipe",
            "pty",
            "same-dir",
            "unit=",
            "slice=",
            "property=",
            "setenv=",
            "description=",
            "nice=",
            "uid=",
            "gid=",
            "working-directory=",
        ],
        skip: 0,
    },
];

/// What is inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inside {
    Words(Vec<Word>),
    /// A line of its own that is read as Bash: `env -S 'rm x'`.
    Text(String),
}

/// One wrapper taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Off {
    /// Its name, without the folder.
    pub by: String,
    pub inside: Inside,
    /// It had options that aren't known here, so where the program begins is
    /// a guess.
    pub strange: bool,
    /// It changes what the program finds around it.
    pub sets: bool,
    /// The folder it starts the program in.
    pub folder: Option<Word>,
}

pub fn name_of(word: &Word) -> &str {
    word.text.rsplit('/').next().unwrap_or(&word.text)
}

/// Take off the outermost wrapper, if there is one.
pub fn off(words: &[Word]) -> Option<Off> {
    let (first, args) = words.split_first()?;
    let by = name_of(first);
    let wrapper = WRAPPERS.iter().find(|w| w.names.contains(&by))?;
    let mut found = Off {
        by: by.to_string(),
        inside: Inside::Words(Vec::new()),
        strange: false,
        sets: false,
        folder: None,
    };
    let word = |text: String| Word {
        expands: text.contains(['$', '*', '?', '[', '{', '`']) || text.starts_with('~'),
        text,
    };
    let (mut at, mut split) = (0, None);
    while let Some(option) = args.get(at) {
        let text = option.text.as_str();
        if !text.starts_with('-') || text == "-" {
            break;
        }
        at += 1;
        if text == "--" {
            break;
        }
        found.strange |= option.expands && text.contains(['$', '`', '{', '*']);
        found.sets |= by == "env";
        if let Some(long) = text.strip_prefix("--") {
            let (name, glued) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (long, None),
            };
            let valued = wrapper
                .long
                .iter()
                .any(|l| l.strip_suffix('=').is_some_and(|l| l == name));
            let alone = wrapper.long.contains(&name);
            found.strange |= !valued && !alone;
            let value = match glued {
                None if valued => {
                    at += 1;
                    args.get(at - 1).map(|w| w.text.clone())
                }
                glued => glued,
            };
            if name == "chdir" || name == "working-directory" {
                found.folder = value.clone().map(word);
            }
            if by == "env" && name == "split-string" {
                split = value;
                break;
            }
            continue;
        }
        let letters = &text[1..];
        for (i, letter) in letters.char_indices() {
            if wrapper.alone.contains(letter) {
                continue;
            }
            if !wrapper.valued.contains(letter) {
                found.strange = true;
                continue;
            }
            let glued = &letters[i + letter.len_utf8()..];
            let value = if glued.is_empty() {
                at += 1;
                args.get(at - 1).map(|w| w.text.clone())
            } else {
                Some(glued.to_string())
            };
            if by == "env" && letter == 'S' {
                split = value;
            } else if by == "sudo" && letter == 'D' || by == "env" && letter == 'C' {
                found.folder = value.map(word);
            }
            break;
        }
        if split.is_some() {
            break;
        }
    }
    let mut rest = args.get(at..).unwrap_or(&[]);
    // `sudo -s` is a shell, with what stands behind it as its line.
    let is_a_shell = |w: &Word| match w.text.strip_prefix("--") {
        Some(long) => ["shell", "login"].contains(&long),
        None => w.text.starts_with('-') && w.text.contains(['s', 'i']),
    };
    if ["sudo", "doas"].contains(&by) && args[..at.min(args.len())].iter().any(is_a_shell) {
        let line: Vec<String> = rest.iter().map(as_written).collect();
        found.inside = Inside::Words(match line.is_empty() {
            true => vec![word("bash".to_string())],
            false => vec![
                word("bash".to_string()),
                word("-c".to_string()),
                word(line.join(" ")),
            ],
        });
        return Some(found);
    }
    if let Some(split) = split {
        let more: Vec<String> = rest.iter().map(as_written).collect();
        found.inside = Inside::Text([split, more.join(" ")].join(" ").trim().to_string());
        return Some(found);
    }
    if ["env", "sudo", "doas"].contains(&by) {
        let set = rest.iter().take_while(|w| w.text.contains('=')).count();
        found.sets |= set > 0;
        rest = &rest[set..];
    }
    rest = rest.get(wrapper.skip..).unwrap_or(&[]);
    // `flock file -c 'rm x'`
    if by == "flock" && rest.first().is_some_and(|w| w.text == "-c") {
        if let Some(line) = rest.get(1) {
            found.inside = Inside::Text(line.text.clone());
            return Some(found);
        }
    }
    found.inside = Inside::Words(match by == "xargs" && comes_as_code(rest) {
        true => vec![word("bash".to_string())],
        false => rest.to_vec(),
    });
    Some(found)
}

/// `xargs -I{} sh -c '{}'`: what comes in isn't a name for a command to work
/// on, it is the command.
fn comes_as_code(words: &[Word]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    let name = name_of(first);
    if first.text.contains("{}") {
        return true;
    }
    if name != "eval" && !SHELLS.contains(&name) {
        return false;
    }
    match for_a_shell(name, args) {
        ForShell::Lines(lines) => lines.iter().any(|line| {
            let begins = |part: &str| part.trim_start().trim_start_matches('"').starts_with("{}");
            line.text.split([';', '|', '&', '\n', '(', '`']).any(begins)
        }),
        // "-c" at the end: the line is what comes in.
        _ => args
            .last()
            .is_some_and(|w| w.text.starts_with('-') && w.text.ends_with('c')),
    }
}

/// A word as it could stand in a line again: quoted, unless Bash has to fill
/// something in.
pub fn as_written(word: &Word) -> String {
    match word.expands {
        true => word.text.clone(),
        false => super::plan::quote(&word.text),
    }
}

/// What a shell is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForShell<'a> {
    /// `bash -lc 'rm x'`: the lines that it runs.
    Lines(Vec<&'a Word>),
    /// What comes in is what it runs.
    WhatComesIn,
    /// A script, whose name is all that stands here.
    File(&'a Word),
    /// With an option that isn't known here, any of these may be the line.
    OneOf(Vec<&'a Word>),
}

/// Options that a shell knows by one letter: those that stand alone, and those
/// that take the next word.
fn letters_of(shell: &str) -> (&'static str, &'static str) {
    match shell {
        "bash" | "rbash" => ("abcefhiklmnprstuvxBCDEHPT", "oO"),
        "zsh" => (
            "abcdefghiklmnprstuvwxyCDEFGHIJKLNOPQRSTUVWXYZ0123456789",
            "o",
        ),
        "fish" => ("hilNnPv", "cCdDfop"),
        // The plain ones: dash, ash, ksh.
        _ => ("abcefhiklmnprstuvxCDEG", "oA"),
    }
}

/// `bash -c -o pipefail 'rm x'`: which of these words is the line.
pub fn for_a_shell<'a>(shell: &str, args: &'a [Word]) -> ForShell<'a> {
    // Before the short ones, and only these take a word along.
    const WITH_A_FILE: &[&str] = &["--rcfile", "--init-file"];
    const LONG: &[&str] = &[
        "--login",
        "--noprofile",
        "--norc",
        "--noediting",
        "--posix",
        "--restricted",
        "--verbose",
        "--debugger",
        "--dump-strings",
        "--interactive",
        "--no-config",
        "--private",
    ];
    let (alone, valued) = letters_of(shell);
    let mut lines = Vec::new();
    let (mut told, mut comes_in) = (false, false);
    let mut at = 0;
    while let Some(word) = args.get(at) {
        let text = word.text.as_str();
        if text == "--" || text == "-" {
            at += 1;
            break;
        }
        if word.expands && text.contains(['$', '`']) && text.starts_with('-') {
            return ForShell::OneOf(args.iter().collect());
        }
        if WITH_A_FILE.contains(&text) {
            at += 2;
            continue;
        }
        if text.starts_with("--") {
            let known = LONG.contains(&text);
            let line = ["--command", "--init-command"].contains(&text);
            match (shell, known) {
                ("fish", _) if line => {
                    lines.extend(args.get(at + 1));
                    told |= text == "--command";
                    at += 2;
                    continue;
                }
                (_, true) => {
                    at += 1;
                    continue;
                }
                _ => return ForShell::OneOf(args.iter().collect()),
            }
        }
        let Some(letters) = text.strip_prefix(['-', '+']).filter(|l| !l.is_empty()) else {
            break;
        };
        at += 1;
        for (i, letter) in letters.char_indices() {
            if shell == "fish" && "cC".contains(letter) {
                told |= letter == 'c';
                // `-c'rm x'` in one word is that line as well.
                if letters.len() > i + 1 {
                    return ForShell::OneOf(args.iter().collect());
                }
                lines.extend(args.get(at));
                at += 1;
                break;
            }
            match letter {
                _ if valued.contains(letter) => at += 1,
                'c' => told = true,
                's' => comes_in = true,
                _ if alone.contains(letter) => {}
                _ => return ForShell::OneOf(args.iter().collect()),
            }
        }
    }
    let next = args.get(at);
    if shell == "fish" {
        return match (told, next) {
            (true, _) => ForShell::Lines(lines),
            (false, Some(file)) => ForShell::File(file),
            (false, None) => ForShell::WhatComesIn,
        };
    }
    match (told, next) {
        (true, Some(line)) => ForShell::Lines(vec![line]),
        (false, Some(file)) if !comes_in => ForShell::File(file),
        _ => ForShell::WhatComesIn,
    }
}

/// What else runs when a command runs. Everyone who judges a command goes by
/// this one reading: the rating, the floor and the copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Starts {
    /// Programs with their words: `find . -exec rm {} ;`
    pub programs: Vec<Vec<Word>>,
    /// They run in the folder of what was found, and not here.
    pub elsewhere: bool,
    /// Lines that are read as Bash.
    pub lines: Vec<Word>,
    /// Code in another language.
    pub code: Vec<String>,
    /// What all of that code does, where it could be followed to the end.
    pub known: Option<Does>,
    /// Scripts by their names, for whoever knows the folder: [`script_at`].
    pub files: Vec<Word>,
    /// It runs what something else hands over: `source <(x)`.
    pub handed_over: bool,
    /// There is more to it, and that can't be read here.
    pub unread: bool,
}

/// What stands in a script for Bash. `None` when it isn't one, or when it is
/// too long to go through.
pub fn script_at(path: &Path) -> Option<String> {
    const MOST: u64 = 256 * 1024;
    let about = std::fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > MOST {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    match text.lines().next().and_then(|line| line.strip_prefix("#!")) {
        // `#!/usr/bin/env -S bash -e`
        Some(by) => by
            .split([' ', '/'])
            .any(|w| SHELLS.contains(&w))
            .then_some(text),
        None => Some(text),
    }
}

/// `bash /dev/stdin`: a name for what comes in.
fn is_handed_over(word: &Word) -> bool {
    let text = word.text.as_str();
    text == "/dev/stdin" || text.starts_with("/dev/fd/") || text.starts_with("/proc/self/fd/")
}

/// `None` for a command that starts nothing but itself. What stands in front,
/// like `sudo`, has to be off already.
pub fn starts(words: &[Word], fed: &[Fed]) -> Option<Starts> {
    let (first, args) = words.split_first()?;
    let name = name_of(first);
    let mut found = Starts::default();
    let plain = |text: String, expands: bool| Word { text, expands };
    let joined = |words: &[Word]| {
        let text: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        plain(text.join(" "), words.iter().any(|w| w.expands))
    };
    let comes_in = |found: &mut Starts| {
        let texts = fed.iter().map(|one| plain(one.text.clone(), false));
        found.lines.extend(texts);
        found.unread |=
            fed.is_empty() || fed.iter().any(|one| one.expands && one.text.contains('$'));
    };
    let file = |found: &mut Starts, file: &Word| match (is_handed_over(file), fed.is_empty()) {
        (true, true) => found.handed_over = true,
        (true, false) => {
            let texts = fed.iter().map(|one| plain(one.text.clone(), false));
            found.lines.extend(texts);
        }
        (false, _) => found.files.push(file.clone()),
    };
    match name {
        "source" | "." => file(&mut found, args.iter().find(|w| w.text != "--")?),
        "eval" => {
            let line = joined(args);
            let made = ["$(", "`"].iter().any(|sign| line.text.contains(sign));
            found.handed_over |= line.expands && (made || line.text.starts_with('$'));
            found.lines.push(line);
        }
        // Later, or on a signal, and still by this line.
        "trap" => found.lines.extend(
            args.iter()
                .find(|w| !w.text.starts_with('-') && !w.text.is_empty())
                .cloned(),
        ),
        shell if SHELLS.contains(&shell) => {
            match for_a_shell(shell, args) {
                ForShell::Lines(lines) => {
                    // What stands behind the line is "$0", "$1" and so on in it.
                    let last = lines.last().copied();
                    let at = args
                        .iter()
                        .position(|w| last.is_some_and(|l| std::ptr::eq(l, w)));
                    let given = at.map_or(&[][..], |at| &args[at + 1..]);
                    let with = |line: &Word| plain(with_given(&line.text, given), line.expands);
                    found.lines.extend(lines.into_iter().map(with));
                }
                ForShell::WhatComesIn => comes_in(&mut found),
                ForShell::File(script) => file(&mut found, script),
                ForShell::OneOf(words) => {
                    found.lines.extend(words.into_iter().cloned());
                    found.unread = true;
                }
            }
            // Its own switch for what a script would switch on in a line.
            if args.iter().any(|w| w.text == "expand_aliases") {
                for line in &mut found.lines {
                    line.text.insert_str(0, "shopt -s expand_aliases\n");
                }
            }
        }
        // Nothing but a shell of someone else.
        "su" if !fed.is_empty()
            && !args
                .iter()
                .any(|w| w.text.starts_with("-c") || w.text.starts_with("--command")) =>
        {
            comes_in(&mut found)
        }
        // What goes away there, nobody here can keep.
        "ssh" if fed.iter().any(|one| takes_something(&one.text)) => found.handed_over = true,
        "find" => {
            for (at, word) in args.iter().enumerate() {
                let how = word.text.as_str();
                if !["-exec", "-execdir", "-ok", "-okdir"].contains(&how) {
                    continue;
                }
                found.elsewhere |= how.ends_with("dir");
                // A "+" ends it only right after the names.
                let rest = &args[at + 1..];
                let ends = |at: usize| match rest[at].text.as_str() {
                    ";" => true,
                    "+" => at > 0 && rest[at - 1].text == "{}",
                    _ => false,
                };
                let end = (0..rest.len()).find(|at| ends(*at)).unwrap_or(rest.len());
                found.programs.push(rest[..end].to_vec());
            }
            if found.programs.is_empty() {
                return None;
            }
        }
        // `watch -n 5 'rm x'`, `script -c 'rm x' log`, `su -c 'rm x'`
        "watch" => {
            let from = args
                .iter()
                .position(|w| !w.text.starts_with('-') && !is_a_number(&w.text));
            found.lines.push(joined(args.get(from?..)?));
        }
        "script" | "su" | "runuser" => {
            let at = args.iter().position(|w| {
                w.text == "--command"
                    || w.text.starts_with('-') && !w.text.starts_with("--") && w.text.ends_with('c')
            })?;
            found.lines.extend(args.get(at + 1).cloned());
        }
        // A window with a terminal, and what runs in it.
        _ if name.contains("terminal")
            || ["xterm", "konsole", "kitty", "ptyxis", "kgx", "alacritty"].contains(&name) =>
        {
            let at = args
                .iter()
                .position(|w| ["--", "-e", "-x", "--execute"].contains(&w.text.as_str()))?;
            let rest = &args[at + 1..];
            match rest {
                [line] => found.lines.push(line.clone()),
                rest => found.programs.push(rest.to_vec()),
            }
        }
        // What to make comes in, and each line of it with a tab runs.
        "make" | "gmake"
            if args.iter().any(|w| {
                ["-f-", "-", "/dev/stdin", "--file=-", "--makefile=-"].contains(&w.text.as_str())
            }) =>
        {
            let lines = fed.iter().flat_map(|one| one.text.lines());
            let recipes = lines.filter_map(|line| {
                line.strip_prefix('\t')
                    .or_else(|| line.split_once(';').map(|(_, rest)| rest))
            });
            found.lines.extend(recipes.map(|line| {
                plain(
                    line.trim_start_matches(['@', '-', '+', ' ']).to_string(),
                    false,
                )
            }));
            found.unread = true;
        }
        _ if speaks_another(name) => {
            let says = |w: &&Word| {
                w.text.starts_with('-')
                    && !w.text.starts_with("--")
                    && w.text.ends_with(['c', 'e', 'E', 'r', 'p'])
                    || w.text == "--eval"
            };
            let at = args.iter().position(|w| says(&w));
            // `python3 <(x)` and `python3 < x`: the program comes from
            // somewhere else.
            let written = args.iter().find(|w| !w.text.starts_with('-'));
            let bare = || args.iter().all(|w| w.text == "-" || w.text == "-u");
            if fed.is_empty() && at.is_none() && written.map_or_else(bare, is_handed_over) {
                found.handed_over = true;
                return Some(found);
            }
            match at.and_then(|at| args.get(at + 1)) {
                Some(code) => {
                    found.handed_over |= code.expands && is_made_elsewhere(&code.text);
                    found.code.push(code.text.clone());
                }
                None if fed.is_empty() => return None,
                None => found.code.extend(fed.iter().map(|one| one.text.clone())),
            }
            found.known = what_python_does(name, args, fed);
        }
        // `awk -f - <<END`: the program comes in, and not the text for it.
        "awk" | "gawk" | "mawk" | "nawk" => {
            let at = args
                .iter()
                .position(|w| ["-f", "--file"].contains(&w.text.as_str()))?;
            let from = args.get(at + 1)?;
            if from.text != "-" && !is_handed_over(from) {
                return None;
            }
            found.handed_over = fed.is_empty();
            found.code.extend(fed.iter().map(|one| one.text.clone()));
        }
        _ if runs_lines_too(name) => {
            let lines = lines_among(name, args, fed);
            if lines.is_empty() {
                return None;
            }
            found.lines.extend(lines.into_iter().map(|line| {
                let expands = line.contains(['$', '`']);
                plain(line, expands)
            }));
        }
        // `./tidy.sh`
        _ if first.text.contains('/')
            && !first.expands
            && !super::safety::in_system_bin(&first.text) =>
        {
            found.files.push(first.clone())
        }
        _ => return None,
    }
    found.handed_over |= found
        .lines
        .iter()
        .any(|line| line.expands && is_made_elsewhere(&line.text));
    Some(found)
}

/// `python3 -c 'print(1)'`, and the same with the program typed into it. `None`
/// when anything else runs besides that, or when Bash changes it before.
fn what_python_does(name: &str, args: &[Word], fed: &[Fed]) -> Option<Does> {
    // "u", "I" and the like only say how, and "i" would go on afterwards.
    const PLAIN: &str = "uIEsSBbqOP";
    const WARNINGS: &[&str] = &["ignore", "default", "always", "error"];
    if !["python", "pypy"].iter().any(|one| name.starts_with(one)) || name.contains("python2") {
        return None;
    }
    let mut args = args.iter();
    while let Some(word) = args.next().filter(|w| w.text != "-") {
        let letters = word.text.strip_prefix('-').filter(|_| !word.expands)?;
        if letters == "W" {
            args.next()
                .filter(|w| WARNINGS.contains(&w.text.as_str()))?;
            continue;
        }
        let code = letters.strip_suffix('c');
        if !code.unwrap_or(letters).chars().all(|c| PLAIN.contains(c)) {
            return None;
        }
        if code.is_some() {
            let code = args.next()?;
            return only_reads::follow(&as_python_gets_it(&code.text, code.expands, true)?);
        }
    }
    let mut all = Does::default();
    for one in fed {
        all.and(only_reads::follow(&as_python_gets_it(
            &one.text,
            one.expands,
            false,
        )?)?);
    }
    (!fed.is_empty()).then_some(all)
}

/// The home folder is the one thing that Bash may fill in there. Anything else
/// could bring a program of its own along.
fn as_python_gets_it(code: &str, expands: bool, one_word: bool) -> Option<String> {
    if !expands {
        return Some(code.to_string());
    }
    let code = code.replace("${HOME}", "~");
    let is_name = |rest: &str| rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let mut parts = code.split("$HOME");
    parts.next();
    if parts.any(is_name) {
        return None;
    }
    let code = code.replace("$HOME", "~");
    // `{a,b}` outside of quotes looks the same here as it does inside.
    let changes = code.contains('`') || one_word && code.contains('{');
    let fills_in = |(at, _): (usize, &str)| {
        let next = code[at + 1..].chars().next();
        next.is_some_and(|c| c.is_alphanumeric() || "_@*#?!$-({".contains(c))
    };
    let taken_away = ["\\\\", "\\$", "\\`", "\\\n"];
    let quotes = !one_word && taken_away.iter().any(|two| code.contains(two));
    (!changes && !quotes && !code.match_indices('$').any(fills_in)).then_some(code)
}

/// Options whose value is a line for a shell. With a "=" at the end the line
/// stands right behind it, and else it is the next word.
const LINE_OPTIONS: &[(&str, &[&str])] = &[
    (
        "tar",
        &[
            "--checkpoint-action=exec=",
            "--to-command=",
            "--use-compress-program=",
            "--rmt-command=",
            "--info-script=",
            "--new-volume-script=",
            "-I",
            "-F",
        ],
    ),
    ("rsync", &["-e", "--rsh=", "--rsh", "--rsync-path="]),
    (
        "ssh",
        &["ProxyCommand=", "LocalCommand=", "KnownHostsCommand="],
    ),
    ("scp", &["ProxyCommand=", "LocalCommand="]),
    ("sftp", &["ProxyCommand=", "LocalCommand="]),
    ("split", &["--filter="]),
    ("man", &["-P", "--pager="]),
    ("zip", &["-TT"]),
];

/// Programs with a way out to a shell, and how a line of theirs begins then.
const WAYS_OUT: &[(&str, &[&str])] = &[
    ("sqlite3", &[".shell ", ".system "]),
    ("psql", &["\\! "]),
    ("mysql", &["\\! ", "system "]),
    ("gdb", &["shell ", "!"]),
    ("ed", &["!"]),
    ("ex", &["!", "silent !", "silent! !", "r !"]),
    ("vi", &["!", "silent !", "silent! !", "r !"]),
    ("vim", &["!", "silent !", "silent! !", "r !"]),
    ("nvim", &["!", "silent !", "silent! !", "r !"]),
    ("less", &["!"]),
    ("ftp", &["!"]),
];

/// Settings of git that hold a command.
const RUNS_IN_GIT: &[&str] = &[
    "pager",
    "editor",
    "sshcommand",
    "fsmonitor",
    "askpass",
    "command",
    "helper",
    "textconv",
];

fn runs_lines_too(name: &str) -> bool {
    name == "git"
        || LINE_OPTIONS
            .iter()
            .chain(WAYS_OUT)
            .any(|(program, _)| *program == name)
}

fn lines_among(name: &str, args: &[Word], fed: &[Fed]) -> Vec<String> {
    let mut lines = Vec::new();
    let texts: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    for (_, options) in LINE_OPTIONS.iter().filter(|(program, _)| *program == name) {
        for (at, text) in texts.iter().enumerate() {
            for option in *options {
                match option.ends_with('=') {
                    true => lines.extend(text.split_once(option).map(|(_, line)| line.to_string())),
                    false if text == option => {
                        lines.extend(texts.get(at + 1).map(|w| w.to_string()))
                    }
                    false => {}
                }
            }
        }
    }
    for (_, begins) in WAYS_OUT.iter().filter(|(program, _)| *program == name) {
        let typed = fed.iter().flat_map(|one| one.text.lines());
        let given = texts.iter().map(|text| text.trim_start_matches(['+', ':']));
        for line in typed.map(|line| line.trim_start_matches(':')).chain(given) {
            let out = begins
                .iter()
                .find_map(|begin| line.trim_start().strip_prefix(begin));
            lines.extend(out.map(str::to_string));
        }
    }
    if name == "git" {
        let set = texts.windows(2).filter(|two| two[0] == "-c");
        for (key, value) in set.filter_map(|two| two[1].split_once('=')) {
            let runs = RUNS_IN_GIT
                .iter()
                .any(|one| key.to_lowercase().ends_with(one));
            match value.strip_prefix('!') {
                Some(line) => lines.push(line.to_string()),
                None if runs => lines.push(value.to_string()),
                None => {}
            }
        }
    }
    lines
}

/// Whether a line for a shell begins one of its commands with text that comes
/// out of another one: `bash -c "$(curl x)"`.
fn is_made_elsewhere(line: &str) -> bool {
    let name = line.trim().strip_prefix('$').unwrap_or_default();
    let name = name.trim_start_matches('{').trim_end_matches('}');
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return true;
    }
    line.split([';', '|', '&', '\n']).any(|part| {
        ["$(...)", "`...`", "$@", "$*"]
            .iter()
            .any(|sign| part.trim_start().trim_start_matches('"').starts_with(sign))
    })
}

/// `rm "$1"`, once it is known what `$1` is.
fn with_given(line: &str, given: &[Word]) -> String {
    if given.is_empty() || !line.contains('$') {
        return line.to_string();
    }
    let as_text = as_written;
    let mut line = line.to_string();
    let all: Vec<String> = given.iter().skip(1).map(as_text).collect();
    for name in ["\"$@\"", "\"$*\"", "$@", "$*"] {
        line = line.replace(name, &all.join(" "));
    }
    for (at, word) in given.iter().enumerate().take(10) {
        let value = as_text(word);
        for name in [
            format!("\"${at}\""),
            format!("\"${{{at}}}\""),
            format!("${{{at}}}"),
            format!("${at}"),
        ] {
            line = line.replace(&name, &value);
        }
    }
    line
}

fn is_a_number(text: &str) -> bool {
    text.parse::<f64>().is_ok()
}

/// `python3.13`, `perl`, `node`.
pub fn speaks_another(name: &str) -> bool {
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    [
        "python", "pypy", "perl", "ruby", "node", "nodejs", "php", "lua", "tclsh", "wish",
        "expect", "Rscript", "julia", "guile", "deno", "bun", "swift", "octave", "pwsh",
    ]
    .contains(&name)
}

/// Whether code in another language has something in it that takes files away
/// or empties them, or that hands a line to a shell where that could be.
pub fn may_take_away(code: &str) -> bool {
    const SIGNS: &[&str] = &[
        "rmtree",
        "os.remove",
        "file delete",
        "file.remove",
        "delete-file",
        "Remove-Item",
        "unlink",
        "rmdir",
        "removedirs",
        "import remove",
        "fs.rm",
        "rmSync",
        "rm_r",
        "rm_f",
        "FileUtils.rm",
        "rimraf",
        "remove_tree",
        "File.delete",
        "truncate",
        "send2trash",
        "remove_entry",
        "shred",
    ];
    let sign = SIGNS.iter().any(|sign| code.contains(sign));
    let hands_on = [
        "system",
        "subprocess",
        "popen",
        "exec",
        "spawn",
        "`",
        "qx",
        "%x",
    ]
    .iter()
    .any(|way| code.contains(way));
    // Written anew and then put in the place of the old one.
    let in_its_place = may_move(code) && writes_anew(code);
    sign || in_its_place
        || hands_on
            && code
                .split(|c: char| !c.is_alphanumeric() && c != '-')
                .any(|w| TAKE_AWAY.contains(&w))
}

/// Whether it gives files a new name or place, as `mv` does.
pub fn may_move(code: &str) -> bool {
    ["os.replace", "rename", "shutil.move", "import move", "import replace"]
        .iter()
        .any(|sign| code.contains(sign))
        // `Path(a).replace(b)`: a text needs two for it.
        || only_reads::follow(code).is_some_and(|does| does.moves)
}

fn writes_anew(code: &str) -> bool {
    let how = ["w", "wb", "wt", "w+", "wb+", "w+b"];
    let opened = how
        .iter()
        .any(|how| code.contains(&format!("'{how}'")) || code.contains(&format!("\"{how}\"")));
    opened
        || [
            "write_text",
            "write_bytes",
            "writeFile",
            "createWriteStream",
            "File.write",
        ]
        .iter()
        .any(|sign| code.contains(sign))
}

fn takes_something(line: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|w| TAKE_AWAY.contains(&w))
}

/// The file with a program in another language that this starts.
pub fn code_file(words: &[Word]) -> Option<&Word> {
    let (first, args) = words.split_first()?;
    if !speaks_another(name_of(first)) {
        return first.text.contains('/').then_some(first);
    }
    args.iter()
        .take_while(|w| !["-c", "-e", "-m", "-r"].contains(&w.text.as_str()))
        .find(|w| !w.text.starts_with('-'))
}

/// Whether a program in another language takes whole folders away. One that
/// lets go of a file of its own does what programs do.
pub fn takes_folders_away(code: &str) -> bool {
    const SIGNS: &[&str] = &[
        "rmtree",
        "removedirs",
        "remove_tree",
        "rm_rf",
        "rm_r(",
        "rimraf",
        "rm -r",
        "rm -f -r",
        "rm -fr",
        "\"rm\", \"-r",
        "'rm', '-r",
        "\"rm\",\"-r",
        "'rm','-r",
    ];
    let deep = code.contains("recursive")
        && ["rmSync", "fs.rm", "rmdir"]
            .iter()
            .any(|w| code.contains(w));
    deep || SIGNS.iter().any(|sign| code.contains(sign))
}

/// Words that take something away in Bash, for a text that can't be read as
/// Bash.
pub const TAKE_AWAY: &[&str] = &[
    "rm", "rmdir", "unlink", "shred", "dd", "truncate", "-delete", "mkfs", "wipefs", "mv",
];

pub const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish", "ash", "rbash"];

/// All commands that something starts in the end, each as its own words. Lines
/// inside of lines are read as well. `None` when one of them can't be read.
pub fn all_inside(words: &[Word]) -> Option<Vec<Vec<Word>>> {
    inside(words, 0)
}

fn inside(words: &[Word], depth: usize) -> Option<Vec<Vec<Word>>> {
    if depth > 6 {
        return None;
    }
    let read = |line: &str| {
        let script = super::lexer::parse(line).ok()?;
        let mut all = Vec::new();
        for command in &script.commands {
            all.extend(inside(&command.words, depth + 1)?);
        }
        Some(all)
    };
    if let Some(off) = off(words) {
        return match off.inside {
            Inside::Words(words) => inside(&words, depth + 1),
            Inside::Text(line) => read(&line),
        };
    }
    let Some(first) = words.first() else {
        return Some(Vec::new());
    };
    if !SHELLS.contains(&name_of(first)) && name_of(first) != "eval" {
        return Some(vec![words.to_vec()]);
    }
    let started = starts(words, &[])?;
    if started.lines.is_empty() {
        return Some(vec![words.to_vec()]);
    }
    let mut all = Vec::new();
    for line in &started.lines {
        all.extend(read(&line.text)?);
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::super::lexer::parse;
    use super::*;

    fn left(line: &str) -> String {
        let script = parse(line).unwrap();
        let all = all_inside(&script.commands[0].words).unwrap();
        let one = |words: &Vec<Word>| {
            let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            words.join(" ")
        };
        all.iter().map(one).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn what_is_in_front_comes_off() {
        for (line, inner) in [
            ("sudo rm x", "rm x"),
            ("sudo -u root -D / -- rm x", "rm x"),
            ("sudo --user=root A=1 rm x", "rm x"),
            ("nice -n 5 ionice -c2 rm x", "rm x"),
            ("env -u A -i B=2 mv a b", "mv a b"),
            ("env -S 'rm -r' x", "rm -r x"),
            ("timeout -k 5 9 rm x", "rm x"),
            ("timeout --signal=KILL 9 rm x", "rm x"),
            ("bash -lc 'cd a; rm x'", "cd a | rm x"),
            ("eval rm x", "rm x"),
            ("flock /tmp/l -c 'rm x'", "rm x"),
            ("xargs -0 -I{} mv {} b", "mv {} b"),
            ("ls -l", "ls -l"),
        ] {
            assert_eq!(left(line), inner, "{line}");
        }
    }

    #[test]
    fn an_option_nobody_knows_is_strange() {
        for (line, strange) in [
            ("nice -n 5 ls", false),
            ("time -o x ls", true),
            ("time --output=x ls", true),
            ("sudo --unheard ls", true),
        ] {
            let script = parse(line).unwrap();
            assert_eq!(
                off(&script.commands[0].words).unwrap().strange,
                strange,
                "{line}"
            );
        }
    }

    fn line(text: &str) -> Option<String> {
        let script = parse(text).unwrap();
        let one = &script.commands[0];
        let found = starts(&one.words, &one.fed)?;
        let programs = found.programs.iter().map(|words| {
            let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            words.join(" ")
        });
        let lines = found.lines.iter().map(|w| w.text.clone());
        let mut all: Vec<String> = programs.chain(lines).chain(found.code.clone()).collect();
        all.extend(found.unread.then(|| "?".to_string()));
        Some(all.join(" | "))
    }

    #[test]
    fn what_a_shell_runs_is_found_behind_any_option() {
        for (text, runs) in [
            ("bash -c 'rm x'", "rm x"),
            ("bash -c -o pipefail 'rm x'", "rm x"),
            ("bash -co pipefail 'rm x' name", "rm x"),
            ("bash -o pipefail -O extglob -ec 'rm x'", "rm x"),
            ("bash -c +O extglob -- 'rm x'", "rm x"),
            ("bash --norc --rcfile a -c 'rm x'", "rm x"),
            ("zsh -fc 'rm x'", "rm x"),
            ("dash -c -e 'rm x'", "rm x"),
            ("fish -C 'cd a' -c 'rm x'", "cd a | rm x"),
            (
                "bash -O expand_aliases -c 'ls'",
                "shopt -s expand_aliases\nls",
            ),
            ("bash --unheard -c 'rm x'", "--unheard | -c | rm x | ?"),
            ("bash -c 'rm \"$1\" $0' a b", "rm b a"),
            ("bash -c 'rm \"$@\"' _ a \"b c\"", "rm a 'b c'"),
            ("bash go.sh", ""),
            ("bash", "?"),
            ("bash -s a <<< 'rm x'", "rm x"),
            ("bash <<'E'\nrm x\nE", "rm x\n"),
            ("eval rm x", "rm x"),
            ("trap 'rm x' EXIT", "rm x"),
            ("find a -exec rm {} + -o -ok mv b c \\;", "rm {} | mv b c"),
            ("python3 - <<'E'\nprint(1)\nE", "print(1)\n"),
            ("perl -e 'unlink 1'", "unlink 1"),
            ("gnome-terminal -- bash -c 'rm x'", "bash -c rm x"),
            ("su sam -c 'rm x'", "rm x"),
        ] {
            assert_eq!(line(text).as_deref(), Some(runs), "{text}");
        }
        for text in ["ls -c", "find a -name b", "python3 a.py", "echo bash -c x"] {
            assert_eq!(line(text), None, "{text}");
        }
    }

    #[test]
    fn code_that_takes_files_away_shows_it() {
        for code in [
            "import shutil\nshutil.rmtree('/a')",
            "from pathlib import Path\nPath('a').unlink()",
            "import os; os.remove('a')",
            "import os; os.system('rm -r a')",
            "require('fs').rmSync('a')",
            "unlink glob 'a*'",
            "FileUtils.rm_rf 'a'",
        ] {
            assert!(may_take_away(code), "{code}");
        }
        for code in [
            "import os\nos.rename('a', 'b')\nos.remove('c')",
            "import os\nopen('a.new', 'w').write('x')\nos.replace('a.new', 'a')",
            "import os\nos.rename('a', 'b')\nos.system('rm c')",
        ] {
            assert!(may_take_away(code), "{code}");
        }
        for code in [
            "import os\nos.rename('a', 'b')",
            "from pathlib import Path\nPath('a').replace('b')",
            "import shutil\nshutil.move('a', 'b')",
            "rename 'a', 'b' or die",
        ] {
            assert!(may_move(code) && !may_take_away(code), "{code}");
        }
        for code in [
            "print(1)",
            "print('a-b'.replace('-', ' '))",
            "import json, sys; print(json.load(sys.stdin)['name'])",
            "for i in range(3): print(i)",
            "import subprocess; subprocess.run(['ls'])",
        ] {
            assert!(!may_take_away(code) && !may_move(code), "{code}");
        }
    }

    #[test]
    fn python_is_followed_where_nothing_else_runs() {
        let known = |text: &str| {
            let script = parse(text).unwrap();
            let one = &script.commands[0];
            starts(&one.words, &one.fed).is_some_and(|s| s.known.is_some())
        };
        for text in [
            "python3 -c 'print(1)'",
            "python3 -Ic 'print(1)' a b",
            "python3 -W ignore -u -c 'print(1)'",
            "python3.13 - a.csv <<'E'\nimport sys\nprint(open(sys.argv[1]).read())\nE",
            "python3 2>/dev/null <<E\nprint(open('$HOME/a.txt').read())\nE",
            "python3 -c \"print(open('$HOME/a.txt').read())\"",
            "python3 -c 'import re; print(re.findall(\"a$\", \"$x\"))'",
        ] {
            assert!(known(text), "{text}");
        }
        for text in [
            "python3 -c \"$X\"",
            "python3 -c \"print('$X')\"",
            "python3 -c \"print($HOMES)\"",
            "python3 -c \"$(cat a.py)\"",
            "python3 $X -c 'print(1)'",
            "python3 -i -c 'print(1)'",
            "python3 -X importtime -c 'print(1)'",
            "python3 -m some_tool -c 'print(1)'",
            "python3 a.py -c 'print(1)'",
            "python3 a.py <<'E'\nprint(1)\nE",
            "python3 - <<E\nprint('$X')\nE",
            "python3 - <<E\nprint('\\\\')\nE",
            "perl -e 'print(1)'",
            "node -e 'print(1)'",
        ] {
            assert!(!known(text), "{text}");
        }
    }
}
