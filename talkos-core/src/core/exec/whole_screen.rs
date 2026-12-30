// ============================================================================
// File: talkos-core/src/core/exec/whole_screen.rs
// Module: Whole Screen Programs
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds out which commands draw on a whole terminal, like `htop` and `nano`,
// and builds the lines that open a real terminal for them.
//
//   - Why: the box for answers shows text and can not be drawn on. Such a
//     program would hang there or fill it with codes.
//   - How: which programs draw is seen from the library for it that they are
//     made with. The few that draw without it, or that go on talking, are
//     named in lists.
//   - Later check: `wanted_one` looks at the output of a program that no
//     rule here knew, so it can get its terminal after all.
// ============================================================================

use super::door::Checked;
use super::lexer::{self, After};
use std::path::PathBuf;

/// `program` is its name without the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeScreen {
    pub program: String,
    /// The same once, as text, for the programs that have that.
    pub once: Option<String>,
}

/// Libraries that are only there to draw on a terminal.
const DRAW: &[&[u8]] = &[b"libncurses", b"libnewt.so", b"libslang.so"];

// Known by name, so they get a terminal even if the file of the program is not
// found or says nothing.
const ALSO: &[&str] = &[
    "top", "htop", "vi", "vim", "nvim", "emacs", "less", "more", "most", "man", "info", "tmux",
    "screen", "byobu", "ssh", "telnet", "ftp", "sftp", "btop", "atop", "iotop", "nvtop", "ranger",
    "mutt", "irssi", "gdb",
];

/// These wait for more to be typed when nothing else was asked of them.
const TALK_WHEN_ALONE: &[&str] = &[
    "bash", "sh", "zsh", "fish", "dash", "python", "python3", "ipython", "node", "irb", "ghci",
    "bc", "psql", "mysql", "mariadb", "sqlite3", "gnuplot", "octave", "R",
];

/// Finds out whether a command needs a whole terminal.
///
/// `find` returns the file of a program by its name. The result is `None` for
/// everything that prints its answer and ends.
pub fn needed(command: &str, find: &dyn Fn(&str) -> Option<PathBuf>) -> Option<WholeScreen> {
    let script = lexer::parse(command).ok()?;
    // Into a pipe or a file, it prints. Among others, only the last one stays.
    let last = script.commands.last()?;
    if !last.redirects.is_empty() || last.background || script.commands.len() > 3 {
        return None;
    }
    let sudo = usize::from(last.name() == Some("sudo"));
    let words: Vec<&str> = last.words.iter().map(|w| w.text.as_str()).collect();
    let path = *words.get(sudo)?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let rest = &words[sudo + 1..];
    // Asked only for its version, help or a plain list, even a program that
    // draws just prints.
    let only_says = rest.iter().any(|w| {
        ["--help", "--version", "-V", "--usage"].contains(w)
            || matches!(name, "top" | "atop") && w.starts_with("-b")
            || name == "man" && ["-k", "-f", "-w", "--where"].contains(w)
    });
    if only_says {
        return None;
    }
    let draws = if TALK_WHEN_ALONE.contains(&name) {
        rest.is_empty() && !last.piped_into && last.fed.is_empty() && last.comes_from.is_none()
    } else if name == "ssh" {
        // "ssh garden uptime" answers and is done.
        rest.iter().filter(|w| !w.starts_with('-')).count() <= 1 && last.fed.is_empty()
    } else {
        ALSO.contains(&name) || find(name).is_some_and(|file| is_made_to_draw(&file))
    };
    draws.then(|| WholeScreen {
        program: name.to_string(),
        once: ["top", "htop", "btop", "atop"]
            .contains(&name)
            .then(|| "top -b -n 1 -w 100 | head -n 15".to_string()),
    })
}

