//! Changes that nobody has to be asked about, because all of it comes back or
//! was never theirs: what a job made for itself on the way, a program that
//! writes a file anew after it was copied, and a window that opens.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::super::engine::{Assistant, Session};
use super::super::safe::Cover;
use super::super::trash_notes;
use super::{texts_of, Job};
use crate::core::exec::lexer::{self, Command, Word};
use crate::core::exec::safety::{assess, Assessment, Risk};
use crate::core::exec::unwrap;
use crate::core::paths;
use crate::t;

/// Folders for what nobody keeps.
const FOR_A_WHILE: &[&str] = &["/tmp", "/var/tmp"];
const NOWHERE: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr"];

impl Assistant {
    /// The command without the steps that lose nobody anything. The rest is
    /// what a question would be about.
    pub(super) fn what_counts(&self, session: &Session, job: &Job, command: &str) -> String {
        let (cwd, home) = (self.cwd(session), &self.parts.home);
        let rest = without_leftovers(command, &cwd, home, job);
        let rest = rest.unwrap_or_else(|| command.to_string());
        trash_notes::without_spent_notes(&rest, &cwd, home).unwrap_or(rest)
    }

    /// A program that writes files anew, when all of them are copied first and
    /// it deletes none.
    pub(super) fn writes_over_copies(
        &self,
        session: &Session,
        command: &str,
        rating: &Assessment,
        cover: &Cover,
    ) -> bool {
        let grave = &rating.reasons[..rating.grave.min(rating.reasons.len())];
        let in_code = |why: &String| why == t!("safety.code_takes_files_away");
        if *cover != Cover::Copy || !grave.iter().all(in_code) {
            return false;
        }
        let targets = self.targets(&[command.to_string()], &self.cwd(session));
        targets.sure && !targets.wide && takes_only_its_own(command, &targets.all())
    }
}

/// Without each `rm` that only takes what this very job made. `None` when there
/// is no such step.
fn without_leftovers(command: &str, cwd: &Path, home: &Path, job: &Job) -> Option<String> {
    let since = job.since?;
    let script = lexer::parse(command).ok()?;
    if script.defines_function {
        return None;
    }
    // Something of theirs may have been put into it, now or before.
    let moves = |text: &str| {
        let mut words = text.split(|c: char| !c.is_alphanumeric());
        words.any(|word| ["mv", "move", "trash"].contains(&word)) || unwrap::may_move(text)
    };
    if moves(command) || job.ran.iter().any(|earlier| moves(earlier)) {
        return None;
    }
    let letters: Vec<char> = command.chars().collect();
    let (mut rest, mut found, mut here) = (String::new(), false, cwd.to_path_buf());
    for (nth, one) in script.commands.iter().enumerate() {
        let ends = script.commands.get(nth + 1);
        let ends = ends.map_or(letters.len(), |next| next.starts);
        if let [cd, to] = one.words.as_slice() {
            if cd.text == "cd" {
                here = the_place(to, &here, home)?;
            }
        }
        let own = |path: &PathBuf| is_its_own(path, home, since, &job.ran);
        let taken = taken_by_rm(one, &here, home);
        if taken.is_some_and(|all| all.iter().all(own)) {
            found = true;
            continue;
        }
        rest.extend(letters.get(one.starts..ends)?);
    }
    let rest = rest.trim_end_matches(|c: char| c.is_whitespace() || "&|;".contains(c));
    let rest = if rest.is_empty() { "true" } else { rest };
    // A half of something in brackets is no command.
    (found && lexer::parse(rest).is_ok()).then(|| rest.to_string())
}

/// All that a plain `rm` takes. `None` for everything else.
fn taken_by_rm(one: &Command, here: &Path, home: &Path) -> Option<Vec<PathBuf>> {
    let (first, args) = one.words.split_first()?;
    let quiet = one.redirects.iter().all(|to| is_nowhere(&to.target));
    if first.text != "rm" || first.expands || !quiet || one.piped_into || one.background {
        return None;
    }
    if !one.assignments.is_empty() || !one.fed.is_empty() {
        return None;
    }
    let (options, files): (Vec<&Word>, Vec<&Word>) =
        args.iter().partition(|word| word.text.starts_with('-'));
    let known = |word: &&Word| {
        ["--", "--force", "--recursive", "--verbose"].contains(&word.text.as_str())
            || !word.text.starts_with("--") && word.text[1..].chars().all(|c| "rRfvd".contains(c))
    };
    if files.is_empty() || !options.iter().all(known) {
        return None;
    }
    files
        .into_iter()
        .map(|word| the_place(word, here, home))
        .collect()
}

