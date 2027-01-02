// ============================================================================
// File: talkos-core/src/core/assistant/bash_or_talk.rs
// Module: Bash or Talk
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Decides the first thing to know about what someone typed or pasted: whether
// it is a command for Bash or something said to Paco.
//
//   - Bash goes to Bash as a whole, whatever words are inside it: a script
//     that echoes "empty the trash" empties nothing. Everything else is talk,
//     and only talk reaches what TalkOS can do, and the model.
//   - No sign in front is needed. The shape of a line tells: options, paths,
//     variables, loops, pipes, and the programs that are on this computer or
//     could be. Where only the words speak for a command, it is talk.
//   - How it fits in: the engine calls read_here() before anything else looks
//     at the words. The window (talkos-overlay) uses is_bash() to show a text
//     the way it will be read.
//   - Limit: it is a set of rules and can be wrong. Two lists of examples in
//     tests/people keep the number of mistakes small.
// ============================================================================

use super::said_at::Said;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::path::Path;

use super::understand::{self, BUILT_IN};
use super::{diagnose, mistyped, slips, typed_in};
use crate::core::desktop::apps::App;
use crate::core::exec::lexer;

/// What a message turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Read {
    /// Runs as it stands. `certain` when it can't be the answer to a question
    /// either.
    Bash {
        script: String,
        certain: bool,
    },
    /// Bash with a program in it that isn't on this computer.
    Without {
        script: String,
        program: String,
    },
    /// A sentence, with Bash under it that it is about.
    About {
        ask: String,
        script: String,
    },
    // Something said, for all the other readers.
    Talk,
}

// ============================================================================
// Internal Helpers: What Is Known About Words
// ============================================================================

/// What this computer knows about words.
///
/// The questions are functions, so that a test can answer them without a real
/// computer.
pub(super) struct Words<'a> {
    /// The programs that are on this computer.
    pub programs: &'a BTreeSet<String>,
    /// Whether it is a word in the language of this person.
    pub is_a_word: &'a dyn Fn(&str) -> bool,
    /// Whether a program by that name could be installed.
    pub is_to_be_had: &'a dyn Fn(&str) -> bool,
    /// Whether people say the program's name in a sentence, like the name of an
    /// app. Without a list of their words, any could be.
    pub is_said_in_talk: &'a dyn Fn(&str) -> bool,
}

/// Whether a name is a word that people say, and not only a program.
fn is_word(name: &str, words: &Words) -> bool {
    name.len() == 1 || slips::any_everyday_word(name) || (words.is_a_word)(name)
}