/// Splits `mv a b && nano b` into what comes before the program that draws,
/// and that program alone.
///
/// Returns `None` when it stands alone, or when the parts can not go one by
/// one, for example around a pipe.
pub fn before_the_last(command: &str) -> Option<(String, String)> {
    let script = lexer::parse(command).ok()?;
    let [.., _, last] = script.commands.as_slice() else {
        return None;
    };
    // `starts` counts letters, and Rust cuts text by bytes, so the place has to
    // be looked up first.
    let from = command.char_indices().nth(last.starts)?.0;
    let (before, last_one) = command.split_at(from);
    let before = match last.after {
        After::Success => before.trim_end().strip_suffix("&&")?,
        After::Whatever => before.trim_end().trim_end_matches(';'),
        After::Failure | After::Pipe => return None,
    };
    // Out of brackets or a loop it is no command any more.
    let whole = |part: &str| super::syntax::check(part).is_none();
    let parts = (before.trim().to_string(), last_one.trim().to_string());
    (!parts.0.is_empty() && whole(&parts.0) && whole(&parts.1)).then_some(parts)
}

/// `less notes.txt` only wants to be read, and the box for answers scrolls.
///
/// Returns the same as a `cat` command, or `None` when `less` or `more` got
/// options, a redirect or a second command.
pub fn as_text(command: &str) -> Option<String> {
    let rest = command
        .trim()
        .strip_prefix("less ")
        .or_else(|| command.trim().strip_prefix("more "))?;
    let script = lexer::parse(command).ok()?;
    let [one] = script.commands.as_slice() else {
        return None;
    };
    let plain = one.words[1..]
        .iter()
        .all(|w| !w.text.starts_with(['-', '+']));
    (plain && one.redirects.is_empty()).then(|| format!("cat {}", rest.trim()))
}

/// Looks for the name of the library in the start of the file, where a program
/// says what it needs. `clear` and `tput` have it too, and only print.
///
/// Returns false for a script and for a file that can not be read, because only
/// real programs (ELF files) name their libraries.
fn is_made_to_draw(file: &std::path::Path) -> bool {
    use std::io::Read;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if [
        "clear", "tput", "reset", "tset", "infocmp", "tic", "toe", "setterm", "ul",
    ]
    .contains(&name.as_ref())
        || name.starts_with("bash")
    {
        return false;
    }
    let mut start = Vec::new();
    let read = std::fs::File::open(file).and_then(|f| f.take(256 * 1024).read_to_end(&mut start));
    if read.is_err() || !start.starts_with(b"\x7fELF") {
        return false;
    }
    DRAW.iter()
        .any(|library| start.windows(library.len()).any(|part| part == *library))
}

/// Whether what came out was meant for a terminal, or complains that there is
/// none. For the programs that nobody knew about before.
///
/// `output` is all that the program wrote. The four codes at the top are what a
/// program sends to take over the screen, clear it or change how its keys work.
pub fn wanted_one(output: &str) -> bool {
    let codes = ["\u{1b}[?1049h", "\u{1b}[?47h", "\u{1b}[?1h", "\u{1b}[2J"];
    let low = output.to_lowercase();
    codes.iter().any(|code| output.contains(code))
        || [
            "error opening terminal",
            "not a terminal",
            "not to a terminal",
            "terminal is not fully functional",
            "i need something more specific",
            "failed tty get",
            "must be run from a terminal",
            "unknown terminal type",
        ]
        .iter()
        .any(|says| low.contains(says))
}

/// For the end of a shell's start: a text in `TALKOS_TYPED` stands at the
/// first prompt, to be read and changed. Bash reads the line itself, so only
/// Enter runs it, and Ctrl+C leaves an ordinary prompt.
pub const TYPED_IN: &str = r#"
if [ -n "$TALKOS_TYPED" ] && [ -t 0 ]; then
    __talkos_typed=$TALKOS_TYPED
    unset TALKOS_TYPED
    if IFS= read -r -e -i "$__talkos_typed" -p "${PS1@P}" __talkos_line && [ -n "$__talkos_line" ]; then
        history -s -- "$__talkos_line"
        eval "$__talkos_line"
    fi
    unset __talkos_typed __talkos_line
