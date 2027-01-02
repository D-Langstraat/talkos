//! Working out what someone meant, and learning it.
//!
//! People shouldn't have to find the words TalkOS knows. So words it doesn't
//! know are tried in other ways first, and when it still gets it wrong, "I
//! meant the folder" puts it right and is remembered. What was learned only
//! ever stands for another request, which goes the same way as if it had been
//! typed: whatever needs a yes still asks for it.

use super::again;
use super::did_that;
use super::engine::{confirmation, is_known_exactly, Assistant, Confirmation};
use super::front;
use super::instead::{self, Instead};
use super::intent::{FileChange, Intent};
use super::my_data;
use super::names;
use super::open_parts;
use crate::core::desktop::preferences;

use super::reading::{self};
use super::relabel;
use super::reply::Reply;
use super::settings;
use super::slips;
use super::understand::{exactly, understand as built_in};
use super::whereis;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::files::find::{self, Query};
use crate::core::paths;
use crate::core::theme::Theme;
use crate::core::ways::How;
use crate::t;
use std::collections::HashSet;
use std::sync::OnceLock;

pub(super) const SHOW_WAYS: &str = "show how i say things";
pub(super) const FORGET_WAYS: &str = "forget how i say things";

pub(super) const START_OVER: &str = "put back the phrases you came with";

/// What they want with the phrases that he knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phrases {
    /// To see what I picked up of how they talk.
    Show,
    Forget,
    /// Those that everybody starts with, as they came.
    PutBack,
}

pub(super) fn about_ways(text: &str) -> Option<Phrases> {
    let low = text.trim().to_lowercase();
    if low == START_OVER {
        return Some(Phrases::PutBack);
    }
    let theirs = [
        "how i say things",
        "how i talk",
        "how i speak",
        "the way i talk",
        "the way i say things",
        "my way of talking",
        "my ways of saying things",
        "my way of saying things",
    ];
    if !theirs.iter().any(|t| low.contains(t)) || low.split(' ').count() > 12 {
        return None;
    }
    let has = |words: &[&str]| {
        low.split(|c: char| !c.is_alphanumeric())
            .any(|w| words.contains(&w))
    };
    if has(&["forget", "delete", "clear", "erase", "drop", "remove"]) {
        return Some(Phrases::Forget);
    }
    has(&["show", "list", "what", "see", "learned", "know"]).then_some(Phrases::Show)
}

/// Something new that a request started, and that a correction ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Made {
    Plan(i64),
    Timer(i64),
}

