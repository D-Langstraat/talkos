//! Working out what someone meant, and learning it.
//!
//! People shouldn't have to find the words TalkOS knows. So words it doesn't
//! know are tried in other ways first, and when it still gets it wrong, "I
//! meant the folder" puts it right and is remembered. What was learned only
//! ever stands for another request, which goes the same way as if it had been
//! typed: whatever needs a yes still asks for it.

use super::again;
use super::did_that;
use super::engine::{
    confirmation, is_built_in, is_known_exactly, might_be_an_order, talks_or_asks, Assistant,
    Confirmation, OnProgress, Pending, Session,
};
use super::everyday;
use super::icons;
use super::instead::{self, Instead};
use super::intent::{FileChange, Intent};
use super::learned::Lesson;
use super::matches;
use super::my_data;
use super::names;
use super::nearest::only_looks;
use super::open_parts;
use super::pieces;
use super::place;
use super::reading::{self, Verdict};
use super::reply::{Progress, Reply};
use super::righted;
use super::schedule;
use super::sense;
use super::settings;
use super::slips;
use super::the_file::says_its_kind;
use super::understand::{exactly, understand as built_in};
use super::whereis;
use super::which_one;
use crate::core::desktop::apps::{self, Found};
use crate::core::files::find::{self, Query};
use crate::core::paths;
use crate::core::ways::How;
use crate::t;

/// From this many words on, a sentence says more than one of its words.
pub(super) const LONG: usize = 9;

pub(super) const SHOW_WAYS: &str = "show how i say things";
pub(super) const FORGET_WAYS: &str = "forget how i say things";

/// What I picked up of how they talk: to see it, or, when true, to forget it.
pub(super) fn about_ways(text: &str) -> Option<bool> {
    let low = text.trim().to_lowercase();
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
        return Some(true);
    }
    has(&["show", "list", "what", "see", "learned", "know"]).then_some(false)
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
    /// What they said, when that was something else.
    pub said: Option<String>,
    pub missed: bool,
    /// It changed something that can be put back.
    pub changed: bool,
    pub made: Option<Made>,
    /// Nothing came of it but words.
    pub nothing: bool,
    /// Which one it was, counted from the start.
    pub nth: usize,
}

impl Before {
    fn in_their_words(&self) -> &str {
        self.said.as_deref().unwrap_or(&self.text)
    }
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

/// What a model makes of a message right after an answer.
enum Putting {
    /// The same wish as before, in plain words.
    Right(String),
    /// A new one, or only talk.
    Else,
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

/// The last request with the correction in it, as one whole request.
fn put_right(last: &str, meant: &str) -> Option<String> {
    let (bare, _) = without_kind(meant);
    let words = meant.split_whitespace().count();
    if might_be_an_order(meant) || (words > 2 && is_built_in(meant)) {
        return Some(meant.to_string());
    }
    let old = target(last)?;
    let kind = bare.trim().to_lowercase();
    // Only the thing was wrong, and not what should happen to it.
    let deletes = matches!(
        built_in(last),
        Some(Intent::Files(FileChange::Trash { .. }))
    );
    if deletes {
        match kind.as_str() {
            "folder" | "directory" => return Some(format!("delete the {old} folder")),
            "file" | "document" | "letter" => return Some(format!("delete the file {old}")),
            _ => return Some(format!("delete {meant}")),
        }
    }
    match kind.as_str() {
        "folder" | "directory" => return Some(format!("open the {old} folder")),
        "app" | "program" | "application" => return Some(format!("open the {old} app")),
        "file" | "document" => return Some(format!("open the {old} file")),
        "website" | "site" | "page" => return Some(format!("open {old}.com")),
        "setting" | "settings" => return Some(format!("open {old} settings")),
        _ => {}
    }
    // The same request about something else.
    let at = last.to_lowercase().rfind(&old.to_lowercase())?;
    let (head, tail) = (last.get(..at)?, last.get(at + old.len()..)?);
    let head = match meant.to_lowercase().starts_with("the ") || meant.starts_with("my ") {
        true => {
            let head = head.trim_end();
            head.strip_suffix(" the")
                .or_else(|| head.strip_suffix(" my"))
                .unwrap_or(head)
                .to_string()
                + " "
        }
        false => head.to_string(),
    };
    Some(format!("{head}{meant}{tail}"))
}

/// It only shows something, and what it asks then is about the next step.
fn shows(request: &str) -> bool {
    reading::of(request).is_some_and(|reading| reading.looks)
}

/// Longer than this is a letter and not a way to say something.
const LONGEST_KEPT: usize = 60;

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
    /// Nothing I know fits these words, so try what people say for the same.
    pub(super) fn as_other_words(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // How they said other things comes first.
        let theirs = self.learned.in_their_way(text).into_iter();
        if let Some(way) = theirs.into_iter().find(|way| self.would_find(way)) {
            // They said themselves what these words stand for.
            self.whole = None;
            let reply = self.as_mended(session, &way, progress);
            if !reply.missed {
                return Some(reply);
            }
        }
        // Nearly how they said it once: I ask the first time.
        let nearly = self.learned.nearly_wants(text);
        if let Some(whole) = nearly.filter(|whole| !self.learned.is_known_wrong(text, whole)) {
            return Some(self.ask_whether(text, whole));
        }
        let way = other_ways(text)
            .into_iter()
            .find(|way| self.would_find(way));
        let Some(way) = way else {
            return self.by_its_sense(session, text, progress);
        };
        let reply = self.first_answer(session, &way, progress);
        match reply.missed {
            true => self.by_its_sense(session, text, progress),
            false => Some(reply),
        }
    }

