// ============================================================================
// File: talkos-core/src/core/exec/written.rs
// Module: Scripts Written by the Same Line
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads `cat > x.sh <<END ... END; sh x.sh`. A script that the same line
// writes is not there to be read yet, so what it will hold is read out of
// the line itself.
//
//   - Where it fits: the lexer calls this as its last step. Everything that
//     judges a command sees the result.
//   - How: the word for the file is replaced by `/dev/stdin` or `-`, and the
//     text of the file is put in as what comes in.
//   - Unknown text: where the line does not say what the file holds, it
//     counts as text that something else hands over.
//   - Also here: programs that get another name (`cp /bin/rm x`), and values
//     that are set with `set --` or read with `read`.
// ============================================================================

use super::lexer::{Command, Fed, Script, Word};
use super::unwrap::{self, ForShell, SHELLS};
use std::collections::HashMap;

/// Wrappers that leave the script as it is.
const IN_FRONT: &[&str] = &["sudo", "nohup", "setsid", "exec", "time", "nice", "env"];

// ============================================================================
// Public API
// ============================================================================

/// The same script, where each file that an earlier command wrote stands as
/// what comes in.
pub(super) fn with_written(mut script: Script) -> Script {
    // What each file holds by then. `None` when the line doesn't say.
    let mut holds: HashMap<String, Option<Vec<Fed>>> = HashMap::new();
    // Programs under another name: `cp /bin/rm x; ./x`.
    let mut also: HashMap<String, Word> = HashMap::new();
    let mut before: Option<Command> = None;
    // Bash comes to these after everything else.
    for (name, value) in std::mem::take(&mut script.by_itself) {
        let words = match name.as_str() {
            "BASH_ENV" | "ENV" => vec![word("source"), value],
            "PROMPT_COMMAND" => vec![word("eval"), value],
            // A "$(...)" in one of the others is read as one already.
            _ => continue,
        };
        script.commands.push(Command {
            words,
            ..Command::default()
        });
    }
    let settings = !script.substitutions.is_empty()
        && script
            .substitutions
            .iter()
            .all(|inside| prints_settings(inside));
    if settings {
        let inside = &script.substitutions;
        let evals = script
            .commands
            .iter_mut()
            .filter(|one| one.name() == Some("eval") && is_only_that(one, inside));
        evals.for_each(|one| one.words = vec![word(":")]);
    }
    // Names that get a line from somewhere else: `read c`.
    let mut told: Vec<String> = Vec::new();
    let mut given: Option<Vec<Word>> = None;
    for one in &mut script.commands {
        // The order matters. Each command is first completed with what is known
        // from the ones before it, and only then noted for the ones after it.
        if let Some(given) = &given {
            fill(one, given);
        }
        if ["read", "mapfile", "readarray"].contains(&one.name().unwrap_or_default()) {
            let names = one.words[1..].iter().filter(|w| !w.text.starts_with('-'));
            told.extend(names.map(|w| w.text.clone()));
        }
        runs_what_it_is_told(one, &told);
        from_a_file(one);
        if one.name() == Some("set") && one.words.get(1).is_some_and(|w| w.text == "--") {
            given = Some(one.words[2..].to_vec());
        }
        if !holds.is_empty() {
            put_in(one, &holds);
        }
        if !also.is_empty() {
            by_its_name(one, &also);
        }
        other_names(one, &mut also);
        let hands_on = before.take().filter(|_| one.piped_into);
        writes(one, hands_on.as_ref(), &mut holds);
        before = Some(one.clone());
    }
    script
}

// ============================================================================
// Internal Helpers: Filling In What Is Known
// ============================================================================

/// `read -r c; $c` runs whatever that was.
///
/// Such a command is changed into an `eval` of text that nobody knows here.
/// `told` holds the names that `read` and the like have filled.
fn runs_what_it_is_told(one: &mut Command, told: &[String]) {
    let Some(first) = one.words.first().filter(|first| first.expands) else {
        return;
    };
    let name = first.text.trim_start_matches(['$', '{']);
    let name = name
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next();
    if first.text.starts_with('$') && told.iter().any(|t| Some(t.as_str()) == name) {
        let made = Word {
            text: "$(...)".to_string(),
            expands: true,
        };
        one.words = vec![word("eval"), made];
    }
}

