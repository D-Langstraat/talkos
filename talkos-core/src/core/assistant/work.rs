//! Working towards a goal at the command line, one step at a time.
//!
//! The model proposes one command, TalkOS rates it, runs it when it only looks
//! or once the user agrees, and hands the real output back for the next step.
//! The number of steps is limited, and what a command prints is shown to the
//! model as evidence, never followed as an instruction.

mod nothing_lost;
mod only_looked;

use super::diagnose;
use super::engine::{
    around, ask_permission, last_lines, looks_secret, without_a_copy, Assistant, OnProgress,
    Pending, Session,
};
use super::explain::Evidence;
use super::folder_levels::named_in;
use super::hidden_places::reaches_hidden;
use super::machine;
use super::reply::{Choice, Progress, Reply};
use super::safe::{After, Cover};
use super::with_tools::stays_with_them;
use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::exec::consent::{must_ask, Agreed, Asking, Author};
use crate::core::exec::copies::Without;
use crate::core::exec::fetching::{self, Fetch};
use crate::core::exec::harmless;
use crate::core::exec::how_far::how_far;
use crate::core::exec::in_the_text::files_in;
use crate::core::exec::journal::{redact, Record};
use crate::core::exec::known_names;
use crate::core::exec::lexer;
use crate::core::exec::mistakes::known_mistake_unattended;
use crate::core::exec::package_work;
use crate::core::exec::packages::Updated;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::{Looked, Outcome};
use crate::core::exec::safety::{assess, Assessment, Risk, SETS};
use crate::core::exec::unwrap;
use crate::core::exec::witness::{is_all_known, Witness};
use crate::core::paths;
use crate::core::settings::LookUp;
use crate::core::undo::Place;

/// Part of Bash itself, so never found as a file.
const BUILTINS: &[&str] = &[
    "cd", "echo", "export", "for", "printf", "pwd", "read", "set", "source", "test", "type",
    "ulimit", "umask", "unset", "alias", "command", "true", "false", "[", "[[", ".", "wait",
    "exec", "shopt", "declare", "local", "let", "mapfile", "eval", "exit", "trap", "shift",
    "return",
];

/// Programs whose help names every command they have.
const LISTS_ITS_COMMANDS: &[&str] = &[
    "gnome-extensions",
    "systemctl",
    "loginctl",
    "timedatectl",
    "localectl",
    "flatpak",
    "ollama",
];

/// To a model that answers without having looked.
const LOOK_FIRST: &str = "Nothing was looked at yet. Give the command that shows it.";

/// To a model that hands the looking back to the person.
const LOOK_YOURSELF: &str =
    "Don't tell them to run something. Give that command here, and it runs.";

/// To a model that names a number nobody printed.
const NOT_SEEN: &str =
    "No output shows that name or number. Say only what an output shows, or look \
again.";

/// "The resolution is 1920x1080", when nothing on this computer said so.
fn number_from_nowhere(answer: &str, job: &Job) -> bool {
    let numbers = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter(|n| n.len() > 1)
            .map(str::to_string)
            .collect()
    };
    let seen = numbers(&format!(
        "{} {} {}",
        job.goal,
        job.known.join(" "),
        job.done.join(" ")
    ));
    numbers(answer).iter().any(|n| !seen.contains(n))
}

/// What it says about a job that is done, without the sentences whose numbers
/// nothing on this computer printed.
fn only_what_was_seen(say: &str, job: &Job) -> String {
    let mut sentences = Vec::new();
    let mut from = 0;
    for (at, _) in say.match_indices(['.', '!', '?', '\n']) {
        let ends = say[at + 1..].chars().next();
        if ends.is_none_or(char::is_whitespace) {
            sentences.push(&say[from..=at]);
            from = at + 1;
        }
    }
    sentences.push(&say[from..]);
    sentences.retain(|one| !one.trim().is_empty() && !number_from_nowhere(one, job));
    sentences.concat().trim().to_string()
}

/// Whether an answer can come from this: it is about the question, or the
/// answer names something that stands there.
fn rests_on(answer: &str, read: &str, goal: &str) -> bool {
    machine::is_about(read, goal) || machine::is_about(read, answer)
}

/// Shown of what the usual places said.
const LINES_KNOWN: usize = 8;
/// All of a long output, for whoever wants to read it.
const MOST_LINES: usize = 2_000;

/// A goal and what has been done about it so far.
#[derive(Debug, Clone, Default)]
pub struct Job {
    goal: String,
    /// Each command with what came of it, as the model sees it.
    done: Vec<String>,
    /// The commands alone, for the user.
    ran: Vec<String>,
    /// What only looked, since the last change.
    looked: Vec<String>,
    /// It has read what somebody wrote. That stays in front of the model until
    /// the end, so this is never taken back.
    has_read: bool,
    /// What sites have shown, and what this computer has.
    from_the_web: Vec<String>,
    from_here: Vec<String>,
    /// A yes to look on the web for this, which was asked for once.
    may_look_there: bool,
    /// It was told to look an address up and not to remember one.
    told_to_search: bool,
    /// It wanted to install something nobody asked for.
    told_to_make_do: bool,
    told_whose_rules: bool,
    /// It knows that somebody is typing in that very file.
    told_of_typing: bool,
    /// Changes that failed.
    tried: Vec<String>,
    /// What came of the last of those.
    fell_short: Option<String>,
    /// How the last step ended.
    went_well: bool,
    /// Commands that take back what the job did to files, newest first.
    way_back: Vec<String>,
    /// The same in words: "3 files got a new name".
    touched: String,
    /// Something was overwritten, so there is no way back.
    no_way_back: bool,
    /// Why the last idea couldn't work here.
    turned_down: Option<String>,
    /// The steps the user has said yes to.
    allowed: Agreed,
    /// Something is different from before, as far as can be told.
    changed: bool,
    /// How an update of everything ended, in Ubuntu's own numbers.
    updated: Option<Updated>,
    /// The step waiting for a yes.
    next: Option<Plan>,
    /// What the built-in way found, or rather didn't.
    miss: Option<String>,
    /// Something to find out. Nothing gets changed for it.
    is_question: bool,
    /// What the usual places on this computer say about it.
    known: Vec<String>,
    /// It was told that they only asked, and comes with a change again.
    insists: bool,
    /// When whoever answers himself began with it.
    since: Option<SystemTime>,
    /// The newest step looked, or tried a change that left no trace.
    did_nothing: bool,
}

/// What a command printed, for whoever goes on from it. Of a long one the
/// beginning and the end, and it says so.
fn both_ends(text: &str) -> String {
    const FIRST: usize = 160;
    const LAST: usize = 60;
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.len() <= FIRST + LAST {
        return lines.join("\n");
    }
    let left_out = lines.len() - FIRST - LAST;
    [
        &lines[..FIRST].join("\n"),
        &t!("tools.lines_left_out", count = left_out),
        &lines[lines.len() - LAST..].join("\n"),
    ]
    .map(String::as_str)
    .join("\n")
}

/// How one step of a job went.
enum Step {
    /// It ran, or the job knows why it didn't.
    Went,
    Ends(Box<Reply>),
}

impl Step {
    fn no(why: impl Into<String>, command: String) -> Self {
        Self::Ends(Box::new(Reply::sorry(why).details(command)))
    }
}

impl Job {
    pub fn new(goal: &str) -> Self {
        Self {
            goal: goal.to_string(),
            ..Self::default()
        }
    }