/// Whether a word after the first one looks like an option, such as "-l" or
/// "--all".
fn has_option(line: &str) -> bool {
    let mut rest = line.split_whitespace().skip(1);
    rest.any(|w| {
        let name = w.trim_start_matches('-');
        name != w && name.starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}

/// How one line reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// Nothing but Bash looks like this.
    Bash,
    /// Belongs to Bash or to a sentence: a comment, "done", or the name of a
    /// program all alone.
    Either,
    /// A sentence, or nothing that can be told.
    Talk,
}

// ============================================================================
// Public API
// ============================================================================

/// Reads a message with what this computer knows: its programs, its apps, and
/// the words of the user's language.
pub(super) fn read_here(text: &str, apps: &[App]) -> Read {
    read(
        text,
        &Words {
            programs: &diagnose::programs(),
            is_a_word: &slips::in_their_language,
            is_to_be_had: &is_to_be_had,
            is_said_in_talk: &|name| {
                name == "talkos"
                    || apps.iter().any(|app| app.program == name)
                    || !slips::has_their_words()
            },
        },
    )
}

/// Whether a text would be read as Bash. For a window that shows it that way
/// while it is still being typed.
pub fn is_bash(text: &str) -> bool {
    matches!(
        read_here(text, &[]),
        Read::Bash { .. } | Read::Without { .. }
    )
}

/// Marks which of these messages are commands. The programs are looked up once
/// for all of them. What could be installed is not asked, so a command that
/// needs a missing program is not marked.
pub(super) fn mark(talk: &mut [Said], apps: &[App]) {
    let programs = diagnose::programs();
    let words = Words {
        programs: &programs,
        is_a_word: &slips::in_their_language,
        is_to_be_had: &|_| false,
        is_said_in_talk: &|name| apps.iter().any(|app| app.program == name),
    };
    for said in talk {
        said.bash = matches!(read(&said.asked, &words), Read::Bash { .. });
    }
}

/// Reads a message, with `words` as all that is known about words.
///
/// From the surest sign to the weakest: a block between fences, the "$ " of a
/// prompt, one line, a whole script, and at last a question with a script under
/// it.
pub(super) fn read(text: &str, words: &Words) -> Read {
    let text = text.trim().replace("\r\n", "\n");
    if let Some((script, language)) = fenced(&text) {
        return match language {
            "" | "bash" | "sh" | "shell" | "console" | "zsh" => whole(&script, words, true),
            _ => Read::Talk,
        };
    }
    if let Some(script) = after_the_prompt(&text) {
        return whole(&script, words, true);
    }
    let lines: Vec<&str> = text.lines().collect();
    // `open` is a program too, and the command in it is one to write down.
    if lines.len() < 2 && typed_in::understand(&text).is_some() {
        return Read::Talk;
    }
    if lines.len() < 2 {
        return match one_line(&text, words) {
            Line::Bash => whole(&text, words, is_certain(&text)),
            // Not Bash as it stands. It may still be a command whose program is
            // missing.
            _ => match mistyped::unknown_program(&text, words.programs)
                // "cats > dogs"
                .filter(|name| has_option(&text) || !is_word(name, words))
                .or_else(|| one_to_get(&text, words))
            {
                Some(program) => Read::Without {
                    script: text,
                    program,
                },
                None => Read::Talk,
            },
        };
    }
    if text.starts_with("#!") || is_a_script(&text, words) {
        return whole(&text, words, true);
    }
    // "What does this do?" and the script under it. The question may be up to
    // three lines long, so each place for the cut is tried.
    for from in 1..lines.len().min(4) {
        let script = lines[from..].join("\n");
        let script = script.trim();
        let ask = lines[..from].join(" ").trim().to_string();
        if script.is_empty() {
            break;
        }
        let inside = read(script, words);
        let same = match &inside {
            Read::Bash { script, .. } => Some(script.clone()),
            Read::Without { script, .. } => Some(script.clone()),
            _ => None,
        };
        if let Some(script) = same {
            return Read::About { ask, script };
        }
    }
    Read::Talk
}

// ============================================================================
// Internal Helpers: The Whole Text
// ============================================================================

/// Part of Bash too, and words that sentences start with. Inside a line that is
/// Bash already, they are no program that is missing.
const BASH_ONLY: &[&str] = &[
    "bg", "bind", "break", "caller", "continue", "enable", "fg", "hash", "help", "history", "jobs",
    "kill", "let", "local", "logout", "return", "shift", "suspend", "time", "times", "until",
];

/// Bash for sure, unless a program in it is missing.
///
/// `certain` is passed on: see Read::Bash.
fn whole(script: &str, words: &Words, certain: bool) -> Read {
    let missing = match lexer::parse(script) {
        // What it installs, it will have.
        Ok(read) if !script.contains("install") && !read.defines_function => read
            .commands
            .iter()
            .filter_map(|command| {
                let sudo = command.name() == Some("sudo");
                command.words.get(usize::from(sudo))
            })
            .filter(|word| !word.expands)
            .map(|word| word.text.clone())
            .filter(|name| !BASH_ONLY.contains(&name.as_str()))
            .find(|name| is_plain_name(name) && !is_known(name, words)),
        _ => None,
    };
    match missing {
        Some(program) => Read::Without {
            script: script.to_string(),
            program,
        },
        None => Read::Bash {
            script: script.to_string(),
            certain,
        },
    }
}

/// The text between two lines of ```, and the language it names.
///
/// None when it is not one single block.
fn fenced(text: &str) -> Option<(String, &str)> {
    let rest = text.strip_prefix("```")?;
    let (language, rest) = rest.split_once('\n')?;
    let script = rest.trim_end().strip_suffix("```")?;
    (!script.contains("```")).then(|| (script.trim().to_string(), language.trim()))
}

/// Lines copied with the "$ " that a guide or a terminal puts in front, and
/// the "!" that other tools ask for.
///
/// Returns the lines without those signs, or None when they have none.
fn after_the_prompt(text: &str) -> Option<String> {
    let bare = |line: &str| line.strip_prefix("$ ").map(|l| l.trim().to_string());
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if let Some(all) = lines.iter().map(|l| bare(l)).collect::<Option<Vec<_>>>() {
        return Some(all.join("\n")).filter(|s| !s.is_empty());
    }
    let one = text.strip_prefix(['!', '$'])?;
    let starts = one.starts_with(|c: char| c.is_ascii_lowercase() || "./~".contains(c));
    (lines.len() == 1 && starts).then(|| one.trim().to_string())
}

/// The usual ones count as known. When one of those is missing, its own error
/// leads to the same offer.
///
/// Returns true for a path too, because it names a file and no word.
fn is_known(name: &str, words: &Words) -> bool {
    name.contains('/')
        || BUILT_IN.contains(&name)
        || understand::PROGRAMS.contains(&name)
        || words.programs.contains(name)
}

/// Whether it could be the name of a program: it begins with a small letter and
/// has only letters, digits and a few signs.
fn is_plain_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c))
}

