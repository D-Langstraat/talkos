//! What we are talking about.
//!
//! "Remove the clock", "bring it back", "move it to the right": all of it is
//! about the clock, and nobody says its name three times. So there is one
//! place that knows the thing the last words were about, whatever ability
//! dealt with them. "It" and a few words that only make sense about something
//! ("the other side", "a bit less") get its name back here, and then the
//! request goes the way it would have gone with the name in it. So the thing
//! decides which ability answers: moving a clock is not moving a window.

use crate::t;
use std::time::{Duration, Instant};

use super::again::{CHATTER, IT};
use super::brain::Source;
use super::engine::{Assistant, OnProgress, Session};
use super::everyday::{self, Everyday};
use super::intent::{FileChange, Intent};
use super::kept::Kept;
use super::pieces;
use super::place;
use super::playing;
use super::reply::Reply;
use super::to_do;
use super::understand::understand;
use super::windows::{Order, Which};
use crate::core::desktop::preferences::{self, Ask, To};
use crate::core::desktop::SystemAction;

/// After this long, or this many requests about nothing in particular, "it"
/// could be anything again.
const FADES: Duration = Duration::from_secs(10 * 60);
const FADES_AFTER: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The clock, the dock, the top bar, the icons: a piece of the desktop.
    Piece,
    /// Something with a level or a switch: the brightness, night light.
    Control,
    /// An app or its window.
    Window,
    File,
    Music,
    /// A list of theirs.
    List,
    /// The backups of the system, or that of the files.
    Backup(Kept),
    /// The Smart Terminal itself: where it is, and how big.
    Mine,
}

impl Kind {
    pub fn kept(self) -> Option<Kept> {
        match self {
            Self::Backup(kept) => Some(kept),
            _ => None,
        }
    }
}

/// The thing the last words were about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Subject {
    pub kind: Kind,
    /// As it stands in a sentence: "the clock", "Firefox".
    pub name: String,
    /// The setting, where it is one of those.
    setting: Option<String>,
    since: Instant,
    /// Requests since then that named nothing.
    asks: usize,
}

impl Subject {
    fn new(kind: Kind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            setting: None,
            since: Instant::now(),
            asks: 0,
        }
    }

    pub fn is_fresh(&self) -> bool {
        self.asks < FADES_AFTER && self.since.elapsed() < FADES
    }
}

/// What people call the pieces, longest first, and what each is called here.
const PIECES: &[(&str, &str)] = &[
    ("desktop icons", "the desktop icons"),
    ("icons on the desktop", "the desktop icons"),
    ("top bar", "the top bar"),
    ("task bar", "the dock"),
    ("taskbar", "the dock"),
    ("dock", "the dock"),
    ("clock", "the clock"),
    ("wallpaper", "the wallpaper"),
    ("background", "the wallpaper"),
];
const CONTROLS: &[(&str, &str)] = &[
    ("night light", "night light"),
    ("dark mode", "dark mode"),
    ("do not disturb", "do not disturb"),
    ("bluetooth", "bluetooth"),
    ("wifi", "wifi"),
    ("wi-fi", "wifi"),
    ("brightness", "the brightness"),
    ("volume", "the volume"),
    ("your voice", "your voice"),
    ("microphone", "the microphone"),
];