/// What was asked last, for "I meant the other one".
#[derive(Debug, Clone, Default)]
pub(super) struct Before {
    /// The request, as it was understood.
    pub text: String,
    /// It changed something that can be put back.
    pub changed: bool,
    pub made: Option<Made>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Correction {
    /// "I meant the folder."
    Meant(String),
    /// "Not beans, I meant beets."
    Instead(Instead),
    /// "Sorry, 25." Only after something with a number in it.
    Value(String),
    /// "Not that." What then, isn't said.
    NotThat,
    /// Don't keep what was just learned.
    DontKeep,
}

pub(super) fn correction(text: &str) -> Option<Correction> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    if ["don't remember that meaning", "forget that meaning"].contains(&low) {
        return Some(Correction::DontKeep);
    }
    let plain: String = low.replace([',', '\''], "");
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare = ["no ", "nope ", "sorry ", "actually ", "oops ", "paco "]
        .iter()
        .fold(plain.as_str(), |t, start| {
            t.strip_prefix(start).unwrap_or(t)
        });
    if [
        "not that",
        "not that one",
        "not this one",
        "not it",
        "wrong one",
        "the wrong one",
        "thats the wrong one",
        "that was the wrong one",
        "thats not it",
        "thats not what i meant",
        "that isnt what i meant",
        "that is not what i meant",
        "not what i meant",
        "something else",
        "thats not what i wanted",
        "not what i wanted",
        "thats not what i asked",
        "thats not what i asked for",
        "the other one",
        "i meant the other one",
        "i wanted the other one",
        "you got that wrong",
    ]
    .contains(&bare)
    {
        return Some(Correction::NotThat);
    }
    if let Some(instead) = instead::read(text) {
        // "Not that, the one in Downloads."
        let points = [
            "that", "this", "it", "that one", "this one", "those", "them",
        ];
        return Some(
            match points.contains(&instead.was.to_lowercase().as_str()) {
                true => Correction::Meant(instead.is),
                false => Correction::Instead(instead),
            },
        );
    }
    if let Some(value) = instead::only_a_value(text) {
        return Some(Correction::Value(value));
    }
    for start in ["i meant ", "i mean ", "i was talking about ", "i wanted "] {
        let Some(at) = low.find(start) else {
            continue;
        };
        // "Do you know what I meant?" is another question.
        let before = low[..at].trim_matches([',', ' ']);
        if !["", "no", "nope", "sorry", "actually", "oops", "no sorry"].contains(&before) {
            return None;
        }
        let meant = text.trim()[at + start.len()..]
            .trim_end_matches(['.', '!', '?', ' '])
            .trim();
        let meant = match meant.to_lowercase().starts_with("to ") {
            true => &meant[3..],
            false => meant,
        };
        let vague = ["it", "that", "this", "what i said", "well"];
        return (!meant.is_empty() && !vague.contains(&meant.to_lowercase().as_str()))
            .then(|| Correction::Meant(meant.to_string()));
    }
    // "No, the folder." Alone it would be a request of its own.
    let rest = low
        .strip_prefix("no, the ")
        .or_else(|| low.strip_prefix("no the "))?;
    (rest.split(' ').count() <= 4).then(|| Correction::Meant(format!("the {rest}")))
}

/// Verbs that people use for the same thing. The first is what I know.
const SAME: &[(&str, &[&str])] = &[
    (
        "open",
        &[
            "bring up",
            "pull up",
            "start up",
            "open up",
            "fire up",
            "boot up",
            "bring me to",
            "take me back to",
            "take me to",
            "get me to",
            "get me into",
            "jump to",
            "head to",
            "let me see",
            "let me look at",
            "let me into",
            "i wanna see",
            "i want to see",
            "i wanna look at",
            "i want to look at",
            "look at",
            "view",
            "display",
            "see",
            "access",
            "go into",
            "get into",
            "go to",
            "show me",
            "show",
        ],
    ),
    (
        "make",
        &[
            "build me",
            "build",
            "create me",
            "create",
            "set up",
            "generate",
            "add",
            "start",
            "give me",
            "i need",
            "i want",
            "i wanna have",
        ],
    ),
    (
        "delete",
        &[
            "get rid of",
            "throw away",
            "throw out",
            "trash",
            "toss",
            "bin",
            "chuck",
            "erase",
            "remove",
            "wipe",
        ],
    ),
];

/// The same request in other words, the likeliest first.
pub(super) fn other_ways(text: &str) -> Vec<String> {
    let text = text.trim().trim_end_matches(['.', '!', '?', ' ']);
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let mut ways = Vec::new();
    if let Some(here) = super::elsewhere::in_words_from_here(text) {
        ways.push(here);
    }
    if let Some(job) = settings::without_the_way_there(text) {
        ways.push(job.clone());
        ways.extend(other_ways(&job));
    }
    if let Some(bare) = again::without_chatter(text) {
        ways.push(bare.clone());
        ways.extend(other_ways(&bare));
    }
    for (known, others) in SAME {
        let Some(rest) = others.iter().find_map(|other| {
            low.strip_prefix(other)
                .filter(|rest| rest.starts_with(' '))
                .map(|rest| &text[text.len() - rest.len()..])
        }) else {
            continue;
        };
        let rest = rest.trim();
        let first = rest.split(' ').next().unwrap_or_default().to_lowercase();
        let new = ["a", "an", "another", "new", "some", "one"].contains(&first.as_str());
        // What gets made is new, and what is there already isn't.
        if (*known == "make") == new {
            ways.push(format!("{known} {rest}"));
        }
    }
    for (start, end) in [
        ("what's in ", ""),
        ("whats in ", ""),
        ("what is in ", ""),
        ("what's inside ", ""),
        ("whats inside ", ""),
        ("what do i have in ", ""),
        ("what have i got in ", ""),
        ("list ", ""),
    ] {
        if let Some(name) = low.strip_prefix(start).and_then(|r| r.strip_suffix(end)) {
            let name = without_kind(name).0;
            ways.push(format!("show me what's in my {name} folder"));
        }
    }
    ways
}