/// `bash < x.sh` reads the same as `bash x.sh`.
///
/// The command is changed only where the program reads scripts and got nothing
/// but `-s` or `-` as arguments.
fn from_a_file(one: &mut Command) {
    let at = past_the_front(one);
    let Some(file) = one.comes_from.clone().filter(|_| one.fed.is_empty()) else {
        return;
    };
    let Some(name) = one.words.get(at).map(|w| unwrap::name_of(w).to_string()) else {
        return;
    };
    let reads_it = SHELLS.contains(&name.as_str()) || unwrap::speaks_another(&name);
    let args = &one.words[at + 1..];
    if reads_it && args.iter().all(|w| ["-s", "-"].contains(&w.text.as_str())) {
        one.words.truncate(at + 1);
        one.words.push(file);
    }
}

/// The command behind what may stand in front.
///
/// Returns the place of the first word that is not a wrapper like `sudo`. It is
/// the number of words when there is nothing else.
fn past_the_front(one: &Command) -> usize {
    let in_front = |w: &&Word| IN_FRONT.contains(&unwrap::name_of(w));
    one.words.iter().take_while(in_front).count()
}

/// `cp /bin/rm x` and `ln -s /bin/rm x` give a program another name.
///
/// The new name is noted in `also`, so that a later command can be read by its
/// real name. Copies of copies are followed as well.
fn other_names(one: &Command, also: &mut HashMap<String, Word>) {
    let Some((_, args)) = one.words.split_first() else {
        return;
    };
    if !["cp", "ln", "mv", "install"].contains(&one.name().unwrap_or_default()) {
        return;
    }
    let named: Vec<&Word> = args.iter().filter(|w| !w.text.starts_with('-')).collect();
    let [from, to] = named[..] else {
        return;
    };
    let is_one = super::safety::in_system_bin(&from.text)
        || from.text.contains("$(...)")
        || from.text.contains("`...`");
    let known = also.get(&place(from)).cloned();
    if let Some(program) = known.or_else(|| is_one.then(|| from.clone())) {
        also.insert(place(to), program);
    }
}

/// Puts the real program back where a command uses another name for it, as
/// noted in `also`.
fn by_its_name(one: &mut Command, also: &HashMap<String, Word>) {
    let at = past_the_front(one);
    let program = one.words.get(at).and_then(|first| also.get(&place(first)));
    if let Some(program) = program.cloned() {
        one.words[at] = program;
    }
}

/// `set -- rm x; "$@"`: from there on "$1" and the others are these.
///
/// `given` holds the words behind `set --`. A number that has no word stays as
/// it is.
fn fill(one: &mut Command, given: &[Word]) {
    let mut words = Vec::new();
    for at in std::mem::take(&mut one.words) {
        match at.text.as_str() {
            "$@" | "$*" | "${@}" | "${*}" if at.expands => words.extend(given.iter().cloned()),
            text if at.expands => {
                // "$1" is the first word, so the count starts at one. "$0" is
                // not one of them, and `checked_sub` leaves it alone.
                let nth = text.trim_matches(['$', '{', '}']).parse::<usize>().ok();
                let known = nth.and_then(|n| given.get(n.checked_sub(1)?));
                words.push(known.cloned().unwrap_or(at));
            }
            _ => words.push(at),
        }
    }
    one.words = words;
}

/// Whether this runs what those programs print and nothing beside it. In
/// `eval "ls $(ssh-agent -s)"` there is an "ls" that Bash runs as well.
fn is_only_that(one: &Command, inside: &[String]) -> bool {
    one.words.iter().skip(1).all(|word| {
        let mut rest = word.text.clone();
        for each in inside {
            rest = rest.replace(&["$(", each, ")"].concat(), "");
            rest = rest.replace(&["`", each, "`"].concat(), "");
        }
        rest.trim().is_empty()
    })
}

/// `eval "$(ssh-agent -s)"`: programs that print lines for exactly this.
///
/// `inside` is the text between the brackets. Returns true for one plain
/// command of a kind that is made to be read by `eval`.
fn prints_settings(inside: &str) -> bool {
    const MADE_FOR_IT: &[&str] = &["ssh-agent", "dircolors", "resize", "lesspipe"];
    const ASKED_FOR_IT: &[&str] = &["shellenv", "init", "hook", "completion"];
    let words: Vec<&str> = inside.split_whitespace().collect();
    let alone = !inside.contains([';', '|', '&', '\n', '$', '`', '<', '>']);
    alone
        && match words[..] {
            [first, ..] if MADE_FOR_IT.contains(&first) => true,
            ["echo" | "printf" | "cat" | "env", ..] => false,
            [_, second, ..] => ASKED_FOR_IT.contains(&second),
            _ => false,
        }
}

/// Returns a plain word that Bash would not change.
fn word(text: &str) -> Word {
    Word {
        text: text.to_string(),
        expands: false,
    }
}

/// Returns the name of a file as it is used for looking up, so that `./x` and
/// `x` are the same.
fn place(word: &Word) -> String {
    word.text.trim_start_matches("./").to_string()
}

