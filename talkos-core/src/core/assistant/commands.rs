// ============================================================================
// File: talkos-core/src/core/assistant/commands.rs
// Module: List of Commands (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The list of commands: what ran through TalkOS and, for whoever allows it,
// what ran in an ordinary terminal.
//
//   - Why not a model: "What were my last commands?" has a true answer on
//     this computer, or none. A language model has neither, and makes up
//     something that sounds likely. So every question about what ran is
//     answered from the list or with "I have no record of that".
//   - Their choice: an ordinary terminal is only seen after a yes, for good
//     or until the next login. What is seen for one login stays in memory,
//     and is only written down if a yes for good follows.
//   - How it fits in: `understand` reads the sentence and `commands` does
//     what was asked. The service hands in what ran in a terminal through
//     `saw`. The list itself is the journal in core/exec.
// ============================================================================

use crate::t;
use chrono::{Local, NaiveDate, TimeZone};
use std::path::PathBuf;

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use super::said_at;
use crate::core::exec::journal::{Place, Record};
use crate::core::paths;
use crate::core::settings::Keep;
use crate::core::text::shorten;

// ============================================================================
// Public API: What Can Be Asked
// ============================================================================

/// Seeing what runs in an ordinary terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum See {
    Always,
    /// Until the next login. What is seen stays in memory, and is only written
    /// down if a yes for good follows.
    ThisTime,
    Never,
}

/// What someone wants with the list of commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    See(See),
    /// How long the list may get.
    Keep(Keep),
    List(Which),
    /// "Did I run the update?", "when did I last run docker?"
    Ran(String),
    /// Empty the list.
    Delete,
}

impl Wish {
    /// Returns whether it changes something about the list, and doesn't only show
    /// it.
    pub(super) fn changes(&self) -> bool {
        matches!(self, Wish::Keep(_) | Wish::Delete | Wish::See(_))
    }
}

/// Which commands a question is about. Each field narrows it down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Which {
    most: Option<usize>,
    only_failed: bool,
    only_in_the_terminal: bool,
    day: Option<Day>,
}

/// The day that a question is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Day {
    Today,
    Yesterday,
}

/// How many are shown when nobody says how many.
const SHOWN: usize = 10;
/// However many are asked for, this is the most that are shown.
const LONGEST: usize = 100;

/// Reads a number as people write it: "20", "2,000", "2k", "fifty". Returns
/// None for any other word.
///
/// A point is read like the comma, as some countries write 2.000 for two
/// thousand.
pub(super) fn number(word: &str) -> Option<u32> {
    let digits = word.replace([',', '.'], "");
    if let Some(thousands) = digits.strip_suffix('k') {
        return thousands.parse::<u32>().ok()?.checked_mul(1000);
    }
    digits.parse().ok().or(match word {
        "one" => Some(1),
        "two" | "couple" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        "twenty" => Some(20),
        "fifty" => Some(50),
        "hundred" => Some(100),
        "thousand" => Some(1000),
        _ => None,
    })
}

// ============================================================================
// Internal Helpers: Reading the Sentence
// ============================================================================

