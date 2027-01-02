//! Where the thing is that a command names.
//!
//! Someone who types `ls Documents` means the Documents they have, wherever
//! they happen to be. So when a name isn't in the current folder, I look for
//! it: in their own folder first, then deeper, then on what is plugged in. To
//! look at it I just go there and say where that was. Before anything changes,
//! the whole place is shown and they say yes.
//!
//! Only for one command as it was typed. A script runs as it is written:
//! guessing inside it could hit the wrong files.

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use super::{bash_or_talk, diagnose};
use crate::core::exec::journal::Record;
use crate::core::exec::lexer;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::Outcome;
use crate::core::exec::safety::{self, Risk};
use crate::core::exec::unwrap::{self, ForShell};
use crate::core::files::find::{self, Query};
use crate::core::paths;
use crate::t;
use std::path::{Path, PathBuf};

/// More than this is no choice any more.
const MOST: usize = 5;

/// Everything with exactly this name, the nearest to the home folder first.
/// "taxes/2024" has to be in a folder "taxes". Nothing is told of the `closed`
/// folders, where he may not look.
pub(super) fn named(
    name: &str,
    home: &Path,
    others: &[PathBuf],
    closed: &[PathBuf],
) -> Vec<PathBuf> {
    let wanted = Path::new(name.trim_end_matches('/'));
    let Some(last) = wanted.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    if name.starts_with("..") || last.starts_with('.') || last.contains(['*', '?', '$']) {
        return Vec::new();
    }
    let parts: Vec<String> = wanted
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .filter(|part| part != ".")
        .collect();
    let fits = |path: &Path| {
        let theirs: Vec<String> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        theirs.ends_with(&parts)
    };
    let query = Query {
        words: vec![last],
        ..Query::default()
    };
    let mut found: Vec<PathBuf> = Vec::new();
    for place in std::iter::once(home).chain(others.iter().map(PathBuf::as_path)) {
        let hits = find::first_outside(place, std::slice::from_ref(&query), 300, closed);
        let mut here: Vec<PathBuf> = hits
            .into_iter()
            .map(|hit| hit.path)
            .filter(|path| fits(path))
            .collect();
        here.sort_by_key(|path| (path.components().count(), path.clone()));
        found.extend(here);
        if !found.is_empty() {
            break;
        }
    }
    // Written the same way beats another case.
    let exact = |path: &PathBuf| path.ends_with(wanted);
    if found.iter().any(exact) {
        found.retain(exact);
    }
    found
}

/// Those that lie closest: one in the home folder itself wins over one deep
/// inside it.
fn nearest(found: &[PathBuf]) -> Vec<PathBuf> {
    let depth = |path: &PathBuf| path.components().count();
    let least = found.iter().map(depth).min();
    found
        .iter()
        .filter(|path| Some(depth(path)) == least)
        .cloned()
        .collect()
}

/// "in your home folder", "in Documents".
pub(super) fn place_in_words(path: &Path, home: &Path) -> String {
    match path.parent() {
        Some(parent) if parent == home => "in your home folder".into(),
        Some(parent) if parent.parent() == Some(home) => {
            let name = parent.file_name().unwrap_or_default().to_string_lossy();
            format!("in {name}, in your home folder")
        }
        Some(parent) => format!("in {}", paths::friendly(parent)),
        None => "at the top".into(),
    }
}

fn where_they_are(here: &Path, home: &Path) -> String {
    match here == home {
        true => "right in your home folder".into(),
        false => format!("in {}", paths::friendly(here)),
    }
}

/// One command by itself, and not a line with more in it.
fn is_one_command(command: &str) -> bool {
    !command.trim().contains('\n')
        && lexer::parse(command).is_ok_and(|script| {
            script.commands.len() == 1
                && script.substitutions.is_empty()
                && script.commands[0].redirects.is_empty()
        })
}