/// "The folder Trips" is Trips, and has to be a folder.
pub(super) fn without_kind(said: &str) -> (&str, Option<find::Kind>) {
    let mut said = said.trim();
    for start in ["the ", "my ", "that ", "our "] {
        said = strip(said, start);
    }
    for (word, kind) in [
        ("folder ", Some(find::Kind::Folder)),
        ("directory ", Some(find::Kind::Folder)),
        ("file ", None),
        ("document ", None),
    ] {
        let rest = strip(said, word);
        if rest.len() < said.len() {
            let rest = strip(strip(rest, "called "), "named ");
            return (rest, kind);
        }
    }
    let low = said.to_lowercase();
    for end in [" folder", " directory"] {
        if low.ends_with(end) {
            return (&said[..said.len() - end.len()], Some(find::Kind::Folder));
        }
    }
    (said, None)
}

fn strip<'a>(text: &'a str, start: &str) -> &'a str {
    match text.get(..start.len()) {
        Some(head) if head.eq_ignore_ascii_case(start) && text.len() > start.len() => {
            text[start.len()..].trim_start()
        }
        _ => text,
    }
}

/// What a request was about: "open taxes" was about taxes.
pub(super) fn target(text: &str) -> Option<String> {
    let name = match built_in(text) {
        Some(Intent::Open(target) | Intent::ToWindow(target) | Intent::ReadFolder(target)) => {
            target
        }
        Some(Intent::Files(FileChange::List(target))) => target,
        Some(Intent::Files(FileChange::Trash { what, .. })) => what,
        Some(Intent::Files(FileChange::MakeFolder { name, .. })) => name,
        Some(Intent::FindFiles(request)) => request.words.join(" "),
        Some(_) => return None,
        None => match whereis::asked(text) {
            Some((name, _)) => name,
            None => {
                let ways = other_ways(text);
                return ways
                    .iter()
                    .find(|way| built_in(way).is_some())
                    .and_then(|way| target(way));
            }
        },
    };
    let name = without_kind(&name).0.to_string();
    (!name.is_empty()).then_some(name)
}

/// The top bar is not the dock. Whoever says one of them never meant the other,
/// however near it came and whatever they pressed when nothing else was there.
pub(super) fn names_another_thing(said: &str, meant: &str) -> bool {
    const THINGS: &[&[&str]] = &[
        &["top bar", "upper bar", "menu bar"],
        &["dock", "taskbar", "task bar", "launcher"],
        &["clock", "time"],
        &["wallpaper", "background"],
        &["sound", "volume", "speakers", "audio"],
        &["microphone", "mic"],
        &["brightness"],
        &["night light"],
        &["mouse", "pointer", "cursor"],
        &["touchpad", "trackpad"],
        &["keyboard"],
        &["wifi", "wi-fi", "network", "internet"],
        &["bluetooth"],
        &["printer"],
        &["trash", "bin"],
        &["screen lock", "lock screen"],
        &["notifications"],
        &["firefox"],
        &["chrome"],
        &["terminal"],
    ];
    let in_words = |text: &str| {
        let low = text.to_lowercase();
        let words = low.split(|c: char| !c.is_alphanumeric() && c != '-');
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        [" ", &words.join(" "), " "].concat()
    };
    let (said, meant) = (in_words(said), in_words(meant));
    let names = |text: &str| -> Vec<usize> {
        let is_in = |one: &&str| text.contains(&[" ", one, " "].concat());
        let all = THINGS.iter().enumerate();
        all.filter(|(_, names)| names.iter().any(&is_in))
            .map(|(at, _)| at)
            .collect()
    };
    let (theirs, ours) = (names(&said), names(&meant));
    !theirs.is_empty() && !ours.is_empty() && !theirs.iter().any(|one| ours.contains(one))
}