// ============================================================================
// Internal Helpers: Files and What They Hold
// ============================================================================

/// If a command runs a file that the same line wrote, this puts the text of the
/// file in its place. `holds` has the text of each file, or `None` where it is
/// unknown.
fn put_in(one: &mut Command, holds: &HashMap<String, Option<Vec<Fed>>>) {
    let at = past_the_front(one);
    let Some(first) = one.words.get(at) else {
        return;
    };
    let comes_in = word("/dev/stdin");
    let name = unwrap::name_of(first);
    let takes_one = SHELLS.contains(&name) || ["source", "."].contains(&name);
    let script = match name {
        "source" | "." => one.words.get(at + 1).map(|w| w.text.clone()),
        _ if takes_one => match unwrap::for_a_shell(name, &one.words[at + 1..]) {
            ForShell::File(script) => Some(script.text.clone()),
            _ => None,
        },
        // `python3 x.py`: what isn't an option comes first.
        name if unwrap::speaks_another(name) => {
            let mut args = one.words[at + 1..].iter();
            args.find(|w| !w.text.starts_with('-'))
                .map(|w| w.text.clone())
        }
        _ => first.text.contains('/').then(|| first.text.clone()),
    };
    let Some(script) = script else {
        return;
    };
    // From here on it is a file of this line. A shell gets `/dev/stdin` for its
    // name, another language gets `-`.
    let Some(text) = holds.get(script.trim_start_matches("./")) else {
        return;
    };
    let another = unwrap::speaks_another(name);
    match one.words.iter_mut().skip(at + 1).find(|w| w.text == script) {
        Some(file) if takes_one => *file = comes_in,
        Some(file) if another => *file = word("-"),
        _ => {
            // The first line says who reads it.
            let by = text.as_ref().and_then(|text| {
                let first = text.first()?.text.lines().next()?.strip_prefix("#!")?;
                let reads = |w: &&str| unwrap::speaks_another(w);
                first.split([' ', '/']).find(reads).map(str::to_string)
            });
            one.words[at] = if by.is_some() { word("-") } else { comes_in };
            one.words.insert(at, word(by.as_deref().unwrap_or("bash")));
        }
    }
    one.fed = text.clone().unwrap_or_default();
}

/// Notes in `holds` what the files hold after this command. `one` is the
/// command, and `hands_on` is the one before it if that is piped into it.
fn writes(
    one: &Command,
    hands_on: Option<&Command>,
    holds: &mut HashMap<String, Option<Vec<Fed>>>,
) {
    let said = || says(one, hands_on);
    for to in &one.redirects {
        let text = match to.append {
            false => said(),
            // What stood there before stays, and nobody knows it here.
            true => holds
                .get(&place(&to.target))
                .cloned()
                .flatten()
                .and_then(|mut there| {
                    there.extend(said()?);
                    Some(there)
                }),
        };
        holds.insert(place(&to.target), text);
    }
    match one.name() {
        Some("tee") => {
            for to in one.words[1..].iter().filter(|w| !w.text.starts_with('-')) {
                holds.insert(place(to), said());
            }
        }
        // It is the same under its new name.
        Some("cp" | "mv") => {
            let named: Vec<&Word> = one.words[1..]
                .iter()
                .filter(|w| !w.text.starts_with('-'))
                .collect();
            if let [from, to] = named[..] {
                if let Some(text) = holds.get(&place(from)).cloned() {
                    holds.insert(place(to), text);
                }
            }
        }
        _ => {}
    }
}

/// What a command prints, where that stands in the line.
///
/// Returns `None` when nobody can tell without running it. `hands_on` is the
/// command whose output comes in, which only `tee` needs.
fn says(one: &Command, hands_on: Option<&Command>) -> Option<Vec<Fed>> {
    let args = one.words.get(1..).unwrap_or_default();
    match one.name()? {
        "cat" | "tee" if !one.fed.is_empty() => Some(one.fed.clone()),
        "tee" => says(hands_on?, None),
        "echo" | "printf" => {
            let expands = args.iter().any(|w| w.expands);
            let from = usize::from(args.first().is_some_and(|w| w.text.starts_with('-')));
            let words: Vec<&str> = args[from..].iter().map(|w| w.text.as_str()).collect();
            let text = words.join(" ").replace("\\n", "\n");
            // "%s\n" puts the rest where nobody can tell from here.
            let plain = !text.contains('%') && !text.contains("$(") && !text.contains('`');
            plain.then(|| vec![Fed { text, expands }])
        }
        _ => None,
    }
}

// END OF FILE