/// What the desktop hangs up when something is plugged in or shared.
fn plugged_in() -> Vec<PathBuf> {
    let inside = |folder: PathBuf| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect::<Vec<_>>()
    };
    let user = std::env::var("USER").unwrap_or_default();
    let mut all = inside(Path::new("/media").join(user));
    all.extend(inside("/mnt".into()));
    all
}

/// The first thing that a command needs and that isn't in this folder.
fn missing_from(command: &str, here: &Path) -> Option<String> {
    let script = lexer::parse(command).ok()?;
    let [one] = script.commands.as_slice() else {
        return None;
    };
    // A password for something that can't work is one too many.
    let by_root = one.name()? == "sudo";
    let name = match by_root {
        true => one.words.get(1)?.text.as_str(),
        false => one.name()?,
    };
    let words: Vec<_> = one.words.iter().skip(1 + usize::from(by_root)).collect();
    let things: Vec<_> = words
        .iter()
        .filter(|w| !w.text.starts_with('-') && !w.expands)
        .collect();
    let says = |what: &str| words.first().is_some_and(|w| w.text == what);
    let mut file = Vec::new();
    let things = match name {
        "rm" | "rmdir" | "unlink" => things.as_slice(),
        // The last one is where it goes, and may be new.
        "mv" | "cp" => things.split_last().map(|(_, rest)| rest)?,
        // "600" or "sam:sam" comes first.
        "chmod" | "chown" | "chgrp" => things.get(1..)?,
        "dpkg" if says("-i") || says("--install") => things.as_slice(),
        "tar" if words.first().is_some_and(|w| unpacks(&w.text)) => {
            // "xf" has no line in front of it.
            let flags = usize::from(!words[0].text.starts_with('-'));
            things.get(flags..=flags)?
        }
        "tar" => return None,
        "unzip" => things.get(..1)?,
        // Only a script by its name. A line after "-c" is no file.
        "bash" | "sh" | "dash" | "zsh" => {
            match unwrap::for_a_shell(name, &one.words[1 + usize::from(by_root)..]) {
                ForShell::File(script) => file.extend(things.iter().find(|w| **w == &script)),
                _ => return None,
            }
            file.as_slice()
        }
        "python3" if words.first().is_some_and(|w| !w.text.starts_with('-')) => things.get(..1)?,
        // Only what the person themselves couldn't read is behind a password.
        "cat" | "less" | "head" | "tail" | "nano" if !by_root => return None,
        "cat" | "less" => things.as_slice(),
        _ => return None,
    };
    let forced = words.iter().any(|w| w.text == "-f" || w.text == "-rf");
    things
        .iter()
        .map(|w| w.text.as_str())
        // In a folder that is closed to them nobody can tell.
        .find(|name| {
            let there = here.join(name).symlink_metadata();
            there.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
        // `bash <(curl x)`: a name that Bash makes when it runs.
        .filter(|name| !forced && !name.starts_with("/dev/"))
        .map(str::to_string)
}

/// "xf", "-xzvf": what it reads stands right behind.
fn unpacks(flags: &str) -> bool {
    let flags = flags.trim_start_matches('-');
    flags.contains('x') && flags.ends_with('f') && flags.chars().all(char::is_alphabetic)
}

impl Assistant {
    /// A change to something that isn't here would only fail. So it is looked
    /// for before anyone is asked, and nothing runs.
    pub(super) fn look_before_a_change(
        &mut self,
        session: &mut Session,
        command: &str,
    ) -> Option<Reply> {
        let here = self.cwd(session);
        let name = missing_from(command, &here)?;
        let record = Record::new(
            command,
            &here,
            &Outcome {
                exit_code: Some(1),
                stderr: format!("'{name}': No such file or directory"),
                ..Outcome::default()
            },
        );
        if let Some(reply) = self.find_it_and_go_on(session, &record) {
            return Some(reply);
        }
        // A whole path says itself where it would be, and a slip in it is seen.
        let found = self.diagnose(&record)?;
        let by_hand = ["rm", "rmdir", "unlink"];
        let deletes = command.split_whitespace().any(|w| by_hand.contains(&w));
        if (!Path::new(&name).is_absolute() || deletes) && found.fix.is_none() {
            return None;
        }
        match self.put_right(session, command, &found) {
            Some(reply) => Some(reply),
            None => Some(self.offer_fix(session, found)),
        }
    }

    /// A command failed because something it names isn't here. `None` when
    /// this isn't about a name, or it is nowhere.
    pub(super) fn find_it_and_go_on(
        &mut self,
        session: &mut Session,
        record: &Record,
    ) -> Option<Reply> {
        let command = record.command.as_str();
        let name = diagnose::missing_name(record)?;
        let here = PathBuf::from(&record.cwd);
        if session.looked_for || Path::new(&name).is_absolute() || !is_one_command(command) {
            return None;
        }
        let home = self.parts.home.clone();
        let found: Vec<PathBuf> = named(&name, &home, &plugged_in(), &self.closed_ones())
            .into_iter()
            .filter(|path| !path.starts_with(here.join(&name)))
            .collect();
        let rating = safety::assess(command);
        let looks = rating.risk == Risk::ReadOnly && !rating.unsure;
        let choice = match looks {
            true => nearest(&found),
            // Before a change, every one with that name counts.
            false => found.clone(),
        };
        session.looked_for = true;
        let there = |path: &Path| self.with_the_place(command, &name, path, &here, looks);
        match choice.as_slice() {
            // A slip in the name comes first.
            [] if self.diagnose(record).is_some_and(|d| d.fix.is_some()) => None,
            [] if self.has_tools() && bash_or_talk::could_be_said(command) => {
                Some(self.straight_to_the_ai(session, command, &mut |_| {}))
            }
            [] if here == home => Some(Reply::sorry(t!(
                "whereabouts.theres_no_here_and_i_didnt",
                name = name
            ))),
            [] => Some(Reply::sorry(t!(
                "whereabouts.theres_no_in_and_i_didnt",
                name = name,
                here = paths::friendly(&here)
            ))),
            [one] => {
                let line = there(one);
                let place = place_in_words(one, &home);
                let mut plan = Plan::new(t!("whereabouts.run_this_command"), vec![line.clone()]);
                plan.typed = true;
                if looks {
                    plan.instead_of = Some(command.to_string());
                    let mut reply = self.run_plan(session, &plan, &mut |_| {});
                    if reply.ok && !line.trim_start().starts_with("cd ") {
                        let what = one.file_name().unwrap_or_default().to_string_lossy();
                        reply.text = match reply.details.as_deref().unwrap_or_default() {
                            "" => t!("whereabouts.is_empty", what = what, place = place),
                            _ => t!("whereabouts.heres", what = what, place = place),
                        };
                    }
                    reply.ran = Some(line);
                    return Some(reply);
                }
                let found = t!(
                    "whereabouts.theres_no_but_i_found_one",
                    name = name,
                    home = where_they_are(&here, &home),
                    one = paths::friendly(one)
                );
                if rating.is_destructive() {
                    let mut reply = self.propose(session, plan, &mut |_| {});
                    reply.text = format!("{found} {}", reply.text);
                    return Some(reply);
                }
                session.pending = Some(Pending::Plan(plan));
                Some(
                    Reply::ask(t!("whereabouts.is_that_the_one", found = found), "yes")
                        .details(line),
                )
            }
            several => {
                let more = several.len() > MOST;
                let mut reply = Reply::ask_back(t!(
                    "whereabouts.theres_no_but_there_elsewhere_which",
                    name = name,
                    home = where_they_are(&here, &home),
                    several = match more {
                        true => "are many".to_string(),
                        false => format!("are {}", several.len()),
                    }
                ));
                for path in several.iter().take(MOST) {
                    reply = reply.choice(paths::friendly(path), format!("$ {}", there(path)));
                }
                Some(reply)
            }
        }
    }

    /// The command with the whole place in it. When the thing to move had to
    /// be looked for, so has the folder it goes to.
    fn with_the_place(
        &self,
        command: &str,
        name: &str,
        path: &Path,
        here: &Path,
        looks: bool,
    ) -> String {
        let mut line = diagnose::replace_word(command, name, &in_short(path));
        if looks {
            return line;
        }
        let Ok(script) = lexer::parse(command) else {
            return line;
        };
        let words = &script.commands[0].words;
        let moves = matches!(script.commands[0].name(), Some("mv" | "cp"));
        if let (true, Some(to)) = (moves && words.len() > 2, words.last()) {
            let to = to.text.as_str();
            let is_name = !to.starts_with(['/', '~', '.']) && to != name;
            if is_name && !here.join(to).exists() {
                let folders: Vec<PathBuf> = named(to, &self.parts.home, &[], &self.closed_ones())
                    .into_iter()
                    .filter(|p| p.is_dir())
                    .collect();
                if let [folder] = nearest(&folders).as_slice() {
                    line = diagnose::replace_word(&line, to, &in_short(folder));
                }
            }
        }
        line
    }
}

/// "~/Documents/plan.txt", so that Bash still finds it.
fn in_short(path: &Path) -> String {
    let shown = paths::friendly(path);
    match shown.strip_prefix("~/") {
        Some(rest) => format!("~/{}", quote(rest)),
        None => quote(&path.to_string_lossy()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cant_work_is_seen_before_the_password() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("here.deb"), "").unwrap();
        for (command, missing) in [
            ("sudo cp notes.txt /etc/notes.txt", Some("notes.txt")),
            ("sudo cp here.deb /opt/", None),
            ("sudo dpkg -i gone.deb", Some("gone.deb")),
            ("sudo dpkg -i here.deb", None),
            ("sudo dpkg --configure -a", None),
            ("sudo tar xzf gone.tgz -C /opt", Some("gone.tgz")),
            ("sudo tar -xf gone.tar", Some("gone.tar")),
            ("sudo tar czf new.tgz here.deb", None),
            ("sudo bash /nowhere/setup.sh", Some("/nowhere/setup.sh")),
            ("sudo cat /nowhere/log", Some("/nowhere/log")),
            ("sudo rm -f gone", None),
            ("sudo mv *.deb /opt", None),
            ("sudo apt update", None),
        ] {
            let found = missing_from(command, dir.path());
            assert_eq!(found.as_deref(), missing, "{command}");
        }
    }

    #[test]
    fn finds_what_is_meant() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for file in [
            "Documents/plan.txt",
            "Documents/boat/plan.txt",
            "Documents/boat/sails.md",
            "Pictures/boat/a.jpg",
            "seeds.csv",
            "Garden/seeds.csv",
        ] {
            let at = home.join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, "x").unwrap();
        }
        let get = |name: &str| -> Vec<String> {
            named(name, &home, &[], &[])
                .iter()
                .map(|p| p.strip_prefix(&home).unwrap().display().to_string())
                .collect()
        };
        assert_eq!(get("Documents"), ["Documents"]);
        assert_eq!(get("documents"), ["Documents"]);
        assert_eq!(get("boat/plan.txt"), ["Documents/boat/plan.txt"]);
        assert_eq!(get("boat"), ["Documents/boat", "Pictures/boat"]);
        assert_eq!(get("seeds.csv"), ["seeds.csv", "Garden/seeds.csv"]);
        assert_eq!(nearest(&named("seeds.csv", &home, &[], &[])).len(), 1);
        assert!(get("nothing.txt").is_empty() && get("../x").is_empty());
        assert!(
            is_one_command("mv a b") && !is_one_command("cat a | wc") && !is_one_command("a\nb")
        );
    }
}