/// The thing with a name in these words, the last one of several.
fn named_in(text: &str) -> Option<Subject> {
    let low = format!(" {} ", words_of(text).join(" "));
    let all = PIECES
        .iter()
        .map(|(said, name)| (Kind::Piece, *said, *name))
        .chain(CONTROLS.iter().map(|(s, n)| (Kind::Control, *s, *n)));
    all.filter_map(|(kind, said, name)| {
        let at = low.rfind(&format!(" {said} "))?;
        Some((at + said.len(), kind, name))
    })
    .max_by_key(|(at, ..)| *at)
    .map(|(_, kind, name)| Subject::new(kind, name))
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-' && c != '%')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// What a request was about, once it is clear what it was.
fn of(intent: &Intent, text: &str) -> Option<Subject> {
    let window = |name: &str| Some(Subject::new(Kind::Window, name));
    match intent {
        Intent::System(action) => match action {
            SystemAction::Volume(_) => Some(Subject::new(Kind::Control, "the volume")),
            SystemAction::Mute(_) => Some(Subject::new(Kind::Control, "the volume")),
            SystemAction::Brightness(_) => Some(Subject::new(Kind::Control, "the brightness")),
            SystemAction::Wifi(_) => Some(Subject::new(Kind::Control, "wifi")),
            SystemAction::Bluetooth(_) => Some(Subject::new(Kind::Control, "bluetooth")),
            SystemAction::DarkMode(_) => Some(Subject::new(Kind::Control, "dark mode")),
            SystemAction::NightLight(_) => Some(Subject::new(Kind::Control, "night light")),
            SystemAction::DoNotDisturb(_) => Some(Subject::new(Kind::Control, "do not disturb")),
            SystemAction::Playing(_)
            | SystemAction::PlayPause
            | SystemAction::NextTrack
            | SystemAction::PreviousTrack => Some(Subject::new(Kind::Music, "the music")),
            SystemAction::Screenshot => None,
        },
        Intent::Voice(super::cloud_voice::VoiceWish::Loud(_)) => {
            Some(Subject::new(Kind::Control, "your voice"))
        }
        Intent::Play(playing::Wish::Play(_)) => Some(Subject::new(Kind::Music, "the music")),
        Intent::Change(ask) => {
            let mut about = Subject::new(Kind::Control, preferences::called(ask)?);
            if let Some(named) = named_in(text) {
                about.name = named.name;
            }
            about.setting = Some(ask.setting.clone());
            Some(about)
        }
        Intent::Scale(_) => Some(Subject::new(Kind::Control, "the screen")),
        Intent::Open(what) if named_in(text).is_none() => window(what),
        Intent::ToWindow(what) => window(what),
        Intent::Windows(Order::Do(_, Which::Named(what))) => window(what),
        Intent::Files(FileChange::MakeFolder { name, .. }) => Some(Subject::new(Kind::File, name)),
        _ => None,
    }
}

/// The request with the name where "it" was, or with the name and a verb where
/// there were only a few words about it.
fn with_the_name(text: &str, about: &str) -> Option<String> {
    let words = words_of(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    // "Um, no, put it left" begins with the order.
    let start = words.iter().position(|w| !CHATTER.contains(w))?;
    let mut words = words[start..].to_vec();
    while words.len() > 1
        && words
            .last()
            .is_some_and(|w| CHATTER.contains(w) && *w != "now")
    {
        words.pop();
    }
    let asks = [
        "what", "why", "who", "how", "when", "which", "is", "does", "did", "was", "are", "do",
    ];
    if words.len() > 10 || asks.contains(&words[0]) {
        return None;
    }
    let small = [
        "to",
        "on",
        "in",
        "at",
        "over",
        "into",
        "off",
        "up",
        "down",
        "back",
        "again",
        "away",
        "out",
        "a",
        "now",
        "please",
        "there",
        "here",
        "left",
        "right",
        "bigger",
        "smaller",
        "louder",
        "quieter",
        "softer",
        "brighter",
        "darker",
        "higher",
        "lower",
        "the",
        "go",
        "somewhere",
        "from",
        "too",
        "instead",
        "full",
    ];
    let it = words.iter().enumerate().position(|(i, w)| {
        // "That folder" names a thing, "that" alone doesn't.
        IT.contains(w)
            && words
                .get(i + 1)
                .is_none_or(|next| small.contains(next) || *w == "it" && *next != "is")
    });
    if let Some(at) = it.filter(|at| *at > 0) {
        let mut with = words.clone();
        with[at] = about;
        return Some(with.join(" "));
    }
    // "Now the top right", "other side", "a bit to the left".
    let place = [
        "left", "right", "top", "bottom", "corner", "side", "middle", "center", "upper", "lower",
    ];
    let around = [
        "the", "to", "in", "at", "on", "a", "bit", "little", "over", "of", "now", "and", "hand",
        "screen", "again", "please", "back",
    ];
    let bare = words.len() <= 7
        && words
            .iter()
            .all(|w| place.contains(w) || around.contains(w))
        && words.iter().any(|w| place.contains(w));
    bare.then(|| {
        let start = words
            .iter()
            .position(|w| !["to", "in", "at", "on", "over", "now"].contains(w))
            .unwrap_or(0);
        format!("move {about} to {}", words[start..].join(" "))
    })
}

/// The list that a request names.
fn list_in(whole: &str) -> Option<String> {
    match everyday::understand(whole) {
        Some(
            Everyday::AddToList { list, .. }
            | Everyday::OffTheList { list, .. }
            | Everyday::ShowList(list),
        ) => Some(list),
        _ => match to_do::understand(whole) {
            Some(to_do::Ask::Clear(list) | to_do::Ask::AsFile(list)) => Some(list),
            _ => None,
        },
    }
}

/// "Put beans on it", "what's on it", "cross the milk off", "add eggs": what
/// is done with a list, without its name. The things keep their commas.
fn of_a_list(text: &str, about: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', '!', '?', ' ']);
    let low = text.to_lowercase().replace('\u{2019}', "'");
    if low.len() != text.len() || text.lines().count() > 1 {
        return None;
    }
    let mut start = 0;
    while let Some((first, _)) = low[start..].split_once(' ') {
        if !CHATTER.contains(&first.trim_matches(',')) && first != "also" {
            break;
        }
        start += first.len() + 1;
    }
    let (text, low) = (&text[start..], &low[start..]);
    let shows = [
        "what's on",
        "whats on",
        "what is on",
        "what's in",
        "whats in",
        "what all is on",
        "show me",
        "show",
        "read me",
        "read",
        "let me see",
        "see",
        "open",
    ];
    let its = [
        "it",
        "that",
        "there",
        "the list",
        "my list",
        "that list",
        "this list",
    ];
    let shown = shows.iter().any(|verb| {
        low.strip_prefix(verb)
            .is_some_and(|rest| its.contains(&rest.trim()))
    });
    if shown {
        return Some(format!("what's on {about}"));
    }
    // Where "on it" starts, and nothing comes behind it.
    let ends = |links: &[&str]| {
        links.iter().find_map(|link| {
            its.iter()
                .find_map(|it| low.strip_suffix(&[" ", link, " ", it].concat()))
                .map(str::len)
        })
    };
    let (verb, rest) = low.split_once(' ')?;
    let from = verb.len() + 1;
    let things = |end: usize| {
        let things = text.get(from..end)?.trim().trim_end_matches(',');
        let one = things.to_lowercase();
        let fine = !things.is_empty() && !IT.contains(&one.as_str());
        fine.then_some(things)
    };
    if ["add", "put", "write", "stick", "throw", "get"].contains(&verb) {
        // "add eggs" says enough, and "put eggs" doesn't.
        let bare = verb == "add"
            && !rest
                .split(' ')
                .any(|w| ["to", "on", "in", "into", "onto", "for", "a", "an", "new"].contains(&w));
        let end = ends(&["on", "onto", "to", "in"]).or(bare.then_some(low.len()))?;
        return Some(format!("add {} to {about}", things(end)?));
    }
    if [
        "take", "cross", "remove", "strike", "scratch", "delete", "check",
    ]
    .contains(&verb)
    {
        let end = ends(&["off", "from", "off of"])
            .or_else(|| rest.strip_suffix(" off").map(|r| from + r.len()))?;
        return Some(format!("take {} off {about}", things(end)?));
    }
    let clears = ["clear", "empty"].contains(&verb) && its.contains(&rest);
    if clears {
        return Some(format!("clear {about}"));
    }
    let saves = ["as a file", "to a file", "in a file"];
    let kept = saves.iter().find_map(|end| rest.strip_suffix(end));
    (verb == "save" && kept.is_some_and(|it| its.contains(&it.trim())))
        .then(|| format!("save {about} as a file"))
}

/// "Half the screen on the right", "full size now", "shut it": what is done
/// with a window, in fewer words than it takes.
fn of_a_window(text: &str, about: &str) -> Option<String> {
    let words = words_of(text);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let around = [
        "it", "that", "this", "the", "to", "in", "at", "on", "a", "of", "make", "put", "move",
        "over", "side", "half", "screen", "size", "window", "again", "back", "now", "go",
    ];
    let does = [
        "left",
        "right",
        "full",
        "fullscreen",
        "whole",
        "maximized",
        "bigger",
        "shut",
        "kill",
        "quit",
        "exit",
        "close",
        "minimize",
        "away",
        "leave",
        "out",
    ];
    let shows = [
        "show it again",
        "show it",
        "show that again",
        "bring it back",
        "bring it up",
    ];
    if shows.contains(&words.join(" ").as_str()) {
        return Some(format!("switch to {about}"));
    }
    if words.len() > 8
        || words.is_empty()
        || !words.iter().all(|w| around.contains(w) || does.contains(w))
    {
        return None;
    }
    let whole = has(&["full", "fullscreen", "maximized"]);
    let one = [
        (
            whole && has(&["exit", "leave", "quit", "out"]),
            format!("get {about} out of full screen"),
        ),
        (
            has(&["shut", "kill", "quit", "exit", "close"]),
            format!("close {about}"),
        ),
        (
            has(&["full", "fullscreen", "whole", "maximized"]),
            format!("make {about} full screen"),
        ),
        (
            has(&["left"]) && !has(&["right"]),
            format!("put {about} on the left"),
        ),
        (
            has(&["right"]) && !has(&["left"]),
            format!("put {about} on the right"),
        ),
    ];
    one.into_iter().find(|(is, _)| *is).map(|(_, said)| said)
}

/// Where something goes, in one word.
fn plain_verb(said: &str) -> String {
    const MOVES: &[&str] = &[
        "shove", "shift", "drag", "push", "stick", "slide", "bump", "send",
    ];
    let (first, rest) = said.split_once(' ').unwrap_or((said, ""));
    match MOVES.contains(&first) {
        true => format!("move {rest}"),
        false => said.to_string(),
    }
}

/// "Too big, smaller", "back to normal": a setting has more ways than up and
/// down.
fn set_to(text: &str) -> Option<To> {
    let words = words_of(text);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let around = [
        "a", "bit", "little", "even", "much", "again", "it", "that", "this", "it's", "that's",
        "turn", "make", "go", "still", "too", "way", "lot", "back", "to", "the", "set", "put",
        "speed", "size", "one", "step",
    ];
    let more = [
        "more", "bigger", "larger", "faster", "longer", "higher", "stronger", "up", "quicker",
    ];
    let less = [
        "less", "smaller", "slower", "shorter", "lower", "weaker", "down", "tinier",
    ];
    let much = ["big", "large", "fast", "long", "high", "huge"];
    let little = ["small", "tiny", "slow", "short", "low"];
    let usual = ["normal", "usual", "default", "reset", "standard", "regular"];
    let known = [
        &around[..],
        &more,
        &less,
        &much,
        &little,
        &usual,
        &["on", "off"],
    ];
    if words.is_empty() || words.len() > 8 {
        return None;
    }
    if !words
        .iter()
        .all(|w| known.iter().any(|list| list.contains(w)))
    {
        return None;
    }
    let too = has(&["too", "still"]);
    if has(&usual) {
        Some(To::Usual)
    } else if has(&more) || too && has(&little) {
        Some(To::More)
    } else if has(&less) || too && has(&much) {
        Some(To::Less)
    } else if has(&["off"]) {
        Some(To::Off)
    } else {
        has(&["on"]).then_some(To::On)
    }
}

/// Up, down or off again: what a few words do to something with a level.
fn turned(text: &str, about: &str) -> Option<String> {
    let words = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let around = [
        "a", "bit", "little", "even", "much", "again", "it", "that", "this", "turn", "make", "go",
        "still", "too", "way", "ok", "okay", "now", "please", "no", "hmm", "some", "and", "bring",
        "crank", "one", "step", "lot", "back",
    ];
    let up = [
        "more", "higher", "up", "louder", "brighter", "stronger", "bigger", "raise", "increase",
    ];
    let down = [
        "less", "lower", "down", "quieter", "softer", "darker", "dim", "weaker", "smaller",
        "reduce", "decrease", "dimmer",
    ];
    let fits = words.len() <= 7
        && words.iter().all(|w| {
            let w = w.as_str();
            around.contains(&w) || up.contains(&w) || down.contains(&w)
        });
    let number = words
        .iter()
        .find_map(|w| w.trim_end_matches('%').parse::<u8>().ok())
        .filter(|n| *n <= 100);
    if let Some(number) = number {
        let sets = [
            "to", "at", "set", "put", "percent", "drop", "bump", "lower", "raise", "down", "up",
            "dim", "reduce", "increase",
        ];
        let only = words.iter().all(|w| {
            w.trim_end_matches('%').parse::<u8>().is_ok()
                || around.contains(&w.as_str())
                || sets.contains(&w.as_str())
        });
        return only.then(|| format!("set {about} to {number}%"));
    }
    // "Back on", "off again"
    let way = ["on", "off"].iter().find(|way| has(&[way]));
    if let Some(way) = way {
        let only = words.len() <= 5
            && words
                .iter()
                .all(|w| w == way || w == "switch" || around.contains(&w.as_str()));
        return only.then(|| format!("turn {about} {way}"));
    }
    match (fits, has(&up), has(&down)) {
        (true, true, false) => Some(format!("turn {about} up")),
        (true, false, true) => Some(format!("turn {about} down")),
        _ => None,
    }
}

/// "Get rid of it", said of a file.
fn gets_rid(text: &str) -> bool {
    let words = words_of(text);
    let bare: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !CHATTER.contains(w) && !["again", "too"].contains(w))
        .collect();
    let said = bare.join(" ");
    IT.iter().any(|it| {
        [
            "get rid of",
            "delete",
            "remove",
            "trash",
            "bin",
            "erase",
            "lose",
        ]
        .iter()
        .any(|verb| said == format!("{verb} {it}"))
    })
}

/// What people say to a player without naming what plays.
fn to_a_player(text: &str) -> Option<&'static str> {
    let words = words_of(text);
    let bare: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !CHATTER.contains(w) && !IT.contains(w))
        .collect();
    Some(match bare.join(" ").as_str() {
        "keep going" | "go on" | "continue" | "resume" | "carry on" | "keep playing" | "play" => {
            "play the music"
        }
        "pause" | "stop" | "hold on" | "stop playing" => "pause the music",
        "skip" | "next" | "skip one" => "next song",
        _ => return None,
    })
}

