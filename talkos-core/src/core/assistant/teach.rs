// ============================================================================
// File: talkos-core/src/core/assistant/teach.rs
// Module: What a Command Does (in plain words)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says in plain words what a command does, without a model.
//
//   - How: the description comes from the command itself, taken apart the way
//     Bash would, so it is about this command and not a similar one.
//   - How it fits in: engine.rs shows `describe` and `verdict` when someone
//     asks what a command does. understand.rs asks `describe` whether a text
//     is a command that is known.
//   - Limit: only the programs in KNOWN have a description. With any other
//     program in the command there is none at all, and engine.rs asks a model
//     to explain it instead.
// ============================================================================

use crate::core::exec::lexer;
use crate::core::exec::safety::{self, Risk};
use crate::t;

// ============================================================================
// The Programs and Their Options
// ============================================================================

/// One program: its name, what it does, and its common options with their
/// meaning. The words are put together to "ls lists what is in a folder, with
/// sizes and dates".
type Known = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Every program that can be described.
const KNOWN: &[Known] = &[
    (
        "ls",
        "lists what is in a folder",
        &[
            ("-l", "with sizes and dates"),
            ("-a", "including hidden files"),
            ("-h", "in readable sizes"),
            ("-R", "and everything below it"),
            ("-t", "newest first"),
            ("-r", "in reverse order"),
        ],
    ),
    ("cd", "goes to another folder", &[]),
    ("pwd", "shows which folder you are in", &[]),
    ("cat", "prints a file", &[("-n", "with line numbers")]),
    ("less", "shows a file page by page", &[]),
    (
        "head",
        "shows the first lines",
        &[("-n", "as many as the number says")],
    ),
    (
        "tail",
        "shows the last lines",
        &[
            ("-n", "as many as the number says"),
            ("-f", "and keeps showing new ones"),
        ],
    ),
    (
        "grep",
        "finds lines that contain some text",
        &[
            ("-r", "in every file below a folder"),
            ("-i", "ignoring capitals"),
            ("-n", "with line numbers"),
            ("-v", "showing the lines that don't match"),
            ("-l", "showing only file names"),
            ("-E", "with extended patterns"),
        ],
    ),
    (
        "find",
        "looks for files",
        &[
            ("-name", "with a matching name"),
            ("-iname", "with a matching name, ignoring capitals"),
            ("-type", "of one kind (f is a file, d is a folder)"),
            ("-size", "of a certain size"),
            ("-mtime", "changed some days ago"),
            ("-delete", "and deletes them"),
            ("-exec", "and runs a command on each"),
        ],
    ),
    (
        "cp",
        "copies files",
        &[
            ("-r", "with whole folders"),
            ("-a", "with whole folders, keeping dates and permissions"),
            ("-i", "asking before replacing"),
            ("-v", "saying what it does"),
        ],
    ),
    (
        "mv",
        "moves or renames files",
        &[
            ("-i", "asking before replacing"),
            ("-n", "without replacing anything"),
        ],
    ),
    (
        "rm",
        "deletes files for good, not to the trash",
        &[
            ("-r", "with whole folders"),
            ("-f", "without asking"),
            ("-i", "asking about each"),
        ],
    ),
    (
        "mkdir",
        "makes a folder",
        &[("-p", "and any folders above it that are missing")],
    ),
    ("rmdir", "removes an empty folder", &[]),
    (
        "touch",
        "makes an empty file, or updates a file's date",
        &[],
    ),
    (
        "chmod",
        "changes who may read, change or run a file",
        &[
            ("-R", "for everything below a folder"),
            ("+x", "marking it as a program"),
        ],
    ),
    (
        "chown",
        "changes who owns a file",
        &[("-R", "for everything below a folder")],
    ),
    (
        "ln",
        "makes a link to a file",
        &[("-s", "as a pointer to its path")],
    ),
    (
        "tar",
        "packs or unpacks archives",
        &[
            ("-x", "unpacking"),
            ("-c", "packing"),
            ("-t", "listing what is inside"),
            ("-z", "with gzip"),
            ("-J", "with xz"),
            ("-j", "with bzip2"),
            ("-f", "using the file named next"),
            ("-v", "saying what it does"),
            ("-C", "in another folder"),
        ],
    ),
    (
        "unzip",
        "unpacks a zip file",
        &[("-d", "into another folder"), ("-l", "only listing it")],
    ),
    (
        "zip",
        "packs files into a zip",
        &[("-r", "with whole folders")],
    ),
    (
        "df",
        "shows how full the drives are",
        &[("-h", "in readable sizes")],
    ),
    (
        "du",
        "measures how much room files take",
        &[("-h", "in readable sizes"), ("-s", "as one total")],
    ),
    (
        "free",
        "shows how much memory is in use",
        &[("-h", "in readable sizes")],
    ),
    (
        "ps",
        "lists running programs",
        &[
            ("aux", "of every user, in detail"),
            ("-e", "of every user"),
            ("-f", "in detail"),
        ],
    ),
    ("top", "shows what is using the computer right now", &[]),
    ("htop", "shows what is using the computer right now", &[]),
    (
        "kill",
        "asks a program to stop",
        &[("-9", "forcing it, so it can't save anything")],
    ),
    (
        "pkill",
        "asks programs to stop, by name",
        &[
            ("-9", "forcing them, so they can't save anything"),
            ("-f", "matching the whole command line"),
        ],
    ),
    ("sudo", "runs what follows as administrator", &[]),
    (
        "apt",
        "installs, updates and removes programs",
        &[
            ("install", "installing"),
            ("remove", "uninstalling"),
            ("update", "refreshing the list of what is available"),
            ("upgrade", "updating what is installed"),
            ("search", "searching"),
            ("-y", "without asking"),
        ],
    ),
    (
        "apt-get",
        "installs, updates and removes programs",
        &[
            ("install", "installing"),
            ("remove", "uninstalling"),
            ("update", "refreshing the list of what is available"),
            ("upgrade", "updating what is installed"),
            ("-y", "without asking"),
        ],
    ),
    (
        "snap",
        "manages snap packages",
        &[
            ("install", "installing"),
            ("remove", "uninstalling"),
            ("list", "listing them"),
        ],
    ),
    (
        "systemctl",
        "controls background services",
        &[
            ("status", "showing how one is doing"),
            ("start", "starting one"),
            ("stop", "stopping one"),
            ("restart", "restarting one"),
            ("enable", "making one start by itself"),
            ("disable", "keeping one from starting by itself"),
            ("--user", "of your own account"),
        ],
    ),
    (
        "journalctl",
        "reads the system's log",
        &[
            ("-u", "of one service"),
            ("-f", "and keeps showing new lines"),
            ("-b", "since the computer started"),
            ("-e", "from the end"),
            ("-n", "as many lines as the number says"),
            ("-p", "of one level of trouble"),
        ],
    ),
    (
        "curl",
        "fetches something from the web",
        &[
            ("-O", "saving it under its own name"),
            ("-o", "saving it under the name given"),
            ("-L", "following redirects"),
            ("-s", "quietly"),
            ("-f", "failing when the server reports an error"),
            ("-I", "showing only the headers"),
        ],
    ),
    (
        "wget",
        "downloads a file from the web",
        &[("-O", "saving it under the name given"), ("-q", "quietly")],
    ),
    (
        "ssh",
        "opens a terminal on another computer",
        &[("-p", "on a certain port"), ("-i", "with a certain key")],
    ),
    (
        "scp",
        "copies files to or from another computer",
        &[("-r", "with whole folders")],
    ),
    (
        "rsync",
        "copies only what is different",
        &[
            ("-a", "keeping dates and permissions"),
            ("-v", "saying what it does"),
            ("-z", "compressing on the way"),
            ("--delete", "deleting what is gone from the source"),
        ],
    ),
    (
        "ping",
        "checks whether another computer answers",
        &[("-c", "as many times as the number says")],
    ),
    ("ip", "shows the network settings", &[]),
    (
        "ss",
        "shows network connections",
        &[
            ("-l", "waiting for one"),
            ("-t", "over TCP"),
            ("-n", "with numbers for names"),
            ("-p", "and the program behind each"),
        ],
    ),
    ("echo", "prints some text", &[]),
    (
        "sed",
        "edits text by rules",
        &[
            ("-i", "changing the file itself"),
            ("-n", "printing only what it is told to"),
        ],
    ),
    ("awk", "picks columns or lines out of text", &[]),
    (
        "sort",
        "sorts lines",
        &[
            ("-n", "by number"),
            ("-r", "in reverse"),
            ("-h", "by readable size"),
            ("-u", "dropping repeats"),
        ],
    ),
    ("uniq", "drops repeated lines", &[("-c", "counting them")]),
    (
        "wc",
        "counts lines, words and letters",
        &[("-l", "lines only")],
    ),
    ("xargs", "runs a command on each thing it is given", &[]),
    (
        "tee",
        "saves what passes through to a file",
        &[("-a", "adding to the end")],
    ),
    (
        "diff",
        "shows how two files differ",
        &[("-u", "with the lines around")],
    ),
    (
        "git",
        "keeps the history of a project",
        &[
            ("status", "showing what has changed"),
            ("add", "picking changes to record"),
            ("commit", "recording them"),
            ("push", "sending them to the server"),
            ("pull", "getting others' changes"),
            ("clone", "copying a project here"),
            ("log", "showing the history"),
            ("diff", "showing the changes"),
            ("checkout", "switching to another version"),
            ("branch", "showing or making branches"),
            ("--hard", "throwing away unsaved changes"),
        ],
    ),
    (
        "cargo",
        "builds Rust projects",
        &[
            ("build", "compiling"),
            ("run", "compiling and running"),
            ("test", "running the tests"),
            ("--release", "at full speed"),
        ],
    ),
    (
        "pip",
        "manages Python libraries",
        &[("install", "installing")],
    ),
    (
        "npm",
        "manages JavaScript packages",
        &[
            ("install", "installing"),
            ("run", "running a project's script"),
        ],
    ),
    (
        "python3",
        "runs Python",
        &[
            ("-m", "using one of its modules"),
            ("-c", "on the code given"),
        ],
    ),
    ("bash", "runs a script", &[("-c", "on the text given")]),
    ("sh", "runs a script", &[("-c", "on the text given")]),
    ("nano", "edits a file in the terminal", &[]),
    ("vim", "edits a file in the terminal", &[]),
    ("which", "shows where a program is", &[]),
    ("man", "opens a program's manual", &[]),
    ("history", "lists commands you typed", &[]),
    ("dd", "copies raw data, disks included", &[]),
    (
        "export",
        "sets a variable for the programs you start next",
        &[],
    ),
    (
        "ollama",
        "runs language models on this computer",
        &[
            ("pull", "downloading one"),
            ("run", "talking to one"),
            ("list", "listing them"),
        ],
    ),
];