/// Several lines. A sentence in between makes it something else.
///
/// Counts the lines that are surely Bash, surely talk, and in doubt. It is a
/// script when nothing is talk and something is Bash.
fn is_a_script(text: &str, words: &Words) -> bool {
    let (mut bash, mut talk, mut maybe) = (0, 0, 0);
    let mut until: Option<String> = None;
    let mut goes_on = false;
    let mut functions: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(end) = &until {
            if line == end {
                until = None;
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if !std::mem::take(&mut goes_on) {
            let name = line.split_whitespace().next().unwrap_or_default();
            if let Some(name) = name.strip_suffix("()") {
                functions.push(name.to_string());
            }
            let own = functions.iter().any(|f| f == name);
            match one_line(line, words) {
                _ if own => {}
                Line::Bash => bash += 1,
                Line::Either => {}
                Line::Talk if one_to_get(line, words).is_some() => bash += 1,
                // "touch a b c" alone is hardly a sentence among commands.
                Line::Talk if is_known(name, words) => maybe += 1,
                Line::Talk => talk += 1,
            }
        }
        until = here_document(line);
        goes_on = line.ends_with(['\\', '|']) || line.ends_with("&&") || has_open_quote(line);
    }
    // Lines in doubt are forgiven while there are more sure ones.
    talk += if maybe < bash { 0 } else { maybe };
    let programs_only = talk == 0
        && text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .all(|l| words.programs.contains(l));
    talk == 0 && bash > 0 || programs_only
}

/// The word that ends a text inside a script: `cat <<EOF`.
fn here_document(line: &str) -> Option<String> {
    let (_, after) = line.split_once("<<")?;
    if after.starts_with('<') {
        return None;
    }
    let word = after.trim_start_matches('-').split_whitespace().next()?;
    Some(word.trim_matches(['"', '\'']).to_string()).filter(|w| !w.is_empty())
}

/// Whether a quote is opened on this line and not closed, so that the next line
/// belongs to it.
fn has_open_quote(line: &str) -> bool {
    lexer::parse(line).is_err_and(|why| why == "a quote isn't closed")
}

/// Loops and tests are written like nothing else.
///
/// Then it is run even when a question is waiting for an answer.
fn is_certain(line: &str) -> bool {
    ["; do", "; then", "&&", "||", "$(", " | "]
        .iter()
        .any(|sign| line.contains(sign))
}

// ============================================================================
// Internal Helpers: One Line
// ============================================================================

/// Reads one line by itself.
///
/// The order matters: first what only Bash writes, then what only people write,
/// and at the end the programs whose names are ordinary words, which need a
/// closer look.
fn one_line(line: &str, words: &Words) -> Line {
    let line = line.trim();
    if line.starts_with('#') {
        return Line::Either;
    }
    if is_part_of_a_script(line) {
        return Line::Either;
    }
    // "x=5", "name="harbor"", and what follows them.
    if let Some(rest) = after_assignments(line) {
        let more = rest.trim_start_matches([';', ' ']);
        return if more.is_empty() || one_line(more, words) == Line::Bash {
            Line::Bash
        } else {
            Line::Talk
        };
    }
    if opens_a_block(line, words) || is_a_group(line, words) {
        return Line::Bash;
    }
    if line.starts_with(|c: char| c.is_uppercase()) || line.ends_with(['?', '!']) {
        return Line::Talk;
    }
    let said: Vec<&str> = line.split_whitespace().collect();
    let first = said.first().copied().unwrap_or_default();
    let known = is_known(first, words) && !first.contains('/');
    if line == "date" && known {
        return Line::Bash;
    }
    if said.len() == 1 && known && !understand::PROGRAMS.contains(&first) {
        return Line::Either;
    }
    if understand::looks_like_a_command(line, words.programs) {
        return Line::Bash;
    }
    if !known {
        return Line::Talk;
    }
    let everyday = slips::any_everyday_word(first);
    let rest = &said[1..];
    let second = rest.first().copied().unwrap_or_default();
    let quoted = second.starts_with(['"', '\'']);
    let numbers = !rest.is_empty()
        && rest
            .iter()
            .all(|w| w.trim_start_matches('+').parse::<f64>().is_ok());
    let braces = rest.iter().any(|w| w.contains('{') && w.contains(','));
    let format = second.starts_with("+%") || second.starts_with("'+%");
    // What has to follow each of these programs before it counts as a command.
    let fits = match first {
        "echo" | "printf" | "alias" | "unset" | "umask" | "ulimit" | "eval" => !rest.is_empty(),
        "export" | "declare" | "local" | "readonly" => rest.iter().all(|w| {
            let name = w.split('=').next().unwrap_or(w);
            w.contains('=') || name.chars().all(|c| c.is_ascii_uppercase() || c == '_')
        }),
        "source" | "." => second.contains(['/', '.']),
        "set" => second.starts_with(['-', '+']),
        "[" | "[[" => line.contains(']'),
        "kill" | "sleep" => numbers,
        // Named after what they do to a file, and hardly ever said with one.
        "sort" | "head" | "tail" | "stat" | "less" | "more" => {
            rest.len() <= 2 && second.contains('.') && !second.ends_with('.')
        }
        _ => (quoted || numbers) && !everyday || braces || format,
    };
    if fits
        || is_about_a_program(&said, words)
        || is_given_words(&said, words)
        || several_commands(line, words)
        || reads_or_writes_a_file(&said, everyday)
    {
        Line::Bash
    } else {
        Line::Talk
    }
}

/// "{ echo a; echo b; } > x" and "( cd /tmp; ls )"
///
/// They are read by what is inside the brackets.
fn is_a_group(line: &str, words: &Words) -> bool {
    [("{ ", '}'), ("(", ')')].iter().any(|(opens, closes)| {
        let inside = line
            .strip_prefix(opens)
            .and_then(|rest| rest.rsplit_once(*closes));
        inside.is_some_and(|(inside, after)| {
            let after = after.trim_start();
            (after.is_empty() || after.starts_with(['>', '<', '|', '&', ';', '2']))
                && one_line(inside.trim().trim_end_matches(';'), words) == Line::Bash
        })
    })
}

/// "man ls", "which python3", "man 5 fstab": these are given the name of
/// another program, or of a page, and nothing more.
///
/// True only when those names are known, or when the manual has a page for
/// them.
fn is_about_a_program(said: &[&str], words: &Words) -> bool {
    let (names, is_a_page) = match said {
        ["man", nth, page] if nth.len() == 1 && nth.starts_with(|c: char| c.is_ascii_digit()) => {
            (std::slice::from_ref(page), true)
        }
        ["man", names @ ..] => (names, false),
        ["which" | "whereis" | "whatis" | "type" | "tldr", names @ ..] => (names, false),
        _ => return false,
    };
    let known = |name: &&str| is_plain_name(name) && (is_a_page || is_known(name, words));
    // "which one", "type date and time"
    let many = names.len() > 1 && names.iter().any(|name| is_word(name, words));
    !names.is_empty() && names.iter().all(known) && !many
        || said[0] == "man" && names.len() == 1 && has_a_page(names[0])
}

/// Whether the manual on this computer has a page by that name.
fn has_a_page(name: &str) -> bool {
    is_plain_name(name)
        && (1..=8).any(|nth| {
            let page = |end| format!("/usr/share/man/man{nth}/{name}.{nth}{end}");
            Path::new(&page(".gz")).exists() || Path::new(&page("")).exists()
        })
}

/// What somebody asks to have something done with: "unhide the clock" is no
/// call for the program `unhide`.
const MEANT: &[&str] = &[
    "it", "this", "that", "these", "those", "them", "my", "our", "the", "me", "again",
];

/// "cowsay hello": a program that is here, with a name that means nothing in
/// their language, and words for it. "ncdu is slow" is about it.
fn is_given_words(said: &[&str], words: &Words) -> bool {
    const ABOUT_IT: &[&str] = &[
        "is", "isn't", "isnt", "was", "wasn't", "are", "has", "had", "hasn't", "does", "doesn't",
        "doesnt", "did", "didn't", "didnt", "can", "can't", "cant", "could", "will", "won't",
        "wont", "would", "should", "keeps", "never", "always", "just", "and", "or", "please",
        "says", "said", "gives", "stopped", "crashed", "looks", "seems", "needs", "when", "why",
        "where", "how",
    ];
    let (name, rest) = (said[0], &said[1..]);
    (1..8).contains(&rest.len())
        && !understand::PROGRAMS.contains(&name)
        && !BUILT_IN.contains(&name)
        && is_plain_name(name)
        && !is_word(name, words)
        && !(words.is_said_in_talk)(name)
        && !ABOUT_IT.contains(&rest[0].to_lowercase().as_str())
        && !MEANT.iter().any(|m| rest.contains(m))
        && !rest.iter().any(|w| w.ends_with(','))
}

/// "sort < words.txt"
fn reads_or_writes_a_file(said: &[&str], everyday: bool) -> bool {
    said.windows(2).any(|two| {
        [">", ">>", "<", "2>"].contains(&two[0]) && (!everyday || two[1].contains(['.', '/']))
    })
}

/// "pwd; ls; date", where every part is a program and not a sentence.
///
/// Two ways to be sure: each part between semicolons is one, or the parser
/// finds several commands that are all known.
fn several_commands(line: &str, words: &Words) -> bool {
    if !line.contains([';', '|', '&']) {
        return false;
    }
    let parts = line
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty());
    if parts.clone().count() > 1 && parts.clone().all(|p| one_line(p, words) != Line::Talk) {
        return true;
    }
    let Ok(script) = lexer::parse(line) else {
        return false;
    };
    let mut wordy = 0;
    let all_known = script.commands.iter().all(|command| {
        let name = command.name().unwrap_or_default();
        let plain = command.words.len() > 1 && slips::any_everyday_word(name);
        wordy += usize::from(plain);
        is_known(name, words)
    });
    script.commands.len() > 1 && all_known && wordy == 0
}