    /// A rule caught one word of a longer sentence: "turn it down, it's loud"
    /// has a "loud" in it. All the words together know better.
    pub(super) fn second_opinion(&self, text: &str, first: &Intent) -> Option<String> {
        let words = text.split_whitespace().count();
        let simple = matches!(first, Intent::System(_) | Intent::Change(_));
        if self.sensing || !simple || words < 5 {
            return None;
        }
        let sense = self.sense_of(text).filter(|s| s.sure)?;
        let other = exactly(&sense.request)?;
        let as_simple = matches!(other, Intent::System(_) | Intent::Change(_));
        (other != *first && (as_simple || words >= LONG)).then_some(sense.request)
    }

    /// Whether the words of a long sentence say the same as what a rule made
    /// of it. A short one says little else.
    pub(super) fn agrees(&self, text: &str, first: &Intent) -> bool {
        text.split_whitespace().count() < LONG
            || self
                .sense_of(text)
                .and_then(|sense| exactly(&sense.request))
                .is_some_and(|other| other == *first)
    }

    pub(super) fn sense_of(&self, text: &str) -> Option<sense::Sense> {
        let home = self.parts.home.clone();
        let own = |said: &str| matches::own_things((self.parts.apps)(), &home, said);
        sense::of(text, &own, &everyday::is_a_place)
    }