// ============================================================================
// Public API
// ============================================================================

/// Returns a description of every step of a command, one on each line.
///
/// Returns None when one of the programs isn't in KNOWN, or when the command
/// can't be taken apart.
pub fn describe(command: &str) -> Option<String> {
    let script = lexer::parse(command).ok()?;
    let mut steps = Vec::new();
    for one in &script.commands {
        let mut words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
        let mut admin = false;
        if words.first() == Some(&"sudo") {
            admin = true;
            words.remove(0);
        }
        // "/usr/bin/ls" is described as "ls".
        let name = words.first()?.rsplit('/').next()?;
        let (_, does, options) = KNOWN.iter().find(|(known, ..)| *known == name)?;
        let mut line = format!("{name} {does}");
        let mut about: Vec<&str> = Vec::new();
        let mut on: Vec<&str> = Vec::new();
        for word in &words[1..] {
            let meaning =
                |option: &str| options.iter().find(|(o, _)| *o == option).map(|(_, m)| *m);
            if let Some(found) = meaning(word) {
                about.push(found);
            } else if word.starts_with('-') && !word.starts_with("--") && word.len() > 1 {
                // "-xzf" is three options in one.
                let each: Vec<_> = word[1..]
                    .chars()
                    .map(|c| meaning(&format!("-{c}")))
                    .collect();
                about.extend(each.into_iter().flatten());
            // "tar xzf" is the old way to write "tar -xzf". It only counts for
            // the first word, because after that comes the name of a file.
            } else if name == "tar"
                && on.is_empty()
                && about.is_empty()
                && word.chars().all(|c| "xctzjJfv".contains(c))
            {
                about.extend(word.chars().filter_map(|c| meaning(&format!("-{c}"))));
            } else if !word.starts_with('-') {
                on.push(word);
            }
        }
        if !about.is_empty() {
            line.push_str(&format!(", {}", about.join(", ")));
        }
        if !on.is_empty() {
            line.push_str(&format!(". Here: {}", on.join(", ")));
        }
        if admin {
            line.push_str(", as administrator");
        }
        for redirect in &one.redirects {
            let how = if redirect.append {
                t!("teach.its_output_is_added_to")
            } else {
                t!("teach.its_output_replaces")
            };
            line.push_str(&format!(". {how} {}", redirect.target.text));
        }
        steps.push(line + ".");
    }
    (!steps.is_empty()).then(|| steps.join("\n"))
}