/// It only shows something, and what it asks then is about the next step.
fn shows(request: &str) -> bool {
    reading::of(request).is_some_and(|reading| reading.looks)
}

/// Longer than this is a letter and not a way to say something.
const LONGEST_KEPT: usize = 60;

/// "Play something by them" became "play Blue Door by them" that day, and a
/// folder got the name that came to his mind. Next time it may be another one,
/// so a name or a number in the order that nobody said is no part of the wish.
///
/// What he calls things himself is something else: "make it quiet" is "mute the
/// sound", every time.
fn picks_one(said: &str, meant: &str, apps: &[App]) -> bool {
    let words = |text: &str| -> Vec<String> {
        let low = text.to_lowercase();
        low.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty() && !front::is_small(word))
            .map(String::from)
            .collect()
    };
    let has_digit = |word: &str| word.contains(|c: char| c.is_ascii_digit());
    let said = words(said);
    // Typed in a hurry, it is still the same word.
    let is_said = |word: &String| {
        said.iter().any(|one| {
            let apart = match word.chars().count() {
                0..=3 => 0,
                4..=6 => 1,
                _ => 2,
            };
            one == word || !has_digit(word) && crate::core::text::edit_distance(one, word) <= apart
        })
    };
    let plays = meant.trim().to_lowercase().starts_with("play ");
    // Of a file its name counts, and not where it lies or of what kind it is.
    let file = meant
        .rsplit_once('/')
        .map(|(_, name)| name.trim_matches(['"', '\'']));
    if let Some(name) = file.filter(|name| !name.is_empty()) {
        let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
        return words(name).iter().any(|word| !is_said(word));
    }
    let ours = words_of_his_own();
    let app = |word: &String| apps.iter().any(|app| words(&app.name).contains(word));
    words(meant).iter().any(|word| {
        let is_ours = if plays {
            ["play", "music", "song", "songs", "random", "something"].contains(&word.as_str())
        } else {
            ours.contains(word) || app(word)
        };
        !is_said(word) && (has_digit(word) || !is_ours)
    })
}

/// Every word that stands in an order of his own: the ones he starts with, one
/// for each thing that he can do, and the names of the settings.
fn words_of_his_own() -> &'static HashSet<String> {
    static WORDS: OnceLock<HashSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let start = crate::core::ways::list().flat_map(|(said, meant)| [said, meant]);
        let can = super::abilities::requests();
        let set = preferences::names();
        let all = start.chain(can).map(str::to_lowercase);
        let all = all.chain([set.to_lowercase()]);
        all.flat_map(|line| {
            let words = line.split(|c: char| !c.is_alphanumeric());
            words.map(String::from).collect::<Vec<_>>()
        })
        .collect()
    })
}

/// "On the 28th" is what "tomorrow" meant that day, and no other.
fn only_that_day(said: &str, meant: &str) -> bool {
    const DAYS: &[&str] = &[
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "today",
        "tonight",
        "tomorrow",
        "yesterday",
    ];
    let said = said.to_lowercase();
    let mut words = meant.split(|c: char| !c.is_alphanumeric());
    words.any(|word| {
        let word = word.to_lowercase();
        let year = word.len() == 4 && word.starts_with("20") && word.parse::<u16>().is_ok();
        (year || DAYS.contains(&word.as_str())) && !said.contains(&word)
    })
}

impl Assistant {
    /// A model worked out what was meant. Whether it was right shows in what
    /// they say next.
    pub(super) fn note_what_it_meant(&mut self, said: &str, meant: &str, reply: &Reply) {
        if reply.so_already || names_another_thing(said, meant) {
            return;
        }
        let pair = Some((said.to_string(), meant.to_string()));
        // "Shall I?" about the very thing: a yes to that is a yes to this too.
        if reply.asks
            && confirmation(reply.choices.first().map_or("", |c| &c.say))
                .is_some_and(|c| c != Confirmation::No)
            || reply.choices.first().is_some_and(|c| c.say == meant)
        {
            self.offered = pair;
        } else if reply.ok && !reply.missed && (!reply.asks || shows(meant)) {
            self.took_it_for = pair;
        }
    }