/// Whether a line is only a word of a loop or a test: "done", "fi", "}", "else".
/// Such a line says nothing alone.
fn is_part_of_a_script(line: &str) -> bool {
    let line = line.split(" #").next().unwrap_or(line).trim();
    [
        "do", "done", "then", "else", "fi", "esac", "{", "}", ";;", "(", ")", "break", "continue",
        "return", "exit", "shift",
    ]
    .contains(&line)
        || ["done ", "done;", "} ", "exit ", "return ", "elif "]
            .iter()
            .any(|start| line.starts_with(start) && line.contains(['<', '|', '>', '$', '[', ';', '0', '1']))
        // A case in a case statement.
        || line.ends_with(";;") && line.contains(')')
}

/// What follows `NAME=value` at the start of a line.
///
/// Returns an empty text when nothing follows, and None when the line does not
/// begin with an assignment.
fn after_assignments(line: &str) -> Option<&str> {
    let name = line.split(['=', ' ']).next()?;
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .trim_end_matches('+')
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_');
    let value = line.get(name.len()..)?.strip_prefix('=')?;
    // "a = b" is a sum, "a=b" an assignment.
    if !is_name || value.starts_with([' ', '=']) {
        return None;
    }
    // A space only ends the value outside of quotes and brackets, as in x="a b"
    // or x=$(ls -l).
    let (mut quote, mut depth) = (None, 0);
    for (at, c) in value.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ' ' | ';' | '\t') if depth <= 0 => return Some(&value[at..]),
            _ => {}
        }
    }
    Some("")
}