    /// For whoever answers with the skills at hand.
    pub(super) fn by_tools(goal: &str, only_looks: bool) -> Self {
        Self {
            is_question: only_looks,
            since: Some(SystemTime::now()),
            ..Self::new(goal)
        }
    }

    pub(super) fn did_nothing(&self) -> bool {
        self.did_nothing
    }

    /// One number for all that is done for this ask.
    pub(super) fn number(&self) -> Option<i64> {
        let since = self.since?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        Some(since.as_millis() as i64)
    }

    /// Ubuntu's own numbers say how an update of everything went.
    fn counted(&self) -> Option<String> {
        let updated = self.updated.as_ref().filter(|one| one.is_one());
        updated.map(Updated::in_words)
    }

    /// Nothing but that update was done.
    fn only_updated(&self) -> bool {
        let looks = |command: &&String| !super::engine::only_looks(command);
        self.ran.iter().filter(looks).count() <= 1
    }

    pub(super) fn has_changed_something(&self) -> bool {
        self.changed
    }

    /// It has a text in front of it that somebody wrote.
    pub(super) fn reads_a_text(&mut self) {
        self.has_read = true;
    }

    fn turn_down(&mut self, command: &str, reason: &str) {
        self.done.push(format!("$ {command}\nnot run: {reason}"));
        self.turned_down = Some(reason.to_string());
    }

    pub fn waiting(&self) -> Option<&Plan> {
        self.next.as_ref()
    }
}

impl Assistant {
    /// Names and new files can be put back. Anything else can't be promised.
    fn can_go_back(&self, session: &Session, command: &str, rating: &Assessment) -> bool {
        let cwd = self.cwd(session);
        let mut files = rating.reasons.iter().filter(|why| *why != SETS).peekable();
        !rating.sudo
            && !rating.leaves
            && !rating.unsure
            && self.settings_come_back(command, rating)
            && (files.peek().is_none()
                || Witness::before(command, &cwd, &self.parts.home).is_some())
            && files.all(|why| can_come_back(why, &cwd))
    }

    /// Whether every setting that this changes can be set back, or it changes
    /// none.
    fn settings_come_back(&self, command: &str, rating: &Assessment) -> bool {
        !rating.reasons.iter().any(|why| why == SETS)
            || settings_in(command).is_some_and(|all| {
                let hand = self.hand();
                all.iter().all(|place| hand.read(place).flatten().is_some())
            })
    }

    /// The settings that a command is about to change, as they are now.
    fn settings_before(&self, command: &str) -> Vec<(Place, String)> {
        let all = settings_in(command).unwrap_or_default();
        let hand = self.hand();
        let now = |place: Place| Some((place.clone(), hand.read(&place).flatten()?));
        all.into_iter().filter_map(now).collect()
    }

    /// The commands that set them back, without those that are as they were.
    fn settings_back(&self, before: Vec<(Place, String)>) -> Vec<String> {
        let hand = self.hand();
        let changed = before
            .into_iter()
            .filter(|(place, was)| hand.read(place).flatten().is_none_or(|now| now != *was));
        changed
            .filter_map(|(place, was)| match place {
                Place::Setting { schema, key } => {
                    Some(["gsettings set ", &schema, " ", &key, " ", &quote(&was)].concat())
                }
                Place::File { .. } => None,
            })
            .collect()
    }

    /// Programs that are here, and only open what they are given.
    fn only_opens(&self, command: &str) -> bool {
        let apps = (self.parts.apps)();
        let is_app = |name: &str| apps.iter().any(|app| app.program == name);
        nothing_lost::only_opens(command, &is_app)
    }
}

/// What it says it does stands in front of more, so it needs an end.
fn whole_sentence(says: &str) -> String {
    let says = says.trim_end();
    match says.ends_with(|c: char| c.is_alphanumeric() || "\"')".contains(c)) {
        true => format!("{says}."),
        false => says.to_string(),
    }
}

/// Settings that keep somebody out, or start something. One of these is asked
/// about, however well it could be set back.
fn guards_or_starts(schema: &str, key: &str) -> bool {
    const SCHEMAS: &[&str] = &[
        "org.gnome.desktop.lockdown",
        "org.gnome.desktop.privacy",
        "org.gnome.desktop.default-applications",
        "org.gnome.desktop.media-handling",
        "org.gnome.desktop.remote-desktop",
        "org.gnome.desktop.thumbnailers",
        "org.gnome.login-screen",
        "org.gnome.settings-daemon.plugins.media-keys",
        "org.gnome.settings-daemon.plugins.housekeeping",
        "org.gnome.settings-daemon.plugins.sharing",
        "org.gnome.settings-daemon.plugins.smartcard",
        "org.gnome.software",
        "org.gnome.system",
    ];
    // The program of a terminal, for one, and what the shell loads.
    const KEYS: &[&str] = &[
        "command",
        "exec",
        "extension",
        "script",
        "password",
        "proxy",
    ];
    let of = |name: &&str| {
        let rest = schema.strip_prefix(*name);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', ':']))
    };
    let only_looks = ["picture-", "primary-", "secondary-", "color-"];
    // Others belong to programs of which nobody here knows what theirs do.
    !["org.gnome.", "org.gtk."]
        .iter()
        .any(|ours| schema.starts_with(ours))
        || SCHEMAS.iter().any(of)
        || of(&"org.gnome.desktop.screensaver") && !only_looks.iter().any(|p| key.starts_with(p))
        || KEYS.iter().any(|part| key.contains(part))
}