    /// Before the next thing they say is read: did they object to what I took
    /// the last one for? An offer that they take is given back.
    pub(super) fn what_it_meant(&mut self, text: &str) -> Option<(String, String)> {
        // "Why did you ask me that?" is no answer yet.
        if self.offered.is_some()
            && (did_that::asks_what_for(text) || did_that::understand(text).is_some())
        {
            return None;
        }
        let offered = self.offered.take();
        let low = text.trim().to_lowercase();
        let yes = |meant: &str| {
            // "Open Firefox", typed instead of a yes, is one too.
            let took = |said: &str| reading::of(said).map(|reading| reading.took);
            text.trim() == meant
                || confirmation(text).is_some_and(|c| c != Confirmation::No)
                || took(meant).is_some_and(|deed| took(text) == Some(deed))
        };
        let agrees = offered.as_ref().is_some_and(|(_, meant)| yes(meant));
        let objects = self.corrects(text)
            || confirmation(text) == Some(Confirmation::No)
            || again::understand(text).is_some()
            || ["no", "not", "wrong", "stop", "undo", "wait", "don't"]
                .contains(&low.split([' ', ',', '.', '!']).next().unwrap_or_default());
        match self.took_it_for.take() {
            Some((said, meant)) if !objects => self.pick_up(&said, &meant, How::Done),
            // The same guess isn't made twice.
            Some((said, meant)) if !low.starts_with("wait") && !low.starts_with("stop") => {
                self.take_note_it_was_wrong(&said, &meant, How::Undone);
            }
            _ => {}
        }
        if let Some((said, meant)) = &offered {
            if objects {
                self.take_note_it_was_wrong(said, meant, How::No);
            } else if !agrees {
                self.take_note_it_was_wrong(said, meant, How::PassedOver);
            }
        }
        offered.filter(|_| agrees)
    }

    fn take_note_it_was_wrong(&mut self, said: &str, meant: &str, how: How) {
        let short = said.split_whitespace().count() <= LONGEST_KEPT;
        if self.is_private() || !short {
            return;
        }
        if let Err(e) = self.learned.was_wrong(said, meant, how, &self.parts.memory) {
            self.log("WARN", &format!("a wrong guess wasn't kept: {e}"));
        }
    }

    /// Remember how they say this.
    pub(super) fn pick_up(&mut self, said: &str, meant: &str, how: How) {
        let short = said.split_whitespace().count() <= LONGEST_KEPT;
        let taught = matches!(how, How::Told | How::Corrected);
        let picked = !taught && picks_one(said, meant, &(self.parts.apps)());
        let useful = !only_that_day(said, meant) && !picked;
        let command = matches!(
            exactly(meant),
            Some(Intent::Command(_) | Intent::Several(_))
        );
        if self.is_private() || !short || !useful || command || names_another_thing(said, meant) {
            return;
        }
        // Home has another name on another computer.
        let meant = meant.replace(&format!("{}/", self.parts.home.display()), "~/");
        if let Err(e) = self.learned.pick_up(said, &meant, how, &self.parts.memory) {
            self.log("WARN", &format!("a way to say things wasn't kept: {e}"));
        }
    }

    pub(super) fn about_their_ways(&mut self, text: &str) -> Option<Reply> {
        if let Some(id) = super::how_they_talk::one_to_forget(text) {
            return Some(self.forget_one_phrase(id));
        }
        let wants = about_ways(text)?;
        if wants == Phrases::PutBack {
            return Some(match self.learned.back_to_the_start() {
                Ok(()) => Reply::say(t!("how_you_talk.as_they_came")),
                Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
            });
        }
        if wants == Phrases::Show {
            let mut ways = self.shortcuts_in_words();
            ways.extend(self.learned.ways());
            ways.extend(self.titles_they_gave());
            if ways.is_empty() {
                return Some(Reply::say(t!("meant.i_havent_picked_up_any_of")));
            }
            let mut reply = Reply::say(t!("meant.what_you_say_and_what_i"));
            reply.about_them = true;
            return Some(
                reply
                    .details(ways.join("\n"))
                    .choice(t!("meant.forget_these"), FORGET_WAYS),
            );
        }
        self.forget_titles_they_gave();
        Some(match self.learned.forget_ways() {
            Ok(_) => Reply::say(t!("meant.forgotten_ill_start_over_with_how")),
            Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
        })
    }