/// The one file that a word means. `None` for one that Bash could turn into
/// something else.
fn the_place(word: &Word, here: &Path, home: &Path) -> Option<PathBuf> {
    let text = ["~", "$HOME", "${HOME}"]
        .iter()
        .find_map(|start| {
            let rest = word.text.strip_prefix(start).filter(|_| word.expands)?;
            let whole = rest.is_empty() || rest.starts_with('/');
            whole.then(|| format!("{}{rest}", home.display()))
        })
        .unwrap_or_else(|| word.text.clone());
    if word.expands && text.contains(['*', '?', '[', '{', '$', '`', '~']) {
        return None;
    }
    let path = here.join(text);
    let folder = path.parent()?.canonicalize().ok()?;
    Some(folder.join(path.file_name()?))
}

fn is_for_a_while(path: &Path) -> bool {
    FOR_A_WHILE
        .iter()
        .any(|folder| path.starts_with(folder) && path != Path::new(folder))
}

/// It came to be since this job began, by a command of this job that names it.
/// What isn't there can only be made by this very command.
fn is_its_own(path: &Path, home: &Path, since: SystemTime, ran: &[String]) -> bool {
    if path.symlink_metadata().is_err() {
        return is_for_a_while(path) && !path.starts_with(home);
    }
    let name = path.file_name().and_then(|name| name.to_str());
    let named = name.is_some_and(|name| ran.iter().any(|earlier| earlier.contains(name)));
    named && all_new(path, since)
}

/// The day of birth goes along when something is moved, so older things in
/// there are seen.
fn all_new(path: &Path, since: SystemTime) -> bool {
    let Ok(about) = path.symlink_metadata() else {
        return false;
    };
    let is_new = about.created().is_ok_and(|born| born >= since);
    let inside = || match std::fs::read_dir(path) {
        Ok(all) => all.flatten().all(|one| all_new(&one.path(), since)),
        Err(_) => false,
    };
    is_new && (!about.is_dir() || inside())
}

/// Whether a program deletes nothing but what it made: `os.remove(tmp)`, where
/// `tmp` is the plain name of something that isn't there yet.
fn takes_only_its_own(command: &str, theirs: &[PathBuf]) -> bool {
    let mut left = String::new();
    let mut rest = command;
    while let Some((before, after)) = split_at_first(rest, &["os.remove(", "os.unlink("]) {
        let Some((what, after)) = after.split_once(')') else {
            return false;
        };
        let name = in_quotes(what).or_else(|| only_value_of(command, what.trim()));
        if !name.is_some_and(|name| is_new_to(&name, theirs)) {
            return false;
        }
        left.push_str(before);
        rest = after;
    }
    left.push_str(rest);
    // Both the one that moves and the one it lands on are copied.
    for moves in ["os.replace", "os.rename", "shutil.move"] {
        left = left.replace(moves, "");
    }
    !unwrap::may_take_away(&left)
}

fn split_at_first<'a>(text: &'a str, any: &[&str]) -> Option<(&'a str, &'a str)> {
    let found = any.iter().filter_map(|one| Some((text.find(one)?, one)));
    let (at, one) = found.min_by_key(|(at, _)| *at)?;
    Some((&text[..at], &text[at + one.len()..]))
}

fn in_quotes(text: &str) -> Option<String> {
    let text = text.trim();
    ['\'', '"'].iter().find_map(|mark| {
        let inside = text.strip_prefix(*mark)?.strip_suffix(*mark)?;
        (!inside.contains([*mark, '\\', '{'])).then(|| inside.to_string())
    })
}

/// `tmp='/tmp/new.txt'`, when that is the only place where it gets a value.
fn only_value_of(code: &str, name: &str) -> Option<String> {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    if name.is_empty() || !name.chars().all(is_name) {
        return None;
    }
    let places = code.match_indices(name).filter(|(at, _)| {
        let (before, after) = (&code[..*at], &code[at + name.len()..]);
        !before.ends_with(|c: char| is_name(c) || c == '.') && !after.starts_with(is_name)
    });
    let mut values = Vec::new();
    for (at, _) in places {
        let after = code[at + name.len()..].trim_start();
        // `for tmp in`, `as tmp` and `a, tmp = ...` give it one as well.
        if after.starts_with("in ") || code[..at].trim_end().ends_with(" as") {
            return None;
        }
        match after
            .strip_prefix('=')
            .filter(|rest| !rest.starts_with('='))
        {
            Some(value) => values.push(value.trim_start()),
            None if after.starts_with(',') && code[..at].ends_with(['\n', ';', ' ']) => {
                return None;
            }
            None => {}
        }
    }
    let [value] = values[..] else {
        return None;
    };
    let mark = value.chars().next().filter(|c| ['\'', '"'].contains(c))?;
    let ends = value[1..].find(mark)? + 2;
    let goes_on = value[ends..].trim_start_matches([' ', '\t']);
    let is_whole = goes_on.is_empty() || goes_on.starts_with(['\n', ';', '#']);
    in_quotes(&value[..ends]).filter(|_| is_whole)
}