/// A loop, a test, a case or a function that begins here.
///
/// The words "for" and "if" begin sentences too, so each needs something behind
/// it that only Bash has.
fn opens_a_block(line: &str, words: &Words) -> bool {
    let said: Vec<&str> = line.split_whitespace().collect();
    let first = said.first().copied().unwrap_or_default();
    let second = said.get(1).copied().unwrap_or_default();
    let is_name =
        |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    match first {
        "for" | "select" => {
            second.starts_with("((")
                || is_name(second)
                    && said.get(2) == Some(&"in")
                    && (line.contains("; do") || line.contains(['$', '*', '{', '/']) || {
                        // "for x in a b c", with "do" on the next line.
                        line.ends_with(';') || said.len() > 3 && second.len() == 1
                    })
        }
        "while" | "until" | "if" | "elif" => {
            let command = second.trim_start_matches('!').trim_end_matches(';');
            let command = if command.is_empty() {
                said.get(2).copied().unwrap_or_default()
            } else {
                command
            };
            let tests = command.starts_with(['[', '(']);
            tests || is_known(command, words) && line.contains([';', '$', '-', '/', '|'])
        }
        "case" => said.last() == Some(&"in"),
        "function" => second.ends_with("()") || said.last() == Some(&"{"),
        "[[" => line.contains("]]"),
        "do" | "then" | "else" => one_line(&said[1..].join(" "), words) == Line::Bash,
        _ => {
            let name = first.strip_suffix("()").or_else(|| {
                let (name, rest) = line.split_once('(')?;
                rest.trim_start().starts_with(')').then_some(name.trim())
            });
            name.is_some_and(is_name) && line.contains('{')
                || first.starts_with("((")
                || first.starts_with("$(")
        }
    }
}