    /// Whether this is a request as it stands, or in other words for it.
    /// Every word of it finds its place in something to do with the desktops.
    pub(super) fn is_about_desktops(&self, text: &str) -> bool {
        let names = self.desktop_names.clone().unwrap_or_default();
        super::desktop_words::understand(text, &names).is_some()
    }

    pub(super) fn knows(&self, text: &str) -> bool {
        preferences::word_for_word(text).is_some()
            || self.wants_a_shortcut(text).is_some()
            || self.timer_wish(text).is_some()
            || self.is_about_desktops(text)
            || self.wants_another_picture(text)
            || [
                super::speaking_up::TELL_ME_AGAIN,
                super::frustrated::FORGET_ALL,
            ]
            .contains(&text)
            || again::understand(text).is_some()
            || open_parts::read(text, &(self.parts.apps)()).is_some()
            || names::folder_named(text).is_some()
            || my_data::understand(text, None).is_some()
            || whereis::asked(text).is_some()
            || relabel::understand(text, &Theme::load(), &[], None).is_some()
            || self.would_find(text)
            || other_ways(text).iter().any(|way| self.would_find(way))
    }

    /// A request that I know, about something that is there. Without that, a
    /// guess would open something nobody asked for.
    fn would_find(&self, way: &str) -> bool {
        let Some(intent) = exactly(way) else {
            return is_known_exactly(way);
        };
        // A rule of its own reads this before the general ones do.
        if reading::has_a_rule(way) {
            return true;
        }
        let there = |name: &str| {
            let (name, kind) = without_kind(name);
            let called = |hit: &find::Hit| {
                let path = &hit.path;
                [path.file_name(), path.file_stem()]
                    .into_iter()
                    .flatten()
                    .any(|own| own.to_string_lossy().eq_ignore_ascii_case(name))
            };
            // The way to it says which one is meant.
            let way = self.parts.home.join(paths::expand_home(name));
            name.contains('/') && way.exists()
                || self.has_settings_for(name)
                || names::folder_named(name).is_some()
                || self.hits_for(name).iter().any(called)
                || kind.is_none() && matches!(self.app_called(name), Found::One(_))
        };
        match intent {
            Intent::Open(target) => there(&target),
            Intent::Files(FileChange::List(folder)) => self.folder(&folder).is_some(),
            Intent::Files(FileChange::Trash { what, .. }) => there(&what),
            Intent::Files(
                FileChange::Move { from, .. }
                | FileChange::Copy { from, .. }
                | FileChange::Duplicate { from, .. },
            ) => there(&from),
            // Which windows are open isn't looked up for a guess.
            Intent::Windows(_) | Intent::ToWindow(_) => slips::likeliest(way).is_none(),
            _ => true,
        }
    }

    pub(super) fn app_called(&self, name: &str) -> Found {
        apps::find(&(self.parts.apps)(), name)
    }

    /// The only file or folder with exactly this name.
    pub(super) fn one_called(&self, name: &str) -> Option<std::path::PathBuf> {
        let mut hits = self
            .hits_for(name)
            .into_iter()
            .filter(|hit| hit.is_called(name));
        let one = hits.next()?;
        hits.next().is_none().then_some(one.path)
    }

    /// Files and folders with these words in their own name.
    pub(super) fn files_with_words(&self, name: &str) -> Vec<find::Hit> {
        self.hits_for(without_kind(name).0)
    }

    fn hits_for(&self, name: &str) -> Vec<find::Hit> {
        let query = Query {
            words: name.split_whitespace().map(str::to_string).collect(),
            ..Query::default()
        };
        self.files_in(&self.parts.home, &query, 5)
    }