    /// Not the wording but the words: what they stand for is enough for many
    /// requests that were never said like this before.
    fn by_its_sense(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // "Open the settings for Bluetooth" switches nothing on.
        if self.sensing || settings::wants_the_page(text) {
            return None;
        }
        let sense = self.sense_of(text)?;
        if sense.request.eq_ignore_ascii_case(text.trim()) {
            return None;
        }
        if self.learned.is_known_wrong(text, &sense.request)
            || self.leaves_out_a_name(text, &sense.request)
        {
            return None;
        }
        if pieces::changes_it_all(&sense.request) {
            self.hunch = Some(sense.request);
            return None;
        }
        let wants_to_see = ["show", "see", "tell", "list", "look", "check"]
            .iter()
            .any(|w| {
                text.to_lowercase()
                    .split_whitespace()
                    .take(5)
                    .any(|said| said == *w)
            });
        if !sense.sure && !(wants_to_see && only_looks(&sense.request)) {
            let lying = self.leaves_lying(text, &sense.request);
            if lying > 2 && self.weigh(text, &sense.request, lying, progress) == Verdict::Drop {
                return None;
            }
            // Good for a question, when nobody has a better idea.
            self.hunch = Some(sense.request);
            return None;
        }
        // Some of the words went into it. When the others say more than that,
        // it takes a look at all of them.
        let lying = self.leaves_lying(text, &sense.request);
        if lying > 0 && !only_looks(&sense.request) {
            match self.weigh(text, &sense.request, lying, progress) {
                Verdict::Do => {}
                Verdict::Ask => {
                    self.hunch = Some(sense.request);
                    return None;
                }
                what => {
                    self.only_asks |= matches!(what, Verdict::Answer | Verdict::Talk);
                    return None;
                }
            }
        }
        if !self.is_private() {
            self.log("INFO", &format!("taken as \"{}\"", sense.request));
        }
        let request = sense.request;
        let reply = self.on_a_guess(|me| me.as_mended(session, &request, progress));
        if reply.choices.first().is_some_and(|c| c.say == request) {
            self.offered = Some((text.to_string(), request.clone()));
        }
        if !reply.missed && !reply.asks {
            self.note_what_it_meant(text, &request, &reply);
        }
        (!reply.missed).then_some(reply)
    }

    /// How many words of the sentence say something and weren't needed to get
    /// to this.
    fn leaves_lying(&self, text: &str, request: &str) -> usize {
        let same = |said: &str| self.sense_of(said).is_some_and(|s| s.request == request);
        let left = reading::unused(text, request, &same);
        left.iter()
            .filter(|word| !says_its_kind(word, request))
            .count()
    }