fi
"#;

/// A line that opens a terminal in this folder with the text at its prompt.
///
/// The text is not run. It waits at the prompt until the user presses Enter.
pub fn typed_in_a_terminal(text: &str, folder: &std::path::Path) -> String {
    use super::plan::quote;
    // `TYPED_IN` runs at the end of the start file. That file is given with
    // `--rcfile`, which replaces the user's own, so theirs is loaded first.
    let start = format!("[ -f ~/.bashrc ] && . ~/.bashrc{TYPED_IN}");
    in_any_terminal(&format!(
        "cd {}; TALKOS_TYPED={} exec bash --rcfile <(printf '%s\\n' {})",
        quote(&folder.to_string_lossy()),
        quote(text),
        quote(&start)
    ))
}

/// A line that opens a terminal and runs the command there. The window stays
/// when it went wrong, so the reason can be read.
///
/// `Checked` is a command that has passed the safety check, so nothing else can
/// be opened this way.
pub fn in_a_terminal(checked: &Checked, folder: &std::path::Path) -> String {
    use super::plan::quote;
    let command = checked.command();
    // The line break before `}` matters: a command may end in a comment, and
    // that would hide the bracket.
    let inside = format!(
        "cd {} && {{ {command}\n}} || {{ echo; read -rsn1 -p 'Press a key to close this.'; }}",
        quote(&folder.to_string_lossy())
    );
    in_any_terminal(&inside)
}

/// Returns a line that runs `inside` in the first terminal program that is
/// installed, or prints an error if there is none.
fn in_any_terminal(inside: &str) -> String {
    use super::plan::quote;
    // The text to run is handed over as "$0", so it needs no second round of
    // quoting. `exec` replaces the loop with the terminal, so only the first
    // one that exists is opened. `${t%% *}` is the name of the program without
    // its options.
    let open =
        "for t in 'xdg-terminal-exec' 'ptyxis --new-window --' 'gnome-terminal --' 'kgx --' \
                'konsole -e' 'xfce4-terminal -x' 'x-terminal-emulator -e'; do \
                command -v ${t%% *} >/dev/null && exec $t bash -c \"$0\"; done; \
                echo 'There is no terminal to open.' >&2; exit 1";
    format!("bash -c {} {}", quote(open), quote(inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Programs that draw are recognized by library, by name and by how they
    /// are called, and the rest are left alone.
    #[test]
    fn knows_what_draws() {
        let dir = tempfile::tempdir().unwrap();
        for (name, inside) in [
            (
                "orchardtop",
                &b"\x7fELF....libncursesw.so.6....libc.so.6"[..],
            ),
            ("counter", b"\x7fELF....libc.so.6"),
        ] {
            std::fs::write(dir.path().join(name), inside).unwrap();
        }
        let find = |name: &str| Some(dir.path().join(name)).filter(|p| p.exists());
        let program = |line: &str| needed(line, &find).map(|n| n.program);
        for (line, name) in [
            ("orchardtop", "orchardtop"),
            ("sudo orchardtop -d 5", "orchardtop"),
            ("top", "top"),
            ("vim notes.txt", "vim"),
            ("cat a.txt | less", "less"),
            ("ssh ana@garden", "ssh"),
            ("python3", "python3"),
            ("cd /tmp && nvim a", "nvim"),
        ] {
            assert_eq!(program(line).as_deref(), Some(name), "{line}");
        }
        for line in [
            "counter",
            "orchardtop --help",
            "orchardtop > list.txt",
            "orchardtop | head",
            "top -b -n1",
            "ssh ana@garden uptime",
            "python3 a.py",
            "echo 1+1 | python3",
            "ls",
        ] {
            assert_eq!(program(line), None, "{line}");
        }
        assert!(needed("top", &find).unwrap().once.is_some());
        assert!(wanted_one("Error opening terminal: dumb."));
        assert!(!wanted_one("total 12\nnotes.txt"));
    }
}

// END OF FILE