fn is_new_to(name: &str, theirs: &[PathBuf]) -> bool {
    let path = Path::new(name);
    let beside = |one: &PathBuf| {
        one.file_name() == path.file_name()
            || one.with_file_name(name).exists()
            || one.join(name).exists()
    };
    let climbs = path.components().any(|part| part.as_os_str() == "..");
    let known = path.is_relative() || is_for_a_while(path);
    known
        && !climbs
        && !name.contains(['*', '?', '~'])
        && !path.exists()
        && !theirs.iter().any(beside)
}

fn is_nowhere(to: &Word) -> bool {
    NOWHERE.contains(&to.text.as_str())
}

/// Programs that show a file in a window, or have another one do it.
const OPENERS: &[&str] = &[
    "xdg-open",
    "gtk-launch",
    "gnome-open",
    "nautilus",
    "gio",
    "libreoffice",
    "soffice",
];
/// What takes orders in its words does more than open.
const TAKES_ORDERS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "python3",
    "python",
    "perl",
    "env",
    "setsid",
    "nohup",
    "gnome-terminal",
    "ptyxis",
    "xterm",
    "kgx",
];
/// Files that are programs, or start one.
const STARTS_SOMETHING: &[&str] = &[
    "desktop", "sh", "run", "py", "pl", "jar", "exe", "appimage", "deb", "service",
];
/// Which part of the office it opens, and nothing it should do there.
const PARTS_OF_AN_OFFICE: &[&str] = &[
    "--writer",
    "--calc",
    "--impress",
    "--draw",
    "--view",
    "--norestore",
    "--nologo",
];

/// Windows that open, with a file or a folder of this computer at most, and
/// besides that only looks. Nothing is changed by looking at a window.
/// `is_app` knows the programs that have one.
pub(super) fn only_opens(command: &str, is_app: &dyn Fn(&str) -> bool) -> bool {
    let Ok(script) = lexer::parse(command) else {
        return false;
    };
    let opens = |one: &Command| opens_a_window(one, is_app);
    let looks = |one: &Command| {
        one.redirects.iter().all(|to| is_nowhere(&to.target))
            && one.fed.is_empty()
            && !one.background
            && assess(&texts_of(&one.words)).risk == Risk::ReadOnly
    };
    let is_plain = script.substitutions.is_empty() && !script.defines_function;
    is_plain
        && script.commands.iter().any(opens)
        && script.commands.iter().all(|one| opens(one) || looks(one))
}