/// Returns one sentence about whether a command is safe, with the reason when
/// there is one. The rating comes from core/exec/safety.rs.
pub fn verdict(command: &str) -> String {
    let rating = safety::assess(command);
    let why = rating
        .reasons
        .first()
        .map(|r| format!(": {r}"))
        .unwrap_or_default();
    match rating.risk {
        Risk::ReadOnly if !rating.sudo => t!("teach.it_only_looks_so_its_safe").to_string(),
        Risk::Build if !rating.sudo => t!("teach.it_builds_or_tests_a_project").to_string(),
        Risk::Destructive => t!("teach.careful_it_cant_be_undone", why = why),
        Risk::Forbidden => t!("teach.dont_run_it", why = why),
        _ => t!("teach.it_changes_something", why = why),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Options written together, two steps in a row, output into a file and
    /// "sudo" all show in the description. An unknown program gets none.
    #[test]
    fn describes_the_command_at_hand() {
        let said = describe("tar -xzf photos.tar.gz").unwrap();
        assert!(said.contains("unpacking, with gzip"), "{said}");
        assert!(said.contains("Here: photos.tar.gz"));
        let said = describe("ps aux | grep firefox > out.txt").unwrap();
        assert_eq!(said.lines().count(), 2);
        assert!(said.contains("replaces out.txt"));
        assert!(describe("sudo apt install -y vlc")
            .unwrap()
            .contains("as administrator"));
        assert_eq!(describe("frobnicate --all"), None);
    }

    /// Looking is called safe, deleting is warned about, and what would ruin
    /// the system is advised against.
    #[test]
    fn says_how_dangerous_it_is() {
        assert!(verdict("ls -la").contains("safe"));
        assert!(verdict("rm -rf build").contains("can't be undone"));
        assert!(verdict("rm -rf /").starts_with("Don't"));
        assert!(verdict("mkdir x").contains("changes"));
    }
}

// END OF FILE