/// A line that begins with the name of a program which isn't here but could
/// be, and which means nothing in the language of this person.
///
/// Returns the name of that program, or None.
fn one_to_get(line: &str, words: &Words) -> Option<String> {
    let said: Vec<&str> = line.split_whitespace().collect();
    let name = *said.first()?;
    let sentence = line.ends_with(['?', '!', ',']) || said.len() > 8 && !line.contains(['"', '\'']);
    let meant = said[1..].iter().any(|w| MEANT.contains(w));
    if said.len() < 2 || sentence || meant || !is_plain_name(name) || is_known(name, words) {
        return None;
    }
    (!is_word(name, words) && (words.is_to_be_had)(name)).then(|| name.to_string())
}

// ============================================================================
// Public API: Questions About a Command
// ============================================================================

/// Whether the text is one single word that could be the name of a program.
pub(super) fn is_one_word(text: &str) -> bool {
    let text = text.trim();
    !text.contains(char::is_whitespace) && is_plain_name(text)
}

/// "split 3" after a sum: a program with an ordinary word for a name, and only
/// words behind it. When it finds nothing by that name, it was no command.
pub(super) fn could_be_said(command: &str) -> bool {
    let mut words = command.split_whitespace();
    let program = words.next().unwrap_or_default();
    let plain = |word: &str| {
        word.chars()
            .all(|c| c.is_alphanumeric() || "'?!,".contains(c))
            || word.parse::<f64>().is_ok()
    };
    let a_word = slips::any_everyday_word(program) || slips::in_their_language(program);
    a_word && words.clone().next().is_some() && words.all(plain)
}

/// Programs with an ordinary word for a name that answer without being given
/// anything. The others, like `sort` and `cut`, would only wait.
const ANSWER_ALONE: &[&str] = &[
    "top", "last", "free", "uptime", "env", "id", "w", "tree", "cal", "groups", "locale", "mount",
    "clear", "users", "arch", "sensors",
];

/// The exact name of a program that is here, as a whole request. When it is a
/// word of their language too, it has to make sense to run it alone.
pub(super) fn runs_alone(text: &str) -> bool {
    let name = text.trim();
    let word = name.len() > 1 && (slips::any_everyday_word(name) || slips::in_their_language(name));
    diagnose::programs().contains(name) && (ANSWER_ALONE.contains(&name) || !word)
}

// ============================================================================
// Internal Helpers: What Could Be Installed
// ============================================================================

/// The index of all programs that the system can install, which it keeps for
/// the message about a missing command.
const INDEX: &str = "/var/lib/command-not-found/commands.db";

/// Whether a package of the system brings a program with this name.
pub(super) fn is_to_be_had(name: &str) -> bool {
    package_for(name).is_some()
}

/// Returns the name of the package that brings a program, or None when there is
/// none or the index is missing.
pub(super) fn package_for(name: &str) -> Option<String> {
    package_with(Path::new(INDEX), name)
}