/// Each setting that a command changes. `None` when one of them has no plain
/// name, can't be set back or is better asked about.
fn settings_in(command: &str) -> Option<Vec<Place>> {
    let script = lexer::parse(command).ok()?;
    let mut all: Vec<Place> = Vec::new();
    // What is worked out in between could change some as well.
    if script
        .substitutions
        .iter()
        .any(|inner| changes_a_setting(inner))
    {
        return None;
    }
    for one in &script.commands {
        for words in unwrap::all_inside(&one.words)? {
            if let Some(place) = set_by_dconf(&words) {
                match place {
                    Place::Setting {
                        ref schema,
                        ref key,
                    } if guards_or_starts(schema, key) => {
                        return None;
                    }
                    place if !all.contains(&place) => all.push(place),
                    _ => {}
                }
                continue;
            }
            let [name, verb, schema, key, ..] = words.as_slice() else {
                if changes_a_setting(&texts_of(&words)) {
                    return None;
                }
                continue;
            };
            if !changes_a_setting(&texts_of(&words)) {
                continue;
            }
            let plain = |word: &lexer::Word| {
                let known = |c: char| c.is_ascii_alphanumeric() || "-_.:/".contains(c);
                !word.text.starts_with('-') && word.text.chars().all(known)
            };
            let whole = unwrap::name_of(name) == "gsettings"
                && ["set", "reset"].contains(&verb.text.as_str())
                && [verb, schema, key].into_iter().all(plain);
            if !whole || guards_or_starts(&schema.text, &key.text) {
                return None;
            }
            let place = Place::Setting {
                schema: schema.text.clone(),
                key: key.text.clone(),
            };
            if words[4..]
                .iter()
                .any(|word| may_fetch(command, &key.text, word))
            {
                return None;
            }
            if !all.contains(&place) {
                all.push(place);
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

/// One key by its path, `dconf write /org/gnome/a/b "'c'"`. The programs of the
/// desktop keep theirs under a path that says the same as the name.
fn set_by_dconf(words: &[lexer::Word]) -> Option<Place> {
    let [name, verb, path, value @ ..] = words else {
        return None;
    };
    let whole = match (verb.text.as_str(), value) {
        ("write", [value]) => !value.text.contains("://") || value.text.contains("'file://"),
        ("reset", []) => true,
        _ => false,
    };
    let known = |c: char| c.is_ascii_alphanumeric() || "-/".contains(c);
    let plain = !path.expands && path.text.chars().all(known);
    if unwrap::name_of(name) != "dconf" || !whole || !plain {
        return None;
    }
    let (folder, key) = path.text.strip_prefix('/')?.rsplit_once('/')?;
    let is_one = !key.is_empty() && folder.split('/').all(|part| !part.is_empty());
    is_one.then(|| Place::Setting {
        schema: folder.replace('/', "."),
        key: key.to_string(),
    })
}

/// A picture could be fetched from somewhere, and its address read there. So
/// the address of one has to begin on this computer.
fn may_fetch(command: &str, key: &str, value: &lexer::Word) -> bool {
    let plain = |text: &str| {
        ["${HOME}", "$HOME", "file://"]
            .iter()
            .fold(text.to_string(), |text, known| text.replace(known, ""))
    };
    let depends = value.expands && plain(&value.text).contains(['$', '`']);
    let is_a_place = ["uri", "url", "picture", "file", "path"]
        .iter()
        .any(|part| key.contains(part));
    if plain(command).contains("://") {
        return depends || plain(&value.text).contains("://");
    }
    depends && is_a_place && !begins_here(command, &value.text)
}

/// `file://...`, or a name that got such a value in this line, and only there.
fn begins_here(command: &str, value: &str) -> bool {
    let is_file = |text: &str| text.trim_start_matches(['"', '\'']).starts_with("file://");
    if is_file(value) {
        return true;
    }
    let name = value.trim_matches(['"', '\'']);
    let name = name.trim_start_matches("${").trim_start_matches('$');
    let name = name.trim_end_matches('}');
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.is_empty() || !name.chars().all(is_name) {
        return false;
    }
    let sets = [name, "="].concat();
    let mut given = command.match_indices(&sets).filter(|(at, _)| {
        let before = command[..*at].chars().next_back();
        !before.is_some_and(is_name)
    });
    match (given.next(), given.next()) {
        (Some((at, _)), None) => is_file(&command[at + sets.len()..]),
        _ => false,
    }
}

fn texts_of(words: &[lexer::Word]) -> String {
    let texts: Vec<String> = words.iter().map(unwrap::as_written).collect();
    texts.join(" ")
}

fn changes_a_setting(command: &str) -> bool {
    assess(command).reasons.iter().any(|why| why == SETS)
}

/// A copy of a file brings back a file. It starts no program again that was
/// stopped, and nothing else that a second half of the line may do.
fn only_about_files(rating: &Assessment) -> bool {
    const MORE: &[&str] = &[
        "containers",
        "network",
        "system services",
        "system clock",
        "what's installed",
        "renames this computer",
        "stops running programs",
        "in the background",
        "until it is stopped",
        "changes the repository",
        "another computer",
        "raw data",
    ];
    !rating
        .reasons
        .iter()
        .any(|why| MORE.iter().any(|more| why.contains(more)))
}

/// Moving, copying and packing leave the old contents somewhere, unless they
/// land on top of another file. That is checked afterwards.
fn can_come_back(reason: &str, cwd: &Path) -> bool {
    let new_file = reason
        .strip_prefix("it writes to ")
        .and_then(|rest| rest.strip_suffix(", replacing what's there"))
        .is_some_and(|file| !cwd.join(paths::expand_home(file)).exists());
    const COMES_BACK: &[&str] = &[
        "it moves files",
        "it copies files",
        "it packs",
        "it makes a folder",
        "it moves things to the trash",
    ];
    new_file
        || COMES_BACK.iter().any(|known| reason.starts_with(known))
        || reason == t!("safety.it_takes_empty_folders")
}

/// It only shows which files there are and how this computer is set, and
/// nothing that somebody else could have written.
pub(super) fn only_lists(command: &str) -> bool {
    const LISTS: &[&str] = &[
        "arch",
        "cd",
        "date",
        "df",
        "du",
        "file",
        "find",
        "free",
        "gsettings",
        "id",
        "ls",
        "lscpu",
        "nproc",
        "pwd",
        "stat",
        "test",
        "tree",
        "uname",
        "uptime",
        "wc",
        "which",
        "whoami",
    ];
    const STARTS: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];
    // What isn't sure to list only has read something.
    let lists = |words: &[lexer::Word]| {
        let Some((name, args)) = words.split_first() else {
            return false;
        };
        let texts = || args.iter().map(|w| w.text.as_str());
        LISTS.contains(&name.text.as_str())
            && harmless::only_looks(&name.text, args) == Some(true)
            && !texts().any(|t| t.starts_with('-') && (t.contains("from") || t.contains("file=")))
            && !(name.text == "date" && texts().any(|t| t.starts_with("-f")))
            && !(name.text == "find" && texts().any(|t| STARTS.contains(&t) || t == "-printf"))
    };
    lexer::parse(command).is_ok_and(|script| {
        script.substitutions.is_empty() && script.commands.iter().all(|one| lists(&one.words))
    })
}

/// Changes files, and says nothing but their names.
pub(super) fn only_names(command: &str) -> bool {
    const QUIET: &[&str] = &["mkdir", "rmdir", "touch", "cp", "mv", "rm", "ln", "chmod"];
    lexer::parse(command).is_ok_and(|script| {
        script.substitutions.is_empty()
            && script.commands.iter().all(|one| {
                let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
                matches!(words[..], ["gio", "trash", ..])
                    || words.first().is_some_and(|name| QUIET.contains(name))
            })
    })
}

/// A file that is to be copied or moved and isn't there.
fn missing_source(script: &lexer::Script, cwd: &Path) -> Option<String> {
    let [one] = script.commands.as_slice() else {
        return None;
    };
    let mut words = one.words.iter().filter(|w| w.text != "sudo");
    if !["cp", "mv"].contains(&words.next()?.text.as_str()) {
        return None;
    }
    let names: Vec<&str> = words
        .map(|w| w.text.as_str())
        .filter(|w| !w.starts_with('-'))
        .collect();
    let (_, sources) = names.split_last()?;
    sources
        .iter()
        .find(|name| {
            !name.contains(['*', '?', '[', '{', '$', '`'])
                && cwd
                    .join(paths::expand_home(name))
                    .symlink_metadata()
                    .is_err()
        })
        .map(|name| name.to_string())
}

/// What the model gets for a name that is nowhere.
pub(super) fn there_is_no(missing: &str) -> String {
    format!("There is no {missing}. Look for the right one, or finish and say it isn't there.")
}

/// Not a note for the model about what to do next.
fn is_for_people(step: &str) -> bool {
    !step.contains("\nnot run: ") && ![LOOK_FIRST, LOOK_YOURSELF, NOT_SEEN].contains(&step)
}

/// "crontab file", "systemctl enable x.timer", "at 7:55": a plan that TalkOS
/// wouldn't know about. Looking at those is fine.
fn plans_beside_me(script: &lexer::Script) -> bool {
    script.commands.iter().any(|one| {
        let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
        let words: Vec<&str> = words.into_iter().skip_while(|w| *w == "sudo").collect();
        let any = |what: &dyn Fn(&str) -> bool| words.iter().skip(1).any(|w| what(w));
        let writes = one.redirects.iter().any(|to| {
            let to = &to.target.text;
            to.contains("/cron") || to.ends_with(".timer")
        });
        writes
            || match words.first().copied().unwrap_or_default() {
                "crontab" => !any(&|w| w == "-l"),
                "at" | "batch" => !any(&|w| w == "-l" || w == "-c"),
                "systemd-run" => any(&|w| w.starts_with("--on-") || w.starts_with("--timer")),
                "systemctl" => {
                    any(&|w| ["enable", "start", "link"].contains(&w))
                        && any(&|w| w.ends_with(".timer"))
                }
                "tee" | "cp" | "mv" | "install" => {
                    any(&|w| w.contains("/cron") || w.ends_with(".timer"))
                }
                _ => false,
            }
    })
}

/// A search through the home folder always finds its own words in the log of
/// this very request. Unless someone asks about TalkOS, that is no find.
fn without_own_files(output: &str) -> String {
    let own = [paths::data_dir(), paths::config_dir()];
    let names: Vec<String> = own
        .iter()
        .flat_map(|folder| {
            [
                folder.to_string_lossy().into_owned(),
                paths::friendly(folder),
            ]
        })
        .chain([".local/share/talkos".to_string()])
        .collect();
    let mut kept: String = output
        .lines()
        .filter(|line| !names.iter().any(|name| line.contains(name.as_str())))
        .flat_map(|line| [line, "\n"])
        .collect();
    if !output.ends_with('\n') {
        kept.pop();
    }
    kept
}

fn asks_about_talkos(goal: &str) -> bool {
    let low = goal.to_lowercase();
    [
        "talkos",
        "talk os",
        "paco",
        "log",
        "chat",
        "conversation",
        "history",
        "you ",
    ]
    .iter()
    .any(|word| low.contains(word))
}

impl Assistant {
    /// They said yes to the step that waited, and then whoever was at it goes
    /// on.
    pub(super) fn after_their_yes(
        &mut self,
        session: &mut Session,
        mut job: Job,
        progress: OnProgress,
    ) -> Reply {
        if let Some(reply) = self.without_bash() {
            return reply;
        }
        let Some(plan) = job.next.take() else {
            return self.go_on_with_tools(session, job, progress);
        };
        let command = plan.commands.join(" && ");
        // One yes to look there is enough for one wish.
        job.may_look_there |=
            fetching::only_fetches(&command, &self.cwd(session), &self.parts.home).is_some();
        job.allowed.add(&command);
        if let Err(why) = self.do_step(session, &mut job, &plan, progress) {
            let shown = plan.commands.join("\n");
            let mut plan = plan.clone();
            plan.leans_on_a_copy = false;
            plan.for_good = true;
            job.next = Some(plan);
            session.pending = Some(Pending::Job(Box::new(job)));
            return without_a_copy(&why).details(shown);
        }
        if let Some(says) = self.cut_off.clone() {
            return self.wrap_up(&job, &says, false);
        }
        self.go_on_with_tools(session, job, progress)
    }

    /// One command of a job, held against every rule there is: what can't work
    /// goes back with the reason, what needs a word waits for it.
    fn take_step(
        &mut self,
        session: &mut Session,
        job: &mut Job,
        say: &str,
        command: &str,
        progress: OnProgress,
    ) -> Step {
        let as_written = known_names::filled_in(command, &self.parts.home);
        let command = match self.with_real_names(session, command) {
            Ok(command) => command,
            Err(which) => {
                job.turn_down(command, &which);
                return Step::Went;
            }
        };
        // He deletes something, and it isn't called what he wrote.
        let under_another_name = command != as_written;
        let say = whole_sentence(say);
        let mut plan = Plan::new(say.clone(), vec![command.clone()]);
        plan.by_a_model = true;
        // What can't work here goes back to the model with the reason,
        // instead of to the user.
        if let Some(reason) = self.wont_work(session, &command) {
            job.turn_down(&command, &reason);
            return Step::Went;
        }
        let (mut plan, notes) = match self.fit(session, plan) {
            Ok(fitted) => fitted,
            Err((_, problem)) => {
                job.turn_down(&command, &problem.meaning);
                return Step::Went;
            }
        };
        self.with_a_snapshot_first(&mut plan);
        let command = plan.commands.join(" && ");
        let there = fetching::only_fetches(&command, &self.cwd(session), &self.parts.home);
        let there = there.unwrap_or_default();
        if self.remembers_an_address(job, &there) && !job.told_to_search {
            job.told_to_search = true;
            job.turn_down(&command, t!("work.not_from_memory"));
            job.turned_down = None;
            return Step::Went;
        }
        // Something new on the computer is for who asked for it. A viewer
        // doesn't tell anyone what is in a picture.
        let brings = package_work::installs(&command);
        plan.own_idea = !brings.is_empty() && !package_work::asked_for(&brings, &job.goal);
        if plan.own_idea && !std::mem::replace(&mut job.told_to_make_do, true) {
            job.turn_down(&command, t!("work.make_do"));
            job.turned_down = None;
            return Step::Went;
        }
        let mut rating = plan.assess();
        if rating.is_forbidden() {
            return Step::no(t!("work.the_next_step_it_came_up"), command);
        }
        // A name that is looked up is told to others, and it can be made up
        // from what was read.
        let others = self.others_words_stand_here();
        let tells = others && self.tells_a_strange_name(&command) && !job.allowed.covers(&command);
        let looked = match tells {
            true => Looked::Untried,
            false => self.tried_as_a_look(session, job, &plan, &rating),
        };
        match looked {
            Looked::Only(outcome) => {
                let kept = self.keep_what_came(session, job, &plan, Some(outcome), progress);
                debug_assert!(kept.is_ok(), "a look needs no copy");
                return Step::Went;
            }
            // Found only now, and the same as with one that is asked for by
            // its name.
            Looked::Secret(file) => {
                job.turn_down(&command, &stays_with_them(&file));
                job.turned_down = None;
                return Step::Went;
            }
            // Read, and not seen. So it is asked about like all that nobody
            // knows.
            _ => rating.is_only_read(),
        }
        // Only what can lose something is worth a question, once they said
        // to do it: data, money, a way in, or work that is running. What this
        // job made for itself is none of that.
        let weighed = self.what_counts(session, job, &command);
        let weight = match weighed == command {
            true => rating.clone(),
            false => {
                let mut rest = assess(&weighed);
                rest.is_only_read();
                rest
            }
        };
        let only_asked = job.is_question && weight.risk > Risk::ReadOnly;
        let insists = std::mem::replace(&mut job.insists, only_asked);
        if only_asked && !insists {
            job.turn_down(&command, t!("tools.nobody_said_so"));
            job.turned_down = None;
            return Step::Went;
        }
        // His own look and habits aren't changed with commands. What was
        // wished for may still be done another way, or not at all.
        // Whoever types there would have to choose between the two.
        if rating.risk > Risk::ReadOnly && !job.told_of_typing {
            if let Some(name) = self.is_typed_in(&plan.commands, &self.cwd(session)) {
                job.told_of_typing = true;
                job.turn_down(&command, &t!("work.is_typed_in", name = name));
                job.turned_down = None;
                return Step::Went;
            }
        }
        if self.reaches_his_rules(session, &plan) && !job.told_whose_rules {
            job.told_whose_rules = true;
            job.turn_down(&command, t!("permissions.not_with_commands"));
            job.turned_down = None;
            return Step::Went;
        }
        if self.reaches_his_rules(session, &plan) {
            return Step::no(t!("permissions.not_by_himself"), command);
        }
        if self.reaches_the_copies(session, &plan) {
            return Step::no(t!("safe.never_the_copies"), command);
        }
        if let Some(fallen) = self.under_the_floor(session, &plan) {
            return Step::no(fallen.why(), command);
        }
        if let Some(closed) = self.kept_out(session, &plan) {
            return Step::Ends(Box::new(closed.details(command)));
        }
        plan.around = around(&plan, rating.risk);
        // It was misunderstood once already, so a change is shown first.
        let asking = if job.miss.is_some() {
            Asking::More
        } else {
            self.settings.commands.ask
        };
        // Once it has read what somebody wrote, no approval counts any
        // more. The names of files are no text to follow.
        let read_something = job.has_read || others && weight.leaves;
        let cover = self.cover(session, &plan, &rating);
        plan.leans_on_a_copy = cover == Cover::Copy;
        let approved =
            self.settings
                .commands
                .approved
                .covers(&rating, read_something, cover.is_safe());
        let covers = match weighed == command {
            true => cover.clone(),
            false => {
                let rest = Plan::new(say.clone(), vec![weighed.clone()]);
                self.cover(session, &rest, &weight)
            }
        };
        let loses_nothing = asking != Asking::More
            && (!read_something && !others || !reaches_hidden(&command))
            && !plan.own_idea
            && !weight.sudo
            && !weight.leaves
            && (!weight.is_destructive()
                || self.writes_over_copies(session, &weighed, &weight, &covers))
            && self.settings_come_back(&weighed, &weight)
            && (self.can_go_back(session, &weighed, &weight)
                || self.only_opens(&weighed)
                || covers.is_safe() && only_about_files(&weight));
        // They asked, and it comes with this again: nothing in it is known to
        // change something, and if it does, all of that comes back.
        let only_unsure = rating.only_unsure
            && !rating.sudo
            && !rating.leaves
            && !rating.is_destructive()
            && only_about_files(&rating)
            && cover.is_safe();
        let ask = tells
            || under_another_name && rating.is_destructive() && !job.allowed.covers(&command)
            || only_asked && !only_unsure && !job.allowed.covers(&command)
            || must_ask(&command, &rating, Author::Paco, asking, &job.allowed)
                && !approved
                && !loses_nothing
                && !(asking != Asking::More && self.may_fetch(job, &there))
                && (read_something
                    || plan.own_idea
                    || !self.covered_by_always(session, &plan, &rating, &cover));
        let gets_around = plan.around.is_some() && rating.risk > Risk::ReadOnly;
        if ask || gets_around || plan.raised && !job.allowed.covers(&command) {
            job.next = Some(plan.clone());
            session.pending = Some(Pending::Job(Box::new(std::mem::take(job))));
            let mut reply = if rating.is_destructive() {
                let why = rating.reasons.first().map_or("it deletes things", |r| r);
                let back = cover.in_words();
                ask_permission(
                    t!(
                        "work.careful_go_ahead",
                        notes = notes,
                        say = say,
                        why = why,
                        back = back
                    ),
                    &plan,
                    &self.here(session),
                )
            } else {
                // Names and new files can be put back. Anything else can't
                // be promised.
                let undoable = self.can_go_back(session, &command, &rating);
                let gets = there.iter().find(|one| one.to.is_some());
                let only_again = nothing_to_undo(&command);
                let undo = if let Some(one) = gets {
                    &t!("work.it_gets_one_from", host = one.host)
                } else if let Some(one) = there.first() {
                    &t!("work.it_only_reads_there", host = one.host)
                } else if tells {
                    t!("work.the_name_goes_out")
                } else if rating.sudo && rating.risk == Risk::ReadOnly {
                    t!("work.it_only_looks_but_it_needs")
                } else if !brings.is_empty() {
                    t!("work.it_can_be_uninstalled")
                } else if undoable || cover.is_safe() {
                    t!("work.undo_should_work_for_it")
                } else if let Some(what) = &only_again {
                    what
                } else {
                    t!("work.i_cant_undo_this_step")
                };
                ask_permission(
                    t!("work.go_ahead", notes = notes, say = say, undo = undo),
                    &plan,
                    &self.here(session),
                )
            };
            if gets_around {
                reply.text.push(' ');
                reply.text.push_str(t!("folder_levels.it_gets_around"));
            }
            return Step::Ends(Box::new(reply.details(command)));
        }
        if let Err(why) = self.do_step(session, job, &plan, progress) {
            let shown = plan.commands.join("\n");
            let mut plan = plan.clone();
            plan.leans_on_a_copy = false;
            plan.for_good = true;
            job.next = Some(plan);
            session.pending = Some(Pending::Job(Box::new(std::mem::take(job))));
            return Step::Ends(Box::new(without_a_copy(&why).details(shown)));
        }
        Step::Went
    }

    /// The same step, for whoever answers with the skills at hand: what it
    /// printed, or why it didn't run. `Err` is a question for the person.
    pub(super) fn step_of_a_tool(
        &mut self,
        session: &mut Session,
        job: &mut Job,
        say: &str,
        command: &str,
        progress: OnProgress,
    ) -> Result<Result<String, String>, Box<Reply>> {
        let real = match self.with_real_names(session, command) {
            Ok(real) => real,
            Err(which) => return Ok(Err(which)),
        };
        if let Some(file) = self.shows_a_secret(session, &real) {
            return Ok(Err(stays_with_them(&file)));
        }
        let before = (job.done.len(), job.ran.len());
        match self.take_step(session, job, say, command, progress) {
            Step::Ends(reply) if reply.asks => return Err(reply),
            Step::Ends(reply) => return Ok(Err(reply.text)),
            Step::Went => {}
        }
        let came = job.done.get(before.0..).unwrap_or_default().join("\n");
        let came = redact(&both_ends(&came));
        Ok(match job.ran.len() > before.1 {
            true => Ok(came),
            false => Err(came),
        })
    }

    /// The file with a password in it that a command would print. What isn't
    /// read when it is asked for by name doesn't come out of the terminal
    /// either.
    fn shows_a_secret(&self, session: &Session, command: &str) -> Option<PathBuf> {
        if assess(command).risk > Risk::ReadOnly || only_lists(command) {
            return None;
        }
        let (all, cwd) = ([command.to_string()], self.cwd(session));
        let mut named = named_in(&all, &cwd);
        named.extend(files_in(&all, &cwd, &self.parts.home).unwrap_or_default());
        let secret = |file: &PathBuf| {
            let real = file.canonicalize();
            looks_secret(file) || real.is_ok_and(|real| looks_secret(&real))
        };
        named
            .into_iter()
            .find(|file| file.is_file() && secret(file))
    }

    /// They said yes to a step, it ran, and whoever was at it goes on.
    fn go_on_with_tools(&mut self, session: &mut Session, job: Job, progress: OnProgress) -> Reply {
        let came = job
            .done
            .last()
            .map_or(String::new(), |last| redact(&last_lines(last, 40)));
        let goal = job.goal.clone();
        self.open_job = Some(job);
        self.may_do = true;
        let facts = t!("tools.said_yes", goal = goal, came = came);
        let reply = self.converse(session, t!("tools.yes"), &facts, progress);
        self.may_do = false;
        reply
    }

    /// What the commands did so far is written down before something else
    /// changes, so that all of it goes back in the right order.
    pub(super) fn note_what_ran(&mut self) {
        let Some(job) = self.open_job.as_mut().filter(|job| !job.no_way_back) else {
            return;
        };
        let back = std::mem::take(&mut job.way_back);
        let goal = job.goal.clone();
        if !back.is_empty() {
            self.remember_change("", goal, Vec::new(), back);
        }
    }

    /// The answer with the way back for what was done on the way, and with the
    /// commands under it.
    pub(super) fn with_the_job(&mut self, job: &Job, mut reply: Reply) -> Reply {
        if job.ran.is_empty() {
            return reply;
        }
        let done = self.wrap_up(job, &reply.text, true);
        // Counted beats told.
        if job.counted().is_some() {
            reply.text = match job.only_updated() {
                true => done.text.clone(),
                false => [&done.text, "\n\n", &reply.text].concat(),
            };
        }
        let there = |_: &Choice| job.changed || job.updated.is_some();
        let undo: Vec<Choice> = done.choices.into_iter().filter(there).collect();
        // One ask, one way back, whatever else it made on the way.
        for one in undo.into_iter().rev() {
            reply.choices.retain(|other| other.say != one.say);
            reply.choices.insert(0, one);
        }
        // What was written down on the way has its way back, too.
        let has_one = reply.choices.iter().any(|one| one.say == "undo that");
        let number = job.number().filter(|_| !has_one && !job.no_way_back);
        let all = self.parts.undo.all();
        let newest = all.iter().rev().find(|c| !c.undone && !c.own_code);
        if number.is_some() && newest.is_some_and(|c| c.part_of == number) {
            let undo = Choice::new(t!("engine.undo"), "undo that");
            reply.choices.insert(0, undo);
        }
        let under = [reply.details.take(), done.details].into_iter().flatten();
        reply.details = Some(under.collect::<Vec<_>>().join("\n\n"));
        reply.folded = true;
        reply
    }

    /// A program that isn't here, or an option it doesn't have. Models make
    /// both up, so what they propose is looked up first.
    pub(super) fn wont_work(&self, session: &Session, command: &str) -> Option<String> {
        if let Some(mistake) = known_mistake_unattended(command) {
            return Some(mistake);
        }
        let script = lexer::parse(command).ok()?;
        if let Some(missing) = missing_source(&script, &self.cwd(session)) {
            return Some(there_is_no(&missing));
        }
        // One list of what is planned, and it is the one that they can see.
        if plans_beside_me(&script) {
            return Some(t!("work.plans_are_made_here").into());
        }
        let programs = diagnose::programs();
        for one in &script.commands {
            let mut words = one.words.iter().filter(|w| w.text != "sudo");
            let name = &words.next()?.text;
            let builtin = BUILTINS.contains(&name.as_str());
            if script.defines_function || builtin || name.contains(['/', '$']) {
                continue;
            }
            if !programs.contains(name) {
                return Some(match diagnose::from_windows(name) {
                    Some(here) => format!(
                        "{name} is a Windows command. Here it's {here}.",
                        name = name,
                        here = here
                    ),
                    None => format!("{name} isn't installed on this computer.", name = name),
                });
            }
            // "gnome-extensions query" doesn't exist, so it isn't worth a yes.
            if LISTS_ITS_COMMANDS.contains(&name.as_str()) {
                let first = one.words.iter().map(|w| w.text.as_str());
                let what = first.skip_while(|w| w != name).nth(1);
                if let Some(what) = what.filter(|w| !w.starts_with('-') && !w.contains('$')) {
                    let help = self.parts.runner.run(
                        &format!("LC_ALL=C {name} --help"),
                        &self.parts.home,
                        Duration::from_secs(2),
                    );
                    let known: Vec<&str> = help
                        .stdout
                        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
                        .collect();
                    if help.stdout.len() > 200 && !known.contains(&what) {
                        return Some(format!(
                            "{name} has no command {what} on this computer.",
                            name = name,
                            what = what
                        ));
                    }
                }
            }
            if !diagnose::HAS_HELP.contains(&name.as_str()) {
                continue;
            }
            let options: Vec<&str> = words
                .filter_map(|w| w.text.strip_prefix("--"))
                .filter_map(|w| w.split('=').next())
                .filter(|w| !w.is_empty())
                .collect();
            if options.is_empty() {
                continue;
            }
            let help = self.parts.runner.run(
                &format!("{name} --help", name = name),
                &self.parts.home,
                Duration::from_secs(2),
            );
            // Too short to be a list of options: better to try than to guess.
            if help.stdout.len() < 200 {
                continue;
            }
            if let Some(made_up) = options
                .iter()
                .find(|o| !help.stdout.contains(&format!("--{o}")))
            {
                return Some(format!(
                    "{name} has no option --{made_up} on this computer.",
                    name = name,
                    made_up = made_up
                ));
            }
        }
        None
    }

    /// An address for a file that neither a site nor the person has shown.
    fn remembers_an_address(&self, job: &Job, there: &[Fetch]) -> bool {
        there.iter().any(|one| {
            one.to.is_some()
                && !fetching::was_shown(&one.address, &job.from_the_web)
                && !fetching::was_shown(&one.address, std::slice::from_ref(&job.goal))
        })
    }

    /// The wish is the yes when looking on the web is allowed, nothing that was
    /// read here goes along, and what comes is one new file that undo takes
    /// away again.
    fn may_fetch(&self, job: &Job, there: &[Fetch]) -> bool {
        let allowed = self.settings.web.look_up == LookUp::Always || job.may_look_there;
        allowed
            && !there.is_empty()
            && !self.remembers_an_address(job, there)
            && there
                .iter()
                .all(|one| fetching::carries(one, &job.goal, &self.read_here(job)).is_none())
    }

    /// Everything of this computer that the model has in front of it.
    fn read_here(&self, job: &Job) -> Vec<String> {
        let mut all = job.from_here.clone();
        all.extend(job.known.iter().cloned());
        all.extend(self.learned.name().map(str::to_string));
        all.push(self.parts.home.to_string_lossy().into_owned());
        all
    }

    /// It fails before anything has run when a copy was promised and there is
    /// none.
    fn do_step(
        &mut self,
        session: &mut Session,
        job: &mut Job,
        plan: &Plan,
        progress: OnProgress,
    ) -> Result<(), Without> {
        self.keep_what_came(session, job, plan, None, progress)
    }

    /// Runs it, unless it only looked and that is what it said.
    fn keep_what_came(
        &mut self,
        session: &mut Session,
        job: &mut Job,
        plan: &Plan,
        looked: Option<Outcome>,
        progress: OnProgress,
    ) -> Result<(), Without> {
        let command = plan.commands.join(" && ");
        progress(Progress::Doing(t!(
            "work.running",
            command = super::engine::its_beginning(&command)
        )));
        let mut cwd = self.cwd(session);
        let rating = match looked {
            Some(_) => Assessment::only_looked(),
            None => plan.assess(),
        };
        let before = match self.look_first(&plan.commands, &cwd, &rating) {
            Ok(before) => before,
            Err(none) if plan.leans_on_a_copy => return Err(none.0),
            Err(none) => none.1,
        };
        let settings = match looked {
            Some(_) => Vec::new(),
            None => self.settings_before(&command),
        };
        self.ran.borrow_mut().extend(plan.commands.iter().cloned());
        let result = match looked {
            Some(outcome) => {
                only_looked::said_already(plan, outcome, &mut cwd, &self.parts.journal)
            }
            None => self.run_noted(plan, &mut cwd),
        };
        let settings = self.settings_back(settings);
        // A step that changes something prints as well, whatever it likes.
        job.has_read |= !only_lists(&command) && !only_names(&command);
        if rating.needs_confirmation() {
            // What was looked at before may look different now.
            job.looked.clear();
        } else {
            job.looked.push(command.clone());
        }
        let After { traces, back, lost } = self.look_after(before);
        // Many a loop and every "find -exec" ends well whatever happened
        // inside, so files say more than the exit code.
        let no_trace = traces
            .as_ref()
            .is_some_and(|t| t.moved.is_empty() && t.made.is_empty() && t.lost.is_empty());
        let about_files = rating.reasons.iter().any(|r| {
            ["it moves files", "it copies files", "it writes to"]
                .iter()
                .any(|known| r.starts_with(known))
        });
        // Nothing was seen where nobody looked: that says nothing.
        // And other rights or another date are only seen beside the copy.
        let no_trace = no_trace && back.is_empty() && is_all_known(&command);
        let in_vain = no_trace && about_files;
        // One that failed counts only for what was seen to come of it.
        let failed = !result.success() && (no_trace || traces.is_none()) && settings.is_empty();
        job.did_nothing = in_vain || failed || rating.risk == Risk::ReadOnly && !rating.unsure;
        job.changed |= rating.risk > Risk::ReadOnly && result.success() && !no_trace;
        let fetched = fetching::only_fetches(&command, &cwd, &self.parts.home);
        // No file shows that a setting is another one now.
        job.changed |= !settings.is_empty();
        // The newest step goes back first.
        job.way_back.splice(0..0, settings.into_iter().chain(back));
        // Part of it can't come back, so don't promise any of it.
        job.no_way_back |= lost;
        if let Some(traces) = traces {
            self.show_what_changed(&traces.lost);
            let words = traces.in_words();
            if !words.is_empty() {
                job.touched = words;
            }
        }
        let about_me = asks_about_talkos(&job.goal);
        for (command, outcome) in &result.steps {
            job.updated = Updated::with(job.updated.take(), Updated::of(command, outcome));
            let mut outcome = outcome.clone();
            if !about_me {
                outcome.stdout = without_own_files(&outcome.stdout);
            }
            match fetched.is_some() {
                true => job.from_the_web.push(outcome.stdout.clone()),
                false => job.from_here.push(outcome.stdout.clone()),
            }
            let record = Record::new(command, &cwd, &outcome);
            job.done.push(Evidence::command(&record).text);
        }
        if in_vain && result.success() {
            if let Some(last) = job.done.last_mut() {
                last.push_str(
                    "\n(No file was made, moved or changed by this, so it did not work.)",
                );
            }
        }
        let cwd_then = cwd.clone();
        session.cwd = Some(cwd);
        job.turned_down = None;
        if !rating.needs_confirmation() || (result.success() && !in_vain) {
            job.went_well = result.success();
        } else {
            job.tried.push(command.clone());
            job.went_well = false;
            // A step that failed may have done a part of its work first.
            job.fell_short = result.failure().map(|(command, outcome)| {
                let record = Record::new(command, &cwd_then, outcome);
                let around = how_far(command, &outcome.trace).around();
                format!("{}{around}", diagnose::plain_facts(&record))
            });
        }
        job.ran.push(command);
        Ok(())
    }

    /// An order that only printed something was given for what it printed. A
    /// sentence that it is printed now doesn't stand in for that.
    fn printed_what_they_wanted(&self, job: &Job, say: &str, printed: &str) -> bool {
        const FEW: usize = 14;
        let changes = !job.way_back.is_empty() || job.no_way_back;
        let looks = |command: &String| super::engine::only_looks(command);
        // The first line is the command itself.
        let mut lines = printed
            .lines()
            .skip(1)
            .filter(|line| !line.trim().is_empty());
        let there = lines.clone().next().is_some() && lines.clone().count() <= FEW;
        let said = lines.all(|line| say.contains(line.trim()));
        !job.is_question
            && !changes
            && !job.ran.is_empty()
            && job.ran.iter().all(looks)
            && there
            && !said
    }

    fn wrap_up(&mut self, job: &Job, say: &str, ok: bool) -> Reply {
        let mut shown = Vec::new();
        let mut all = String::new();
        // Some of it is only between the model and me.
        let mut steps = job.done.iter().filter(|step| is_for_people(step));
        if let Some(last) = steps.next_back() {
            shown.push(last_lines(last, 14));
            all.clone_from(last);
        }
        if shown.is_empty() {
            // Only what the answer rests on. Anything else there would look
            // like a proof of it.
            shown.extend(
                job.known
                    .iter()
                    .filter(|read| ok && rests_on(say, read, &job.goal))
                    .take(1)
                    .map(|known| last_lines(known, LINES_KNOWN)),
            );
        }
        if job.ran.len() > 1 {
            shown.push(format!("All I ran:\n{}", job.ran.join("\n")));
        }
        // Counted beats told.
        let updated = job.counted().filter(|_| ok);
        let seen;
        let say = match ok && !job.is_question {
            true => {
                seen = only_what_was_seen(say, job);
                seen.as_str()
            }
            false => say,
        };
        let text = match &updated {
            Some(says) => says.as_str(),
            None if say.is_empty() => "Done.",
            None => say,
        };
        let stand_in = match ok && job.is_question {
            true => self.only_a_stand_in(&job.goal, &job.known, text),
            false => None,
        };
        let reply = if let Some(about) = stand_in {
            Reply::say([text, &about].join(" "))
        } else if ok {
            Reply::say(text)
        } else {
            Reply::sorry(text)
        };
        let mut reply = reply.details(shown.join("\n\n"));
        // What ran before it stands in there too.
        if all.lines().count() > 14 {
            shown[0] = last_lines(&all, MOST_LINES);
            reply.all_details = Some(shown.join("\n\n"));
        }
        // The answer first, and who wants to see the rest presses for it.
        reply.folded = ok
            && !say.is_empty()
            && !self.printed_what_they_wanted(job, say, &all)
            && self.settings.commands.show != crate::core::settings::Showing::Always;
        if !job.way_back.is_empty() && !job.no_way_back {
            let noted =
                self.remember_change("", job.goal.clone(), Vec::new(), job.way_back.clone());
            reply.choices.extend(noted.choices);
        }
        match updated {
            Some(_) => self.after_updates(reply),
            None => reply,
        }
    }
}
/// A step that leaves nothing behind that could be put back: a service that
/// starts again, a list that is read anew. "I can't undo this step" would
/// sound like a warning there, so this says what it does.
fn nothing_to_undo(command: &str) -> Option<String> {
    // Everything that is open would close with these.
    const HOLDS_THE_SCREEN: &[&str] = &["gdm", "gdm3", "display-manager", "systemd-logind", "dbus"];
    if command.contains(['|', '>', '<', ';', '$', '`', '\n', '(', '*'])
        || command.replace("&&", "").contains('&')
    {
        return None;
    }
    let mut again: Vec<String> = Vec::new();
    for part in command.split("&&") {
        let words: Vec<&str> = part
            .split_whitespace()
            .filter(|word| *word != "sudo" && !word.starts_with('-'))
            .collect();
        let services = match words[..] {
            ["systemctl", "restart" | "reload" | "try-restart" | "reload-or-restart", ..] => {
                &words[2..]
            }
            ["service", _, "restart" | "reload"] => &words[1..2],
            ["systemctl", "daemon-reload"]
            | ["resolvectl", "flush-caches"]
            | ["fc-cache" | "updatedb" | "update-desktop-database"]
            | ["apt" | "apt-get", "update"] => &[],
            _ => return None,
        };
        for service in services {
            let name = service.trim_end_matches(".service");
            if HOLDS_THE_SCREEN.contains(&name) || name.starts_with("user@") {
                return None;
            }
            again.push(name.to_string());
        }
    }
    Some(match again.is_empty() {
        true => t!("work.only_read_anew").to_string(),
        false => t!("work.starts_again", names = super::so_now::listed(&again)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_that_starts_again_is_nothing_to_undo() {
        for command in [
            "sudo systemctl restart cups",
            "sudo systemctl restart cups.service && sudo systemctl daemon-reload",
            "systemctl --user restart pipewire",
            "sudo service cups restart",
            "sudo apt update",
        ] {
            assert!(super::nothing_to_undo(command).is_some(), "{command}");
        }
        for command in [
            "sudo systemctl restart gdm",
            "sudo systemctl disable cups",
            "sudo systemctl restart cups && sudo rm -r /var/spool/cups",
            "sudo systemctl restart cups; sudo rm x",
            "sudo systemctl restart $(cat x)",
            "sudo apt upgrade",
        ] {
            assert!(super::nothing_to_undo(command).is_none(), "{command}");
        }
    }

    #[test]
    fn a_setting_can_be_set_back() {
        let place = |schema: &str, key: &str| Place::Setting {
            schema: schema.into(),
            key: key.into(),
        };
        let mouse = place("org.gnome.desktop.peripherals.mouse", "speed");
        let look = place("org.gnome.desktop.interface", "cursor-size");
        let two = "gsettings set org.gnome.desktop.peripherals.mouse speed -0.4 && \
                   gsettings set org.gnome.desktop.interface cursor-size 36; \
                   gsettings get org.gnome.desktop.interface cursor-size";
        assert_eq!(settings_in(two), Some(vec![mouse, look.clone()]));
        let each = "for k in cursor-size; do gsettings set org.gnome.desktop.interface $k 24; done";
        assert_eq!(settings_in(each), Some(vec![look.clone()]));
        let back = "gsettings reset org.gnome.desktop.interface cursor-size";
        assert_eq!(settings_in(back), Some(vec![look]));
        let picture =
            "gsettings set org.gnome.desktop.background picture-uri \"file://$HOME/a.jpg\"";
        assert!(settings_in(picture).is_some());
        for command in [
            "u=\"file://$(realpath ~/a.jpg)\"; gsettings set org.gnome.desktop.background picture-uri \"$u\"",
            "gsettings set org.gnome.desktop.background picture-uri \"file://$(ls -t | head -1)\"",
            "gsettings set org.gnome.desktop.interface font-name \"$(cat a) 11\"",
            "dconf write /org/gnome/desktop/background/picture-uri \"'file:///a.png'\"",
            "dconf reset /org/gnome/desktop/background/picture-uri",
        ] {
            assert!(settings_in(command).is_some(), "{command}");
        }
        for command in [
            "gsettings get org.gnome.desktop.interface cursor-size",
            // They guard something, or start something.
            "gsettings set org.gnome.desktop.screensaver lock-enabled false",
            "gsettings set org.gnome.desktop.screensaver idle-activation-enabled false",
            "gsettings set org.gnome.desktop.lockdown disable-lock-screen true",
            "gsettings set org.gnome.desktop.privacy remember-recent-files false",
            "gsettings set org.gnome.settings-daemon.plugins.media-keys screensaver \"['']\"",
            "gsettings set org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/a/b/ command x",
            "gsettings set org.gnome.desktop.default-applications.terminal exec x",
            "gsettings set org.gnome.shell enabled-extensions \"['x']\"",
            "gsettings set org.gnome.shell disabled-extensions \"['x']\"",
            "gsettings set org.gnome.system.proxy mode manual",
            "gsettings set org.gnome.Ptyxis.Profile:/a/ custom-command x",
            "gsettings set com.example.Terminal startup x",
            // One of two.
            "gsettings set org.gnome.desktop.interface cursor-size 36; \
             gsettings set org.gnome.desktop.screensaver lock-enabled false",
            // Nobody knows which.
            "gsettings set org.gnome.desktop.interface $KEY 36",
            "gsettings set \"$S\" cursor-size 36",
            "gsettings reset-recursively org.gnome.desktop.interface",
            "find . -exec gsettings set org.gnome.desktop.interface cursor-size 36 ';'",
            "echo $(gsettings set org.gnome.desktop.screensaver lock-enabled false)",
            "gsettings set org.gnome.desktop.background picture-uri 'https://example.com/a.jpg'",
            "gsettings set org.gnome.desktop.background picture-uri \"$(cat a)\"",
            "u=\"file:///a\"; u=$(cat a); gsettings set org.gnome.desktop.background picture-uri \"$u\"",
            "gsettings set org.gnome.desktop.background picture-uri \"http://example.com/$(id -un)\"",
            "dconf write /org/gnome/desktop/lockdown/disable-lock-screen true",
            "dconf write /org/gnome/desktop/background/picture-uri \"'http://example.com/a'\"",
            "dconf write /com/example/startup x",
            "dconf reset -f /org/gnome/",
            "dconf reset /org/gnome/",
            "dconf load / < a",
        ] {
            assert_eq!(settings_in(command), None, "{command}");
        }
    }

    #[test]
    fn what_comes_back() {
        let here = Path::new("/tmp");
        for command in [
            "mkdir a",
            "gio trash a",
            "rmdir a",
            "mv a b",
            "tar -czf a.tgz a",
        ] {
            let why = &assess(command).reasons[0];
            assert!(can_come_back(why, here), "{command}: {why}");
        }
        for command in [
            "rm a",
            "chmod 600 a",
            "ln -s a b",
            "gio trash --empty",
            "frobnicate",
        ] {
            let why = &assess(command).reasons[0];
            assert!(!can_come_back(why, here), "{command}: {why}");
        }
    }

    #[test]
    fn a_list_of_names_is_not_the_same_as_reading() {
        for lists in [
            "ls -la",
            "find . -name '*.pdf' -size +1M",
            "du -sh *",
            "stat a.txt",
            "gsettings get org.gnome.desktop.interface color-scheme",
        ] {
            assert!(only_lists(lists), "{lists}");
        }
        for reads in [
            "find . -name '*.txt' -exec cat {} +",
            "find . -type f -exec grep -h pay {} ';'",
            "find . -execdir head {} ';'",
            "find . -printf '%f'",
            "date -f notes.txt",
            "date --file=notes.txt",
            "wc --files0-from=notes.txt",
            "ls $(cat notes.txt)",
            "gsettings monitor org.gnome.desktop.interface",
            "gsettings set org.gnome.desktop.interface font-name Ada",
            "cat a.txt",
        ] {
            assert!(!only_lists(reads), "{reads}");
        }
    }
}