    /// A model worked out what was meant. Whether it was right shows in what
    /// they say next.
    pub(super) fn note_what_it_meant(&mut self, said: &str, meant: &str, reply: &Reply) {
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
        // What they say to a guess counts for the next question of its kind.
        // Going on with something else says nothing of it.
        let guessed = offered.is_none() && self.took_it_for.is_some();
        match (offered.is_some(), objects) {
            (true, false) if agrees => self.the_guess_was(true),
            (true, false) => self.guess_of = None,
            _ if objects && !low.starts_with("wait") => self.the_guess_was(false),
            _ if guessed => self.guess_of = None,
            _ => {}
        }
        let came_after = std::mem::take(&mut self.came_after);
        match self.took_it_for.take() {
            // "And in London" means something else after another line.
            Some(_) if !objects && came_after && self.only_there => {}
            Some(pair) if !objects && came_after => self.to_read_alone.push(pair),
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
        let useful = !only_that_day(said, meant);
        let command = matches!(
            exactly(meant),
            Some(Intent::Command(_) | Intent::Several(_) | Intent::Nuke)
        );
        if self.is_private() || !short || !useful || command {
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
        if text.trim() == super::how_they_talk::FORGET_QUESTIONS {
            return Some(self.forget_questions());
        }
        let forgets = about_ways(text)?;
        if !forgets {
            let mut ways = self.shortcuts_in_words();
            ways.extend(self.learned.ways());
            ways.extend(self.titles_they_gave());
            if ways.is_empty() {
                return Some(Reply::say(t!("meant.i_havent_picked_up_any_of")));
            }
            return Some(
                Reply::say(t!("meant.what_you_say_and_what_i"))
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

    /// What it may have been, when nothing better came. Something that only
    /// shows how things are is shown right away, with what I took it for, and
    /// for anything else I ask first.
    pub(super) fn go_by_the_hunch(
        &mut self,
        session: &mut Session,
        text: &str,
        reply: Reply,
        progress: OnProgress,
    ) -> Reply {
        let looks = self
            .hunch
            .clone()
            .filter(|request| only_looks(request) && !reply.ok && !reply.asks && !self.sensing)
            .filter(|request| !super::fits::leaves_most(text, request));
        if let Some(request) = looks {
            let mut shown = self.on_a_guess(|me| me.as_mended(session, &request, progress));
            if shown.ok && !shown.missed && !shown.asks {
                self.hunch = None;
                shown.text = t!("meant.taken_as", request = request, answer = shown.text);
                return shown;
            }
        }
        self.offer_the_hunch(text, reply)
    }

    /// What it may have been, asked first.
    pub(super) fn offer_the_hunch(&mut self, text: &str, reply: Reply) -> Reply {
        let hunch = self.hunch.take();
        // Something they named is really there, and the guess is about
        // something else.
        let fits = |r: &String| {
            !self.leaves_out_a_name(text, r)
                && !super::fits::leaves_most(text, r)
                && !super::fits::only_wonders(text, r)
        };
        match hunch.filter(fits) {
            Some(request) if !reply.ok && !reply.asks => {
                self.offered = Some((text.to_string(), request.clone()));
                let next = self.next_best.take().filter(|next| *next != request);
                let reply = Reply::did_you_mean(t!("meant.did_you_mean", request = request))
                    .choice(t!("meant.yes_do_that"), request);
                // The next best guess says more than a no.
                match next {
                    Some(next) => reply.choice(next.clone(), next),
                    None => reply,
                }
                .choice(t!("reply.no"), "no")
            }
            _ => reply,
        }
    }

    /// Whether this is a request as it stands, or in other words for it.
    pub(super) fn knows(&self, text: &str) -> bool {
        self.corrects(text)
            || again::understand(text).is_some()
            || open_parts::read(text, &(self.parts.apps)()).is_some()
            || names::folder_named(text).is_some()
            || my_data::understand(text, None).is_some()
            || whereis::asked(text).is_some()
            || self.would_find(text)
            || other_ways(text).iter().any(|way| self.would_find(way))
    }

    /// A request that I know, about something that is there. Without that, a
    /// guess would open something nobody asked for.
    fn would_find(&self, way: &str) -> bool {
        let Some(intent) = exactly(way) else {
            return is_known_exactly(way);
        };
        // These read a request before the general rules do.
        if icons::understand(way).is_some()
            || pieces::understand(way).is_some()
            || place::understand(way).is_some()
        {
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
            names::folder_named(name).is_some()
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
        find::search(&self.parts.home, &query, 5)
    }

    pub(super) fn put_it_right(
        &mut self,
        session: &mut Session,
        what: Correction,
        progress: OnProgress,
    ) -> Option<Reply> {
        let before = match what {
            Correction::DontKeep => {
                return Some(match self.learned.forget_meaning() {
                    Ok(Some(said)) => {
                        Reply::say(t!("meant.okay_means_what_it_says_again", said = said))
                    }
                    Ok(None) => Reply::say(t!("meant.theres_nothing_like_that_to_forget")),
                    Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
                })
            }
            _ => self.before.clone()?,
        };
        let meant = match what {
            Correction::Meant(meant) => meant,
            Correction::Value(value) => {
                let whole = instead::same_sort(&before.text, &value)?;
                return Some(self.done_right(session, &before, &whole, progress));
            }
            Correction::Instead(part) => {
                let whole = part.in_request(&before.text)?;
                return Some(self.done_right(session, &before, &whole, progress));
            }
            _ => return Some(self.which_then(session, &before)),
        };
        // What is on offer comes first: "I meant the letter" picks it.
        if let Some(say) = which_one::among(&meant, &session.choices) {
            session.choices.clear();
            return Some(self.do_what_was_meant(session, &before, &say, true, progress));
        }
        // Five isn't another word for six: that is put right and not learned.
        let slip = instead::same_sort(&before.text, &meant)
            .or_else(|| self.other_name(&before.text, &meant));
        if let Some(whole) = slip {
            return Some(self.done_right(session, &before, &whole, progress));
        }
        let whole = put_right(&before.text, &meant)
            .or_else(|| self.put_right_by_model(&before.text, &meant));
        let Some(whole) = whole else {
            session.pending = Some(Pending::Meant(before.in_their_words().to_string()));
            return Some(Reply::ask_back(t!("meant.im_not_following_yet_can_you")));
        };
        Some(self.do_what_was_meant(session, &before, &whole, true, progress))
    }

    /// They put the last answer right in words of their own: scolding,
    /// joking, or with the wish again in other words. `None` when it is
    /// something new.
    pub(super) fn put_right_in_their_words(
        &mut self,
        session: &mut Session,
        text: &str,
        surely: bool,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.sensing || self.by_menu || self.following || self.stood_for.is_some() {
            return None;
        }
        let before = self.before.clone()?;
        // Right after it, and with one word in between at most.
        if before.text.is_empty() || self.asked_so_far.saturating_sub(before.nth) > 2 {
            return None;
        }
        let read = righted::read(text);
        // What I know word for word meant what it says. Then they changed
        // their mind, and nothing is learned from that.
        let own = before.in_their_words();
        let knew = !before.nothing && before.said.is_none() && is_known_exactly(own);
        let says_so = read.says_so || read.against && !knew && !talks_or_asks(own);
        // Without a word against the last answer it is the next request. The
        // same goes for what is only asked in the middle of a talk.
        if !says_so && !read.against {
            return None;
        }
        // Said as I know it, it is simply the next request.
        if !says_so && (is_known_exactly(text) || self.knows(text)) {
            return None;
        }
        let found = read.wishes.iter().find_map(|wish| self.a_wish_of(wish));
        // "That's not the one with the boat" belongs to who played it.
        if found.is_none() && (is_known_exactly(text) || self.knows(text)) {
            return None;
        }
        // Something else may know more about it first.
        if surely && !(found.is_some() && says_so) {
            return None;
        }
        let whole = match found {
            Some(whole) if says_so => whole,
            Some(whole) if read.against => {
                // "No, turn it up more" goes on, and says nothing about words.
                self.before = None;
                return Some(self.done_right(session, &before, &whole, progress));
            }
            // About an answer in a talk there is nothing to do again.
            _ if before.nothing && !before.missed && talks_or_asks(own) => return None,
            _ => match self.look_at_what_was_put_right(&before, text, progress) {
                Some(Putting::Right(wish)) => self.a_wish_of(&wish).unwrap_or(wish),
                Some(Putting::Else) => return None,
                None if read.says_so => return Some(self.which_then(session, &before)),
                None => return None,
            },
        };
        if whole.eq_ignore_ascii_case(before.text.trim()) {
            return None;
        }
        if self.would_hurt(&whole) || sense::writes(&whole) {
            return Some(self.ask_whether(own, whole));
        }
        // It is put right once.
        self.before = None;
        Some(match knew {
            true => self.done_right(session, &before, &whole, progress),
            false => self.do_what_was_meant(session, &before, &whole, true, progress),
        })
    }

    /// The request that a part of a sentence is, in words that do it.
    fn a_wish_of(&mut self, part: &str) -> Option<String> {
        let reading = reading::of(part);
        let whole = reading.is_some_and(|reading| reading::left_over(part, &reading).is_empty());
        if whole || is_known_exactly(part) && part.contains(' ') {
            return Some(part.to_string());
        }
        if let Found::One(app) = self.app_called(part) {
            return Some(format!("open {}", app.name));
        }
        let named = open_parts::read(part, &(self.parts.apps)()).is_some()
            || names::folder_named(part).is_some();
        if named {
            return Some(part.to_string());
        }
        let sense = self.sense_of(part).filter(|sense| sense.sure)?;
        (self.leaves_lying(part, &sense.request) == 0).then_some(sense.request)
    }

    /// One look by a model, when nothing here can read it.
    fn look_at_what_was_put_right(
        &mut self,
        before: &Before,
        text: &str,
        progress: OnProgress,
    ) -> Option<Putting> {
        use super::brain::{json_in, Carries, Question, Task};
        use crate::core::ai_router::LlmChatMessage;
        progress(Progress::Doing(
            t!("engine.working_out_what_you_mean").into(),
        ));
        let did = self.last_answer.as_ref().map_or("", |(said, _)| said);
        let did: String = did.chars().take(200).collect();
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("righted.how_to_look")),
                LlmChatMessage::new(
                    "user",
                    t!(
                        "righted.what_was_said",
                        first = before.in_their_words(),
                        did = did,
                        then = text
                    ),
                ),
            ],
            schema: Some(serde_json::json!({
                "type": "object",
                "properties": {
                    "is": { "type": "string", "enum": ["A", "B", "C"] },
                    "wish": { "type": "string" }
                },
                "required": ["is", "wish"]
            })),
            max_tokens: Some(80),
            ..Question::with(Carries::StaysHere("what was said before"))
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let answer = json_in(&answer.text);
        let wish = answer["wish"].as_str().unwrap_or_default().trim();
        let wish = wish.trim_end_matches(['.', '!']);
        let sensible = !wish.is_empty() && wish.split_whitespace().count() <= 20;
        Some(match answer["is"].as_str()? {
            "A" if sensible => Putting::Right(wish.to_string()),
            _ => Putting::Else,
        })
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

    /// "I meant food", after something got a new name or another place. What is
    /// there under that name was meant to get it, and otherwise it is the name.
    fn other_name(&self, last: &str, meant: &str) -> Option<String> {
        let Some(Intent::Files(FileChange::Move { from, to })) = built_in(last) else {
            return None;
        };
        let (name, kind) = without_kind(meant);
        let words = name.split_whitespace().count();
        if words > 4 || might_be_an_order(meant) {
            return None;
        }
        let moves = to.ends_with('/');
        let place = moves && (kind == Some(find::Kind::Folder) || self.folder(name).is_some());
        if !place && self.one_called(name).is_some() {
            return match moves {
                true => Some(format!("move {name} to {}", to.trim_end_matches('/'))),
                false => Some(format!("rename {name} to {to}")),
            };
        }
        match moves {
            true => place.then(|| format!("move {from} to {name}")),
            false => Some(format!("rename {from} to {name}")),
        }
    }

    /// Take back what was wrong, and do what was meant.
    fn done_right(
        &mut self,
        session: &mut Session,
        before: &Before,
        whole: &str,
        progress: OnProgress,
    ) -> Reply {
        self.whole = None;
        let undone = match before.made {
            Some(Made::Plan(plan)) => self.cancel_plans(&schedule::Which::Number(plan)).ok,
            Some(Made::Timer(timer)) => self.parts.timers.stop(timer).is_some(),
            None => before.changed && self.do_put_back(1, None).ok,
        };
        let changes = self.open_changes();
        let mut reply = self.answer(session, whole, progress);
        // What they put right next is this one.
        self.before = Some(Before {
            text: whole.to_string(),
            said: None,
            missed: reply.missed,
            changed: self.open_changes() > changes,
            made: None,
            nothing: false,
            nth: self.asked_so_far,
        });
        if undone {
            reply.text = t!("meant.i_took_the_first_one_back", text = reply.text);
        }
        reply
    }

    /// That, and learn it.
    pub(super) fn do_what_was_meant(
        &mut self,
        session: &mut Session,
        before: &Before,
        whole: &str,
        surely: bool,
        progress: OnProgress,
    ) -> Reply {
        self.whole = None;
        // Asked "what did you mean?", people also move on to something else.
        let about_it = surely
            || before.missed
            || target(&before.text)
                .is_some_and(|name| whole.to_lowercase().contains(&name.to_lowercase()));
        // Then what they had stays as it is.
        let new = Before::default();
        let wrong = if about_it { before } else { &new };
        self.settled = surely && self.knows(whole);
        let mut reply = self.done_right(session, wrong, whole, progress);
        self.settled = false;
        let learns = about_it
            && reply.ok
            && !reply.missed
            // Asking whether to shut down is what was meant, when they say so.
            && (!reply.asks || surely)
            && !self.is_private()
            && before.in_their_words().split_whitespace().count() <= LONGEST_KEPT
            && !only_that_day(before.in_their_words(), whole)
            // A name that was put right is only right once.
            && !super::asking::makes_new(whole);
        if learns {
            // "It means tidy up": what that came to is what is kept.
            let read = self.took_it_for.take().filter(|(said, _)| said == whole);
            let whole = read.map_or_else(|| whole.to_string(), |(_, meant)| meant);
            let order = whole.clone();
            let lesson = Lesson::Wants {
                said: before.in_their_words().to_string(),
                meant: whole,
            };
            match self.learned.add(lesson, false, &self.parts.memory) {
                Ok(_) => {
                    reply.text.push_str(&t!(
                        "meant.from_now_on_means_that",
                        trim_end_matches =
                            before.in_their_words().trim_end_matches(['.', '!', '?'])
                    ));
                    reply = reply.choice(t!("meant.dont_remember_that"), "forget that meaning");
                    self.it_should_have_been(&order);
                }
                Err(e) => self.log("WARN", &format!("a meaning wasn't kept: {e}")),
            }
        }
        reply
    }

    /// "Not that." Offer what else has that name.
    fn which_then(&mut self, session: &mut Session, before: &Before) -> Reply {
        let mut reply = Reply::ask_back(t!("meant.which_one_then_or_say_it"));
        if let Some(name) = target(&before.text) {
            if let Found::Several(all) = self.app_called(&name) {
                for app in all.into_iter().take(3) {
                    let say = format!("open {}", app.name);
                    reply = reply.choice(app.name, say);
                }
            }
            for hit in self.hits_for(&name).into_iter().take(4) {
                let path = paths::friendly(&hit.path);
                reply = reply.choice(path.clone(), format!("open {path}"));
            }
        }
        let room = 4usize.saturating_sub(reply.choices.len());
        if !self.nobody_reads() && self.way != super::front::Way::Rules {
            let said = before.in_their_words().to_string();
            for other in self
                .what_else_it_may_be(&said, &before.text)
                .into_iter()
                .take(room)
            {
                reply = reply.choice(other.clone(), other);
            }
        }
        if reply.choices.is_empty() {
            reply.text = t!("meant.what_did_you_mean_then_say").into();
        }
        session.pending = Some(Pending::Meant(before.in_their_words().to_string()));
        reply
    }

    /// For corrections that need an understanding of the language.
    fn put_right_by_model(&mut self, last: &str, meant: &str) -> Option<String> {
        use super::brain::{json_in, Carries, Question, Task};
        use crate::core::ai_router::LlmChatMessage;
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new(
                    "system",
                    "Someone asked their computer for something, and it got it wrong. They say what they meant. Write the request again as one short sentence that says what they want, in their words. Add nothing they didn't say. Answer with JSON only.",
                ),
                LlmChatMessage::new(
                    "user",
                    format!("They said: {last}\nThen they said: I meant {meant}", last = last, meant = meant),
                ),
            ],
            schema: Some(serde_json::json!({
                "type": "object",
                "properties": { "request": { "type": "string" } },
                "required": ["request"]
            })),
            max_tokens: Some(80),
            ..Question::with(Carries::StaysHere("what was said before"))
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let whole = json_in(&answer.text)["request"]
            .as_str()?
            .trim()
            .to_string();
        let sensible = !whole.is_empty()
            && whole.split_whitespace().count() <= 25
            && !whole.eq_ignore_ascii_case(last);
        sensible.then_some(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_last_request_is_put_right() {
        for (last, meant, whole) in [
            ("open taxes", "the folder", "open the taxes folder"),
            ("open taxs", "taxes", "open taxes"),
            ("where is the lease", "taxes", "where is the taxes"),
            ("bring up photos", "the app", "open the photos app"),
            (
                "make a folder called Trps",
                "Trips",
                "make a folder called Trips",
            ),
            ("open the mail", "open thunderbird", "open thunderbird"),
        ] {
            assert_eq!(
                put_right(last, meant).as_deref(),
                Some(whole),
                "{last}, {meant}"
            );
        }
        assert_eq!(put_right("tell me a joke", "a longer one"), None);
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