    /// Whether they put right what was asked last.
    pub(super) fn corrects(&self, text: &str) -> bool {
        match correction(text) {
            Some(Correction::Instead(part)) => {
                let last = self.before.as_ref();
                last.is_some_and(|before| part.in_request(&before.text).is_some())
            }
            Some(Correction::Value(value)) => {
                let last = self.before.as_ref();
                last.is_some_and(|before| instead::same_sort(&before.text, &value).is_some())
            }
            other => other.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_of_that_day_is_no_part_of_the_wish() {
        for (said, meant) in [
            (
                "play something by the harbor cats",
                "play Blue Door by the Harbor Cats",
            ),
            ("put on a movie", "play The Long Pier"),
            ("open my newest letter", "open ~/Documents/to-the-bank.txt"),
            ("a bit louder", "set the volume to 65"),
            ("whats it like out there", "weather in Bergen"),
        ] {
            assert!(picks_one(said, meant, &[]), "{said}");
        }
        for (said, meant) in [
            ("play the harbr cats", "play the harbor cats"),
            ("make it quiet", "mute the sound"),
            ("lights out", "turn on dark mode"),
            ("letters bigger pls", "make the text size bigger"),
            ("volume 65", "set the volume to 65"),
            ("put some music on", "play music"),
            (
                "open the shoping list",
                "open ~/Documents/Trip/shopping list.txt",
            ),
        ] {
            assert!(!picks_one(said, meant, &[]), "{said}");
        }
    }

    #[test]
    fn corrections_are_understood() {
        let meant = |text: &str| Some(Correction::Meant(text.into()));
        for (said, understood) in [
            ("I meant the folder", meant("the folder")),
            ("no, I meant Trips", meant("Trips")),
            (
                "no i meant to open the terminal",
                meant("open the terminal"),
            ),
            ("No, the folder.", meant("the folder")),
            ("Not that", Some(Correction::NotThat)),
            ("no, the other one", Some(Correction::NotThat)),
            ("that's not what I meant", Some(Correction::NotThat)),
            ("do you know what i meant", None),
            ("no", None),
            ("no, the meeting is at five and I have to leave", None),
            ("I mean it", None),
            ("i meant well", None),
        ] {
            assert_eq!(correction(said), understood, "{said}");
        }
    }

    #[test]
    fn one_thing_never_stands_for_another() {
        for (said, meant) in [
            (
                "can you move the top bar down there",
                "move the dock to the bottom",
            ),
            ("make the mic quieter", "turn the volume down"),
            ("hide the clock", "hide the dock"),
        ] {
            assert!(names_another_thing(said, meant), "{said}");
        }
        for (said, meant) in [
            ("shrink the task bar", "make the dock smaller"),
            ("its so loud in here", "turn the volume down"),
            (
                "put my launcher at the bottom",
                "move the dock to the bottom",
            ),
            ("yeet the bar", "hide the dock"),
            ("hide the clock and the dock", "hide the clock"),
        ] {
            assert!(!names_another_thing(said, meant), "{said}");
        }
    }

    #[test]
    fn other_words_for_the_same_are_tried() {
        for (said, way) in [
            ("bring up my downloads", "open my downloads"),
            (
                "build me a folder called Trips",
                "make a folder called Trips",
            ),
            ("get rid of the folder Cars", "delete the folder Cars"),
            ("what's in finance", "show me what's in my finance folder"),
        ] {
            assert!(
                other_ways(said).contains(&way.to_string()),
                "{said}: {:?}",
                other_ways(said)
            );
        }
        // Something that is there isn't made, and a new thing isn't opened.
        assert!(other_ways("i want a poem")
            .iter()
            .all(|w| w.starts_with("make")));
        assert!(other_ways("i need Firefox").is_empty());
    }

    #[test]
    fn the_kind_is_taken_off_a_name() {
        assert_eq!(without_kind("the folder Cars").0, "Cars");
        assert_eq!(without_kind("folder called Old Cars").0, "Old Cars");
        assert_eq!(without_kind("my finance folder").0, "finance");
        assert_eq!(without_kind("cars").0, "cars");
    }
}