/// Reads what someone wants with the list of commands. Returns None if `text`
/// is about something else, so that other parts can take it.
///
/// The checks go from sure signs to weak ones: did it run, words that mean
/// another subject, seeing the terminal, how long the list gets, emptying it,
/// and last a question for the list.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("command line", "terminal");
    let history = low.contains("terminal history");
    if low.contains("smart terminal") && !history || text.trim_start().starts_with('$') {
        return None;
    }
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !"',.".contains(c))
        .map(|w| w.trim_matches(['\'', ',', '.']))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 16 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));

    let terminal = has(&["terminal", "terminals", "bash", "shell", "console"]);
    let several = has(&["commands", "cmds"]);
    let commands = several || has(&["command", "cmd"]);
    let history = has(&["history"]) && (terminal || commands);
    // "Did I run docker?" names the thing and no terminal.
    if let Some(ran) = asked_if_it_ran(&words) {
        return Some(Wish::Ran(ran));
    }
    if !terminal && !commands {
        return None;
    }
    // About a file, somebody else's list, or a thing to explain or do.
    if has(&[
        "file",
        "explain",
        "mean",
        "means",
        "fix",
        "why",
        "wrong",
        "rerun",
        "repeat",
        "redo",
        "undo",
        "copy",
        "paste",
        "teach",
        "learn",
        "write",
        "open",
        "close",
        "font",
        "color",
        "background",
    ]) || said(&[
        "run it",
        "run that",
        "you ran",
        "you run",
        "did you",
        "what does",
    ]) {
        return None;
    }
    let first = words[0];
    let asks = [
        "what", "which", "how", "can", "could", "do", "does", "did", "is", "are", "who", "where",
        "when", "what's", "whats",
    ]
    .contains(&first);
    let refuses = has(&["stop", "don't", "dont", "never", "no", "quit", "not", "off"]);
    let mine = has(&["i", "my", "me", "we", "our", "i've", "ive"]);

    if let Some(see) = sees(&words, &low, terminal, asks, refuses) {
        return Some(Wish::See(see));
    }
    let endless = said(&["no limit", "without limit"])
        || has(&[
            "unlimited",
            "infinite",
            "infinity",
            "endless",
            "forever",
            "every",
            "all",
        ]);
    let count = words.iter().find_map(|w| number(w));
    let sets = has(&[
        "keep", "remember", "store", "save", "hold", "limit", "set", "change", "increase", "lower",
        "raise", "reduce", "make",
    ]);
    if sets && !asks && (several || history) {
        // "Don't keep my commands" is about seeing them, and no number for the
        // list.
        if refuses && !endless {
            return Some(Wish::See(See::Never));
        }
        return match count {
            Some(0) => None,
            Some(n) => Some(Wish::Keep(Keep::Newest(n))),
            None if endless => Some(Wish::Keep(Keep::NoLimit)),
            None => None,
        };
    }
    let deletes = has(&[
        "delete", "clear", "wipe", "erase", "forget", "remove", "empty",
    ]);
    if deletes {
        // The whole list has to be meant. "Delete that command" is about one of
        // them, and nothing here takes a single one out.
        let whole = history
            || several
                && !has(&["last", "latest", "that", "this"])
                && (mine || endless || has(&["the"]));
        return (whole && !asks && !refuses && count.is_none()).then_some(Wish::Delete);
    }
    let lately = history
        || has(&[
            "last",
            "latest",
            "recent",
            "recently",
            "previous",
            "newest",
            "just",
            "lately",
            "earlier",
            "today",
            "yesterday",
            "past",
        ]);
    let failed = has(&["failed", "fail", "failing", "broke"]);
    let ran = has(&[
        "ran", "run", "typed", "type", "entered", "executed", "used", "running", "typing", "done",
        "did",
    ]);
    let looks = asks && !["how", "can", "could", "is", "are", "who", "where"].contains(&first)
        || [
            "show", "list", "tell", "give", "see", "my", "last", "recent", "latest", "all",
        ]
        .contains(&first)
        || history && words.len() <= 3;
    // Three ways to mean what ran: lately, by the person, or what failed.
    let about_them = lately && (several || history || commands && !has(&["a"]))
        || ran && mine
        || failed && several;
    if !looks || !about_them || !(mine || lately || failed) || refuses {
        return None;
    }
    let one = commands && !several && !history;
    Some(Wish::List(Which {
        most: count.map(|n| n as usize).or(one.then_some(1)),
        only_failed: failed,
        only_in_the_terminal: terminal,
        day: if has(&["today"]) {
            Some(Day::Today)
        } else if has(&["yesterday"]) {
            Some(Day::Yesterday)
        } else {
            None
        },
    }))
}

/// Reads whether the terminal may be seen: "watch my terminal", "you can always
/// see my terminal", "never look at it".
///
/// `words` and `low` are the same sentence, as words and as a whole. `terminal`,
/// `asks` and `refuses` say what the caller found in it: a word for the
/// terminal, a question, and a no. Returns None if nothing was decided.
fn sees(words: &[&str], low: &str, terminal: bool, asks: bool, refuses: bool) -> Option<See> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let follows = has(&[
        "watch",
        "watching",
        "track",
        "tracking",
        "monitor",
        "monitoring",
        "record",
        "recording",
        "follow",
        "following",
        "spy",
        "spying",
        "log",
        "logging",
    ]);
    let looks = has(&[
        "see", "seeing", "look", "looking", "read", "reading", "access", "peek",
    ]);
    let subject = terminal || follows && has(&["commands"]);
    if !subject || !(follows || looks) || asks {
        return None;
    }
    if refuses {
        return Some(See::Never);
    }
    let once = said(&[
        "this time",
        "this once",
        "just once",
        "only once",
        "for now",
        "just now",
        "just today",
        "this session",
        "until i log out",
    ]);
    let allows = has(&[
        "allow",
        "allowed",
        "let",
        "always",
        "may",
        "yes",
        "start",
        "permission",
    ]) || said(&["you can", "from now on", "it's ok", "it's fine"]);
    if once {
        return Some(See::ThisTime);
    }
    (allows
        || follows
            && [
                "watch", "track", "monitor", "record", "follow", "log", "please",
            ]
            .contains(&words[0]))
    .then_some(See::Always)
}