impl Assistant {
    /// Keep what this turn was about, for the next one. `whole` is the request
    /// with every "it" filled in, `shown` whether a file came up in the answer.
    pub(super) fn now_about(&mut self, whole: &str, reply: &Reply, shown: Option<String>) {
        let intent = understand(whole);
        // Only talk: "it" is in there now, and nothing here can move it.
        if reply.source != Source::BuiltIn && intent.is_none() {
            self.subject = None;
            return;
        }
        let kept = self.kept_now.take().map(|kept| {
            let name = match kept {
                Kept::System => "the last system backup",
                Kept::Files => "the backup",
            };
            Subject::new(Kind::Backup(kept), name)
        });
        let new = kept
            .or_else(|| shown.map(|name| Subject::new(Kind::File, name)))
            .or_else(|| {
                let list = list_in(whole).filter(|_| reply.ok)?;
                Some(Subject::new(Kind::List, format!("my {list} list")))
            })
            .or_else(|| pieces::moved(whole).map(|p| Subject::new(Kind::Piece, format!("the {p}"))))
            .or_else(|| {
                let place = place::shares(whole).is_some() || place::understand(whole).is_some();
                (place && reply.ok).then(|| Subject::new(Kind::Mine, "this window"))
            })
            .or_else(|| intent.as_ref().and_then(|intent| of(intent, whole)))
            .or_else(|| named_in(whole));
        match new {
            // "Louder" in the middle of a song is about the song.
            Some(new)
                if new.name == "the volume"
                    && named_in(whole).is_none_or(|named| named.name != new.name)
                    && self.subject.as_ref().is_some_and(|s| s.kind == Kind::Music) => {}
            Some(new) if !reply.missed => {
                let same = self.subject.as_ref().is_some_and(|s| s.name == new.name);
                if !same {
                    self.subject_before = self.subject.take();
                }
                self.subject = Some(new);
            }
            _ => {
                if let Some(subject) = &mut self.subject {
                    subject.asks += 1;
                }
            }
        }
    }

