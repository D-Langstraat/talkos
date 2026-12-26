//! What a command really starts.
//!
//! `sudo -u me nice -n 5 env A=1 rm x` is `rm x` with three things in front of
//! it. Whoever judges a command has to see the same one: the rating, the floor
//! under the home folder, and the copies that are kept before a change. So it
//! is worked out in one place, and quotes are gone by the time it gets here.

use super::lexer::Word;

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
    found.inside = Inside::Words(rest.to_vec());
    Some(found)
}

/// A word as it could stand in a line again: quoted, unless Bash has to fill
/// something in.
pub fn as_written(word: &Word) -> String {
    match word.expands {
        true => word.text.clone(),
        false => super::plan::quote(&word.text),
    }
}

/// The line that a shell is told to run: `bash -lc 'rm x'`.
pub fn line_for_a_shell(words: &[Word]) -> Option<&Word> {
    let at = words.iter().position(|w| {
        w.text.starts_with('-') && !w.text.starts_with("--") && w.text.contains('c')
    })?;
    // Options may still come before the line.
    words[at + 1..].iter().find(|w| !w.text.starts_with('-'))
}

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
    let Some((first, args)) = words.split_first() else {
        return Some(Vec::new());
    };
    match name_of(first) {
        "eval" => {
            let line: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
            read(&line.join(" "))
        }
        shell if SHELLS.contains(&shell) => match line_for_a_shell(args) {
            Some(line) => read(&line.text),
            None => Some(vec![words.to_vec()]),
        },
        _ => Some(vec![words.to_vec()]),
    }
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
}