/// Reads "did I run apt update?" and "when did I last run docker?". Returns what
/// it is about, such as "apt update", or None if it is no such question.
fn asked_if_it_ran(words: &[&str]) -> Option<String> {
    let rest = words
        .strip_prefix(&["when", "did", "i"])
        .or_else(|| words.strip_prefix(&["did", "i"]))
        .or_else(|| words.strip_prefix(&["have", "i"]))?;
    let mut rest = rest
        .iter()
        .copied()
        .skip_while(|w| ["last", "just", "already", "ever", "really", "even"].contains(w));
    if !["run", "ran", "type", "typed", "execute", "executed"].contains(&rest.next()?) {
        return None;
    }
    let what: Vec<&str> = rest
        .filter(|w| {
            ![
                "the",
                "a",
                "an",
                "any",
                "last",
                "before",
                "already",
                "today",
                "yesterday",
                "yet",
                "in",
                "my",
                "terminal",
                "command",
                "commands",
                "lately",
                "recently",
            ]
            .contains(w)
        })
        .collect();
    (!what.is_empty() && !["out", "into", "away"].contains(&what[0])).then(|| what.join(" "))
}

/// Reads an answer to the question whether I can see their terminal. None if
/// `text` is no clear answer.
pub(super) fn answer(text: &str) -> Option<See> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let bare: String = low
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    match bare
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .as_str()
    {
        "yes" | "always" | "yes always" | "sure" | "ok" | "okay" | "yeah" | "yep"
        | "yes please" | "yes you can" | "1" => Some(See::Always),
        "just this time"
        | "this time"
        | "just this once"
        | "once"
        | "only this time"
        | "yes just this time"
        | "only once"
        | "until i log out"
        | "yes until i log out"
        | "2" => Some(See::ThisTime),
        "no" | "never" | "no never" | "nope" | "no thanks" | "no thank you" | "nah" | "3" => {
            Some(See::Never)
        }
        _ => None,
    }
}

// ============================================================================
// Integration Points: Seeing the Terminal
// ============================================================================

/// Returns the path of the file that allows it "just this time". While the file
/// is there, terminals may be seen until the next login: it is in the folder
/// that is emptied then.
fn this_time_file() -> PathBuf {
    paths::socket_path().with_extension("sees-terminal")
}

/// Returns whether terminals may be seen right now, for whoever has no
/// assistant. `always` is the setting that was saved.
pub fn terminal_may_be_seen(always: bool) -> bool {
    always || this_time_file().exists()
}

/// Returns the sentence that asks for exactly this many.
pub(super) fn keep_in_words(keep: Keep) -> String {
    match keep {
        Keep::Newest(most) => format!("keep my last {most} commands"),
        Keep::NoLimit => "keep all my commands".to_string(),
    }
}