/// The package that brings a program: the one with its own name, if there is.
///
/// `index` is the file of the database. It is opened for reading only.
fn package_with(index: &Path, name: &str) -> Option<String> {
    let db = Connection::open_with_flags(index, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.query_row(
        "SELECT p.name FROM commands c JOIN packages p ON p.pkgID = c.pkgID \
         WHERE c.command = ?1 ORDER BY p.name = c.command DESC, p.priority DESC, p.name LIMIT 1",
        [name],
        |row| row.get(0),
    )
    .ok()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // The programs that these tests take as installed.
    const HERE: &str = "ls cd pwd cat grep ps df du git ssh curl wget tar chmod mkdir rm cp mv \
        sudo apt systemctl journalctl ip ping uname whoami sed awk free uptime lsblk lscpu find \
        make sort head tail kill test time python3 node date who w sleep notify-send touch wc \
        history reboot zip unzip stat less more seq env uniq pkill xdg-open cal watch top last \
        open play copy file look write mail sync cowsay ffplay evince true false bash sh ln id tee xargs tr cut \
        man which whereis";

    /// Reads a list of examples and compares.
    ///
    /// `lines` has one example in a line: what it is, a tab, and the text.
    /// Returns what was wrongly taken for talk, what was wrongly taken for
    /// Bash, and how many there were.
    fn score(lines: &str) -> (Vec<String>, Vec<String>, usize) {
        let programs = HERE.split_whitespace().map(String::from).collect();
        // Every word that the made-up people use stands for their language.
        let theirs: BTreeSet<String> = [
            include_str!("../../../tests/people/hanna.tsv"),
            include_str!("../../../tests/people/luis.tsv"),
            include_str!("../../../tests/people/priya.tsv"),
            include_str!("../../../tests/people/walt.tsv"),
            "toilet say call paint fix coffee tea cat dog man",
        ]
        .iter()
        .flat_map(|said| said.split(|c: char| !c.is_alphabetic()))
        .map(str::to_lowercase)
        .collect();
        let words = Words {
            programs: &programs,
            is_a_word: &|w| theirs.contains(w) || theirs.contains(w.trim_end_matches('s')),
            is_to_be_had: &|w| {
                [
                    "cowthink", "figlet", "lolcat", "ncdu", "say", "toilet", "paint",
                ]
                .contains(&w)
            },
            is_said_in_talk: &|w| w == "evince",
        };
        let (mut taken_for_talk, mut taken_for_bash, mut all) = (vec![], vec![], 0);
        for line in lines
            .lines()
            .filter(|l| !l.starts_with("# ") && !l.is_empty())
        {
            let (kind, text) = line.split_once('\t').unwrap();
            // The lists write a line break as a backslash and an n.
            let text = text.replace("\\n", "\n");
            all += 1;
            let got = read(&text, &words);
            let right = match kind {
                "bash" => matches!(got, Read::Bash { .. }),
                "unknown" => matches!(got, Read::Without { .. }),
                _ => got == Read::Talk,
            };
            if !right {
                let list = match kind {
                    "talk" => &mut taken_for_bash,
                    _ => &mut taken_for_talk,
                };
                list.push(format!("{kind}: {text:?} -> {got:?}"));
            }
        }
        (taken_for_talk, taken_for_bash, all)
    }

    /// Checks the examples that were used to write the rules. None may be
    /// wrong.
    #[test]
    fn tells_bash_from_talk() {
        let (talk, bash, all) = score(include_str!("../../../tests/people/bash_or_talk_seen.tsv"));
        println!("seen: {} and {} of {all} wrong", talk.len(), bash.len());
        assert!(
            talk.is_empty() && bash.is_empty(),
            "{}\n{}",
            talk.join("\n"),
            bash.join("\n")
        );
    }

    /// Checks examples that were never looked at while writing the rules, so only
    /// the number of mistakes counts and nobody sees which ones they are.
    #[test]
    fn tells_bash_from_talk_for_people_nobody_looked_at() {
        let (talk, bash, all) = score(include_str!(
            "../../../tests/people/bash_or_talk_unseen.tsv"
        ));
        println!(
            "unseen: {} of Bash taken for talk, {} of talk taken for Bash, of {all}",
            talk.len(),
            bash.len()
        );
        assert!(bash.len() <= 1 && talk.len() <= 6);
    }

    /// Checks that a question with a script under it is read as both parts.
    #[test]
    fn a_question_about_a_script_is_not_the_script() {
        let programs = HERE.split_whitespace().map(String::from).collect();
        let words = Words {
            programs: &programs,
            is_a_word: &|_| false,
            is_to_be_had: &|_| false,
            is_said_in_talk: &|_| false,
        };
        let got = read(
            "what does this do?\nfor f in *.tmp; do\n  rm \"$f\"\ndone",
            &words,
        );
        assert!(
            matches!(&got, Read::About { ask, script } if ask.starts_with("what") && script.starts_with("for")),
            "{got:?}"
        );
    }
}

// END OF FILE