    /// "Move it to the right", when it is known what "it" is.
    pub(super) fn about_the_subject(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let low = words_of(text).join(" ");
        // "The other one" is what we talked about before this.
        let other = ["the other one", "the other"].iter().any(|said| {
            low.split_once(said)
                .is_some_and(|(_, after)| after.is_empty())
        });
        let subject = match other {
            true => self.subject_before.clone(),
            false => self.subject.clone(),
        }
        .filter(Subject::is_fresh)?;
        let about = subject.name.as_str();
        if let Some((setting, to)) = subject.setting.clone().zip(set_to(text)) {
            let change = Intent::Change(Ask { setting, to });
            self.stood_for = change.in_words();
            return Some(self.act(session, change, progress));
        }
        if subject.kind == Kind::File && gets_rid(text) {
            return self.about_this(session, "delete that", progress);
        }
        if subject.kind == Kind::List && !other {
            let whole = of_a_list(text, about)?;
            self.stood_for = Some(whole.clone());
            return Some(self.answer(session, &whole, progress));
        }
        let whole = if other {
            let at = low.find("the other")?;
            format!("{}{about}", &low[..at])
        } else {
            let level = matches!(subject.kind, Kind::Control | Kind::Music);
            let other_side = || {
                let small = [
                    "the", "to", "on", "other", "side", "corner", "end", "put", "move", "it",
                ];
                let fits = words_of(text)
                    .iter()
                    .all(|w| small.contains(&w.as_str()) || CHATTER.contains(&w.as_str()));
                let says = ["other side", "other corner", "other end"];
                (fits && says.iter().any(|said| low.contains(said)))
                    .then(|| self.other_side_of(about))
                    .flatten()
            };
            let window = (subject.kind == Kind::Window).then(|| of_a_window(text, about));
            let player = (subject.kind == Kind::Music).then(|| to_a_player(text));
            let mine = (subject.kind == Kind::Mine).then(|| {
                let size = match turned(text, "it")?.as_str() {
                    "turn it up" => "bigger",
                    "turn it down" => "smaller",
                    _ => return None,
                };
                Some(format!("make {about} {size}"))
            });
            level
                .then(|| turned(text, about))
                .flatten()
                .or_else(|| mine.flatten())
                .or_else(|| player.flatten().map(str::to_string))
                .or_else(|| window.flatten())
                .or_else(other_side)
                .or_else(|| with_the_name(text, about))
                .map(|said| plain_verb(&said))?
        };
        // Said with its name, does it lead anywhere?
        let leads = match subject.kind {
            Kind::Piece => {
                pieces::understand(&whole).is_some() || pieces::thing_and_place(&whole).is_some()
            }
            Kind::Window => matches!(
                understand(&whole),
                Some(Intent::Windows(Order::Do(_, Which::Named(_))) | Intent::ToWindow(_))
            ),
            // What they point at has rules of its own, for "there" and "it".
            Kind::File => false,
            Kind::List => list_in(&whole).is_some(),
            Kind::Backup(_) => {
                super::snapshots::understand(&whole).is_some()
                    || super::backup::understand(&whole).is_some()
            }
            Kind::Mine => place::shares(&whole).is_some() || place::understand(&whole).is_some(),
            Kind::Control | Kind::Music => {
                understand(&whole).is_some() || pieces::thing_and_place(&whole).is_some()
            }
        };
        if leads {
            self.stood_for = Some(whole.clone());
            return Some(self.answer(session, &whole, progress));
        }
        // Said of a clock, "make it full screen" isn't about the window that
        // happens to be in front.
        let of_a_window = matches!(
            understand(text),
            Some(Intent::Windows(Order::Do(_, Which::This)))
        );
        (of_a_window && matches!(subject.kind, Kind::Piece | Kind::Control)).then(|| {
            let reply = Reply::say(t!("subject.i_cant_do_that_with", about = about));
            match with_the_name(text, "this window") {
                Some(window) => reply.choice(t!("subject.i_mean_this_window"), window),
                None => reply,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_its_name_back() {
        for (text, wanted) in [
            ("move it to the right", Some("move the clock to the right")),
            (
                "ok now put that on the left",
                Some("put the clock on the left"),
            ),
            ("hide this", Some("hide the clock")),
            ("now the top right", Some("move the clock to the top right")),
            (
                "to the left a bit",
                Some("move the clock to the left a bit"),
            ),
            // Something with a name, a question, or just talk.
            ("move that folder to the desktop", None),
            ("what is it", None),
            ("it is raining", None),
            ("show my documents", None),
        ] {
            let got = with_the_name(text, "the clock");
            assert_eq!(got.as_deref(), wanted, "{text}");
        }
    }

    #[test]
    fn a_list_goes_on_without_its_name() {
        for (text, wanted) in [
            (
                "put Tomatoes, beans and corn on it",
                Some("add Tomatoes, beans and corn to my garden list"),
            ),
            ("also add beets", Some("add beets to my garden list")),
            ("whats on it", Some("what's on my garden list")),
            ("ok show me the list", Some("what's on my garden list")),
            (
                "take the beans off it",
                Some("take the beans off my garden list"),
            ),
            (
                "cross the corn off",
                Some("take the corn off my garden list"),
            ),
            ("clear it", Some("clear my garden list")),
            ("save it as a file", Some("save my garden list as a file")),
            ("add a new user", None),
            ("add milk to my shopping list", None),
            ("put it on the desktop", None),
            ("take it off", None),
            ("what is it", None),
            ("open firefox", None),
        ] {
            let got = of_a_list(text, "my garden list");
            assert_eq!(got.as_deref(), wanted, "{text}");
        }
    }

    #[test]
    fn a_few_words_turn_something_with_a_level() {
        for (text, wanted) in [
            ("a bit more", Some("turn the brightness up")),
            ("turn it down again", Some("turn the brightness down")),
            ("set it to 30", Some("set the brightness to 30%")),
            ("more about frogs", None),
            ("what's more", None),
        ] {
            assert_eq!(turned(text, "the brightness").as_deref(), wanted, "{text}");
        }
    }

    #[test]
    fn things_are_known_by_their_names() {
        let name = |text: &str| named_in(text).map(|s| s.name);
        assert_eq!(name("get rid of the clock").as_deref(), Some("the clock"));
        assert_eq!(
            name("is the dock below the top bar?").as_deref(),
            Some("the top bar")
        );
        assert_eq!(name("open firefox"), None);
    }
}