/// Ends "just this time" by deleting its file. Called when the service starts,
/// and when the answer changes.
pub fn this_time_is_over() {
    let _ = std::fs::remove_file(this_time_file());
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Takes in a command that ended in one of the user's terminals.
    ///
    /// With a yes for good it goes on the list on disk. With "just this time" it
    /// stays in memory, at most as many as the list may have. Without a yes it is
    /// dropped.
    pub fn saw(&mut self, record: Record) {
        let record = record.in_a_terminal();
        if self.settings.terminal.watch {
            self.parts.journal.append(&record);
            return;
        }
        if !terminal_may_be_seen(false) {
            return;
        }
        self.seen.push_back(record);
        if let Keep::Newest(most) = self.settings.terminal.keep {
            let extra = self.seen.len().saturating_sub(most as usize);
            self.seen.drain(..extra);
        }
    }

    /// Puts a program on the list that had the window for itself and has ended.
    pub fn had_the_window(&mut self, record: &Record) {
        self.parts.journal.append(record);
    }

    /// Everything on the list, oldest first.
    pub(super) fn commands_that_ran(&self) -> Vec<Record> {
        let mut all = self.parts.journal.read();
        all.extend(self.seen.iter().cloned());
        all.sort_by_key(|record| record.time_utc_ms);
        all
    }

    /// Returns whether terminals may be seen now, for good or just this time.
    pub(super) fn sees_the_terminal(&self) -> bool {
        terminal_may_be_seen(self.settings.terminal.watch)
    }

    /// Returns what they chose about their terminal, or None until there is an
    /// answer.
    pub(super) fn how_it_sees_the_terminal(&self) -> Option<See> {
        let set = &self.settings.terminal;
        match (set.watch, terminal_may_be_seen(false)) {
            (true, _) => Some(See::Always),
            (false, true) => Some(See::ThisTime),
            (false, false) => set.asked.then_some(See::Never),
        }
    }

    /// Returns whether to ask to see their terminal: only until there is an answer.
    pub(super) fn may_ask_for_the_terminal(&self) -> bool {
        !self.settings.terminal.asked && !self.sees_the_terminal()
    }

    /// Adds the question itself to `reply`, after whatever was said before it, and
    /// waits for the answer in `session`.
    pub(super) fn ask_for_the_terminal(&self, session: &mut Session, reply: Reply) -> Reply {
        session.pending = Some(Pending::SeeTerminal);
        let mut reply = reply;
        if !reply.text.is_empty() {
            reply.text.push(' ');
        }
        reply.text.push_str(t!("commands.may_i_see_it"));
        reply.choices.clear();
        reply.asks = true;
        reply
            .choice(t!("commands.yes_always"), "always see my terminal")
            .choice(
                t!("commands.just_this_time"),
                "see my terminal just this time",
            )
            .choice(t!("commands.never"), "never look at my terminal")
    }

    /// Carries out one understood wish and returns the answer. Emptying the
    /// list asks first.
    pub(super) fn commands(&mut self, session: &mut Session, wish: Wish) -> Reply {
        match wish {
            Wish::See(see) => self.see_the_terminal(see),
            Wish::Keep(keep) => self.ask_to_keep(session, keep),
            Wish::List(which) => self.list_commands(session, which),
            Wish::Ran(what) => self.did_it_run(session, &what),
            Wish::Delete => {
                let count = self.commands_that_ran().len();
                if count == 0 {
                    return Reply::say(t!("commands.theres_no_command_on_my_list"));
                }
                session.pending = Some(Pending::Commands(None));
                Reply::ask(
                    t!(
                        "commands.that_deletes_from_my_list_for",
                        count = commands_in_words(count)
                    ),
                    "yes",
                )
            }
        }
    }

    /// Saves whether the terminal may be seen and says so.
    ///
    /// A yes for good writes down what was only in memory until now. A no also
    /// deletes everything on the list that came from a terminal.
    pub(super) fn see_the_terminal(&mut self, see: See) -> Reply {
        let was_on = self.sees_the_terminal();
        let mut settings = self.settings.clone();
        settings.terminal.watch = see == See::Always;
        settings.terminal.asked = see != See::ThisTime || settings.terminal.asked;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("commands.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        let keep = self.settings.terminal.keep;
        match see {
            See::Always => {
                this_time_is_over();
                for record in std::mem::take(&mut self.seen) {
                    self.parts.journal.append(&record);
                }
                Reply::say(t!("commands.from_now_on_i_see_what", keep = keep))
            }
            See::ThisTime => {
                if let Err(e) = std::fs::write(this_time_file(), "") {
                    return Reply::sorry(t!("commands.i_couldnt_do_that", e = e));
                }
                Reply::say(t!("commands.i_see_what_runs_in_terminals"))
            }
            See::Never => {
                this_time_is_over();
                let seen = self.seen.len();
                self.seen.clear();
                let gone = match self.parts.journal.forget(Some(Place::Terminal)) {
                    Ok(gone) => gone + seen,
                    Err(e) => {
                        return Reply::sorry(t!("commands.im_not_looking_at_your_terminals", e = e))
                    }
                };
                let mut text = match was_on || gone > 0 {
                    true => t!("commands.im_not_looking_at_your_terminals_2").to_string(),
                    false => t!("commands.okay_i_wont_look_at_your").to_string(),
                };
                match gone {
                    0 => text.push('.'),
                    1 => text.push_str(t!("commands.and_the_command_i_had_from")),
                    n => text.push_str(&t!("commands.and_the_commands_i_had_from", count = n)),
                }
                let left = self.commands_that_ran().len();
                if left == 0 {
                    text.push_str(t!("commands.watch_my_terminal_brings_it_back"));
                    return Reply::say(text);
                }
                // Before this was a choice, failed ones from a terminal were
                // written down like any other.
                text.push_str(&t!(
                    "commands.my_list_still_has_that_ran",
                    left = commands_in_words(left)
                ));
                Reply::say(text)
                    .choice(t!("commands.delete_those_too"), "delete my command history")
            }
        }
    }

    /// Sets how many commands stay on the list. If that would delete some, it
    /// asks first.
    fn ask_to_keep(&mut self, session: &mut Session, keep: Keep) -> Reply {
        let there = self.commands_that_ran().len();
        let goes = match keep {
            Keep::Newest(most) => there.saturating_sub(most as usize),
            Keep::NoLimit => 0,
        };
        if goes == 0 {
            return self.keep_commands(Some(keep));
        }
        session.pending = Some(Pending::Commands(Some(keep)));
        Reply::ask(
            t!(
                "commands.id_keep_then_that_deletes_older",
                keep = keep,
                goes = commands_in_words(goes)
            ),
            "yes",
        )
    }

    /// Does it after the yes: `Some` sets how many are kept and deletes the older
    /// ones, `None` empties the list.
    pub(super) fn keep_commands(&mut self, keep: Option<Keep>) -> Reply {
        let gone = match keep {
            None => {
                let seen = self.seen.len();
                self.seen.clear();
                self.parts.journal.forget(None).map(|gone| gone + seen)
            }
            Some(keep) => {
                let mut settings = self.settings.clone();
                settings.terminal.keep = keep;
                if let Err(e) = settings.save() {
                    return Reply::sorry(t!("commands.i_couldnt_save_that", e = e));
                }
                self.settings = settings;
                if let Keep::Newest(most) = keep {
                    let extra = self.seen.len().saturating_sub(most as usize);
                    self.seen.drain(..extra);
                }
                self.parts.journal.shorten(keep)
            }
        };
        match (gone, keep) {
            (Err(e), _) => Reply::sorry(t!("commands.i_couldnt_delete_them", e = e)),
            (Ok(gone), None) => Reply::say(t!(
                "commands.deleted_my_list_is_empty",
                gone = capital(&commands_in_words(gone))
            )),
            (Ok(_), Some(keep)) => {
                let mut reply = Reply::say(t!("commands.i_keep_now_on_this_computer", keep = keep));
                if !self.sees_the_terminal() {
                    reply
                        .text
                        .push_str(t!("commands.thats_what_runs_through_me_your"));
                    reply = reply.choice(t!("commands.watch_my_terminal_too"), "watch my terminal");
                }
                reply
            }
        }
    }

    /// Answers with the commands that `which` describes, the newest at the
    /// bottom.
    ///
    /// If the terminal can't be seen, the answer says so, and asks to see it
    /// when that was never answered.
    fn list_commands(&mut self, session: &mut Session, which: Which) -> Reply {
        let today = Local::now().date_naive();
        let all = self.commands_that_ran();
        let mut found: Vec<&Record> = all
            .iter()
            .filter(|record| !which.only_failed || record.failed())
            .filter(|record| match which.day {
                None => true,
                Some(Day::Today) => day_of(record) == Some(today),
                Some(Day::Yesterday) => day_of(record) == today.pred_opt(),
            })
            .collect();
        let sees = self.sees_the_terminal();
        // Asked about the terminal, those are the answer when there are any.
        if which.only_in_the_terminal && found.iter().any(|r| r.place == Place::Terminal) {
            found.retain(|record| record.place == Place::Terminal);
        }
        let mixed = found.iter().any(|r| r.place == Place::Terminal)
            && found.iter().any(|r| r.place == Place::Here);
        let wanted = which.most.unwrap_or(SHOWN).clamp(1, LONGEST);
        let more = found.len().saturating_sub(wanted);
        let shown = &found[more..];
        // If the question to see the terminal follows below, that says it well
        // enough.
        let blind = match (sees, self.may_ask_for_the_terminal()) {
            (true, _) => "",
            _ => t!("commands.i_dont_see_what_runs_in"),
        };
        let kind = if which.only_failed {
            "failed command"
        } else {
            "command"
        };
        let day = match which.day {
            Some(Day::Today) => " from today",
            Some(Day::Yesterday) => " from yesterday",
            None => "",
        };
        let reply = match shown {
            [] => Reply::say(match blind {
                "" if all.is_empty() => t!("commands.i_have_no_command_on_my").to_string(),
                _ => t!(
                    "commands.i_have_no_record_of_a",
                    kind = kind,
                    day = day,
                    blind = blind
                ),
            }),
            [one] => {
                let place = match one.place {
                    Place::Here => ", through me",
                    Place::Terminal | Place::Itself => "",
                };
                Reply::say(format!(
                    "{}{place}. {}.{blind}",
                    self.when(one),
                    match one.exit_code {
                        Some(0) => t!("commands.it_went_well").to_string(),
                        Some(code) => t!("commands.it_failed_with_exit_code", code = code),
                        None => t!("commands.it_was_stopped").to_string(),
                    }
                ))
                .details(one.command.clone())
            }
            some => {
                let lines: Vec<String> = some
                    .iter()
                    .map(|record| {
                        let place = match (mixed, record.place) {
                            (true, Place::Here) => "  (through me)",
                            _ => "",
                        };
                        let failed = if record.failed() { "  (failed)" } else { "" };
                        let command = shorten(&record.command.replace('\n', " "), 100);
                        format!("{}  {command}{failed}{place}", self.when(record))
                    })
                    .collect();
                let of = match more {
                    0 => String::new(),
                    _ => format!(" of {}", found.len()),
                };
                Reply::say(t!(
                    "commands.the_last_s_newest_at_the",
                    some = some.len(),
                    of = of,
                    kind = kind,
                    day = day,
                    blind = blind
                ))
                .details(lines.join("\n"))
            }
        };
        let went_wrong = shown.last().is_some_and(|record| record.failed());
        if self.may_ask_for_the_terminal() {
            return self.ask_for_the_terminal(session, reply);
        }
        match (sees, went_wrong) {
            (false, _) => reply.choice(t!("commands.watch_my_terminal"), "watch my terminal"),
            (_, true) => reply.choice(t!("commands.what_went_wrong"), "what went wrong"),
            _ => reply,
        }
    }

    /// Answers whether something ran, from the newest command that has every
    /// word of `what` in it. Without one it says how far back the list goes.
    fn did_it_run(&mut self, session: &mut Session, what: &str) -> Reply {
        let wanted: Vec<&str> = what.split(' ').collect();
        let all = self.commands_that_ran();
        let found = all.iter().rev().find(|record| {
            let command = record.command.to_lowercase();
            wanted.iter().all(|word| command.contains(word))
        });
        if let Some(record) = found {
            let ended = match record.failed() {
                true => ", and it failed",
                false => "",
            };
            return Reply::say(t!(
                "commands.yes",
                record = self.when_in_a_sentence(record),
                ended = ended
            ))
            .details(record.command.clone());
        }
        let since = all.first().map_or(String::new(), |first| {
            t!(
                "commands.my_list_goes_back_to",
                first = self.when_in_a_sentence(first)
            )
        });
        let reply = Reply::say(match self.sees_the_terminal() {
            true => t!("commands.i_have_no_record_of_that", since = since),
            false => t!("commands.i_have_no_record_of_that_2").into(),
        });
        if self.may_ask_for_the_terminal() {
            return self.ask_for_the_terminal(session, reply);
        }
        reply
    }

    /// Returns when a command ran, as it stands in a list.
    pub(super) fn when(&self, record: &Record) -> String {
        said_at::beside(record.time_utc_ms / 1000, said_at::now(), self.counts_to_24)
    }

    /// Returns when a command ran, so that it fits inside a sentence.
    pub(super) fn when_in_a_sentence(&self, record: &Record) -> String {
        in_a_sentence(&self.when(record))
    }
}

// ============================================================================
// Internal Helpers: Words and Days
// ============================================================================

/// Turns a time from a list into one for a sentence: "today at 9:06 AM" for
/// "9:06 AM", and so on.
pub(super) fn in_a_sentence(when: &str) -> String {
    match when.strip_prefix("Yesterday, ") {
        Some(clock) => format!("yesterday at {clock}"),
        None if when.contains(',') => format!("on {when}"),
        None => format!("today at {when}"),
    }
}

/// Returns the day on which a command ran, on the calendar of this computer.
fn day_of(record: &Record) -> Option<NaiveDate> {
    let at = Local.timestamp_millis_opt(record.time_utc_ms).single()?;
    Some(at.date_naive())
}

/// Returns "1 command", or the number with the word for more than one.
fn commands_in_words(count: usize) -> String {
    match count {
        1 => "1 command".into(),
        n => t!("commands.commands", count = n),
    }
}

/// Returns `text` with its first letter as a capital.
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().collect::<String>() + letters.as_str()
    })
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Questions about what ran are understood, and sentences that only sound
    /// like them are not.
    #[test]
    fn what_ran_is_asked_for_in_many_ways() {
        let list = |most, only_failed, only_in_the_terminal, day| {
            Some(Wish::List(Which {
                most,
                only_failed,
                only_in_the_terminal,
                day,
            }))
        };
        for (text, wish) in [
            (
                "what were my last terminal commands?",
                list(None, false, true, None),
            ),
            (
                "show me the last 5 commands i ran",
                list(Some(5), false, false, None),
            ),
            (
                "what was my last command",
                list(Some(1), false, false, None),
            ),
            (
                "what did i just type in the terminal",
                list(None, false, true, None),
            ),
            ("command history", list(None, false, false, None)),
            ("show my terminal history", list(None, false, true, None)),
            (
                "which commands failed today",
                list(None, true, false, Some(Day::Today)),
            ),
            ("list yesterday's commands", None),
            (
                "what commands did i run yesterday",
                list(None, false, false, Some(Day::Yesterday)),
            ),
            (
                "did i run apt update today?",
                Some(Wish::Ran("apt update".into())),
            ),
            (
                "when did i last run docker",
                Some(Wish::Ran("docker".into())),
            ),
            ("why did my last command fail", None),
            ("what does the last command mean", None),
            ("explain my last command", None),
            ("run my last command again", None),
            ("what commands did you run", None),
            ("what is a command", None),
            ("open terminal", None),
            ("did i run out of space", None),
            ("what were my last chats", None),
            ("how many terminal commands can you remember", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
    }

    /// Seeing the terminal, the length of the list and emptying it are
    /// understood, and so are the short answers.
    #[test]
    fn whether_and_how_long_is_said_in_many_ways() {
        use See::*;
        for (text, wish) in [
            ("watch my terminal", Some(Wish::See(Always))),
            ("you can always see my terminal", Some(Wish::See(Always))),
            ("always see my terminal", Some(Wish::See(Always))),
            ("see my terminal just this time", Some(Wish::See(ThisTime))),
            (
                "you may look at my terminal for now",
                Some(Wish::See(ThisTime)),
            ),
            ("never look at my terminal", Some(Wish::See(Never))),
            ("stop watching my terminal", Some(Wish::See(Never))),
            ("don't track my commands", Some(Wish::See(Never))),
            ("can you see my terminal", None),
            ("do you watch my terminal", None),
            ("look at my terminal", None),
            (
                "keep my last 2000 commands",
                Some(Wish::Keep(Keep::Newest(2000))),
            ),
            (
                "remember the last 50 terminal commands",
                Some(Wish::Keep(Keep::Newest(50))),
            ),
            ("keep all my commands", Some(Wish::Keep(Keep::NoLimit))),
            (
                "set my command history to no limit",
                Some(Wish::Keep(Keep::NoLimit)),
            ),
            (
                "set the command history to 1,000",
                Some(Wish::Keep(Keep::Newest(1000))),
            ),
            ("don't keep my commands", Some(Wish::See(Never))),
            ("delete my command history", Some(Wish::Delete)),
            ("forget all my commands", Some(Wish::Delete)),
            ("clear the terminal", None),
            ("save the last 5 commands to a file", None),
            ("remember this command", None),
            ("how do i delete my command history", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
        assert_eq!(answer("Yes, always!"), Some(Always));
        assert_eq!(answer("just this time"), Some(ThisTime));
        assert_eq!(answer("Until I log out"), Some(ThisTime));
        assert_eq!(answer("no never"), Some(Never));
        assert_eq!(answer("open firefox"), None);
    }
}

// END OF FILE