fn opens_a_window(one: &Command, is_app: &dyn Fn(&str) -> bool) -> bool {
    let mut words = one.words.as_slice();
    // These only let go of it, so that it stays open.
    while let [first, rest @ ..] = words {
        match ["setsid", "nohup"].contains(&first.text.as_str()) {
            true => words = rest,
            false => break,
        }
    }
    let Some((name, args)) = words.split_first() else {
        return false;
    };
    let name = name.text.as_str();
    let known = match name {
        "gio" => args.first().is_some_and(|verb| verb.text == "open"),
        name if TAKES_ORDERS.contains(&name) => false,
        name => OPENERS.contains(&name) || is_app(name),
    };
    let is_an_office = ["libreoffice", "soffice"].contains(&name);
    let plain = |arg: &Word| {
        let text = arg.text.to_lowercase();
        let ending = Path::new(&text).extension().and_then(|end| end.to_str());
        let part = is_an_office && PARTS_OF_AN_OFFICE.contains(&text.as_str());
        let depends = arg.expands && text.replace("$home", "").contains(['$', '`']);
        (part || !text.starts_with('-'))
            && !text.contains("://")
            && !depends
            && !ending.is_some_and(|end| STARTS_SOMETHING.contains(&end))
    };
    let notes = |to: &lexer::Redirect| {
        let path = paths::expand_home(&to.target.text);
        let new =
            !path.exists() && is_for_a_while(&path) && path.parent().is_some_and(Path::is_dir);
        is_nowhere(&to.target) || new && !to.target.expands
    };
    known
        && args.iter().all(plain)
        && one.redirects.iter().all(notes)
        && one.assignments.is_empty()
        && one.fed.is_empty()
        && !one.piped_into
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_takes_away_what_it_made() {
        let home = tempfile::tempdir().unwrap();
        let sums = home.path().join("sums.xlsx");
        std::fs::write(&sums, "x").unwrap();
        std::fs::write(home.path().join("other.txt"), "x").unwrap();
        for (code, fine) in [
            ("t='/tmp/new-sums.xlsx'\nshutil.copyfile(t,src); os.remove(t)", true),
            ("t='sums.tmp'; save(t); os.replace(t, p)", true),
            ("os.remove('sums.tmp')", true),
            ("import zipfile,os,shutil\np='sums.xlsx'; t='.sums.tmp'\nb=zipfile.ZipFile(t,'w',zipfile.ZIP_DEFLATED)\nfor i in a.infolist():\n    if i.filename=='word/document.xml': d=d.replace(b'Teh',b'The')\nshutil.copymode(p,t); os.replace(t,p)", true),
            ("os.remove('sums.xlsx')", false),
            ("p='sums.xlsx'\nos.remove(p)", false),
            ("t='sums.tmp'\nt='sums.xlsx'\nos.remove(t)", false),
            ("t='sums' + '.xlsx'\nos.remove(t)", false),
            ("t='a'\nfor t in all: os.remove(t)", false),
            ("t='a'\nt, u = b\nos.remove(t)", false),
            ("t='a'\nwith x as t: os.remove(t)", false),
            ("os.remove('other.txt')", false),
            ("os.remove(f'{x}')", false),
            ("os.remove('/etc/hosts')", false),
            ("os.remove('../x')", false),
            ("Path(p).unlink()", false),
            ("shutil.rmtree('a')", false),
            ("subprocess.run(['rm', 'a'])", false),
        ] {
            let there = std::slice::from_ref(&sums);
            assert_eq!(takes_only_its_own(code, there), fine, "{code}");
        }
    }

    #[test]
    fn what_opens_a_window_and_nothing_more() {
        let is_app = |name: &str| name == "loupe";
        for (command, fine) in [
            ("xdg-open ~/Pictures/a.jpg", true),
            (
                "ls ~/x; (setsid gio open ~/a.txt 2>&1 | head -5); sleep 2; ps -eo args",
                true,
            ),
            (
                "(setsid libreoffice --writer ~/a.odt >/tmp/no-such-log 2>&1 &); sleep 1",
                true,
            ),
            ("nohup loupe a.jpg >/dev/null 2>&1 &", true),
            (
                "which gio; gio mime image/jpeg; gio open a.jpg; echo \"exit $?\"",
                true,
            ),
            ("ls", false),
            ("libreoffice --headless --convert-to pdf a.odt", false),
            ("libreoffice macro:///a.b.c", false),
            ("loupe a.jpg > ~/b.jpg", false),
            ("xdg-open https://example.com", false),
            ("gio open a.jpg; rm a.jpg", false),
            ("gio open a.jpg | sh", false),
            ("gio open \"$x\"", false),
            ("gio open $(rm a)", false),
            ("gio open ~/a.desktop", false),
            ("gio trash a.jpg", false),
            ("setsid bash a", false),
        ] {
            assert_eq!(only_opens(command, &is_app), fine, "{command}");
        }
    }

    #[test]
    fn only_what_the_job_made_goes_without_a_word() {
        let place = tempfile::tempdir_in("/tmp").unwrap();
        // Theirs, also where that is a folder for a while.
        let home = tempfile::tempdir_in("/tmp").unwrap();
        let at = place.path().display().to_string();
        std::fs::write(place.path().join("before"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut job = Job::by_tools("", false);
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(place.path().join("since"), "x").unwrap();
        std::fs::write(place.path().join("unnamed"), "x").unwrap();
        job.ran = vec![format!("sort a > {at}/since; cat {at}/before")];
        let rest = |command: &str, job: &Job| {
            let command = command.replace("{AT}", &at);
            without_leftovers(&command, home.path(), home.path(), job)
        };
        for (command, left) in [
            ("ls; rm {AT}/since", Some("ls")),
            (
                "ls && rm -f {AT}/since {AT}/none 2>/dev/null; wc a",
                Some("ls && wc a"),
            ),
            ("cd {AT} && rm -rf since", Some("cd {AT}")),
            ("rm {AT}/none", Some("true")),
            ("rm {AT}/before", None),
            ("rm {AT}/unnamed", None),
            ("rm {AT}/since {AT}/before", None),
            ("rm -r {AT}", None),
            ("rm {AT}/*", None),
            ("rm none", None),
            ("mv a {AT}/none; rm {AT}/none", None),
            ("x={AT}/before; rm $x", None),
        ] {
            let left = left.map(|left| left.replace("{AT}", &at));
            assert_eq!(rest(command, &job), left, "{command}");
        }
        job.ran.push(format!("mv ~/a {at}/since"));
        assert_eq!(rest("rm {AT}/since", &job), None);
    }
}
