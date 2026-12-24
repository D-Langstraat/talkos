//! "Open firefox in incognito mode to google": a request to open something has
//! parts. What opens (an app that is installed), how (private, in a new
//! window, full screen, on the left), and where to or with what (a site, a
//! file, a folder, a search). They come in any order, with any small words
//! between them.
//!
//! How comes off first, then the app, and what is left can only be the last
//! part. So no word that is left over ever becomes part of an app's name. A
//! part that I don't understand never stops the ones I do, and private never
//! turns into a normal window.

use crate::t;
use std::path::PathBuf;

use super::browser::{
    self, address, after, is_browser, known_name, search, without_kind, without_politeness,
    BROWSERS, OPENS,
};
use super::engine::Assistant;
use super::reply::Reply;
use super::windows::Move;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::exec::plan::quote;
use crate::core::files::find::{self, Query};
use crate::core::paths;
use crate::core::text::is_typo_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    Private,
    NewWindow,
    Place(Move),
}

/// The program, in the words of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Named {
    said: String,
    /// `None` when a browser was named that isn't here.
    app: Option<App>,
    /// "The browser", whichever is the usual one.
    any: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Parts {
    app: Option<Named>,
    how: Vec<How>,
    /// Where to, or with what.
    to: Option<String>,
    /// "In the dark" says where, and no place is called that.
    only_in: bool,
    /// Said with a word that leaves no doubt: "open", and not "show me".
    surely: bool,
    /// "For my pictures" may name a file, and may be only what it is for.
    a_reason: bool,
}

impl Parts {
    pub(super) fn is_private(&self) -> bool {
        self.how.contains(&How::Private)
    }

    fn place(&self) -> Option<Move> {
        self.how.iter().find_map(|how| match how {
            How::Place(to) => Some(*to),
            _ => None,
        })
    }

    /// "in a private window", "in a new window".
    fn manner(&self) -> &'static str {
        if self.is_private() {
            "in a private window"
        } else if self.how.contains(&How::NewWindow) {
            "in a new window"
        } else {
            ""
        }
    }
}

/// Words that ask for something to open, and nothing else.
const SURELY: &[&str] = &[
    "open up", "open", "launch", "fire up", "start up", "bring up", "pull up", "load up", "load",
];
const MAYBE: &[&str] = &[
    "i want",
    "i need",
    "i'd like",
    "id like",
    "give me",
    "put on",
    "let me have",
    "let me see",
    "start",
    "go",
];
const TOWARD: &[&str] = &[
    "go over to",
    "go to",
    "go on",
    "head over to",
    "head to",
    "browse to",
    "navigate to",
    "surf to",
    "visit",
    "take me to",
    "bring me to",
    "send me to",
    "get me to",
];
/// Between two parts, and part of neither.
const SMALL: &[&str] = &[
    "to", "at", "on", "for", "in", "into", "with", "using", "via", "through", "and", "then", "as",
    "a", "an", "the", "my", "it", "its", "showing", "make", "put", "have", "new", "please", "by",
    "of", "from", "window", "tab", "mode", "so", "i", "can", "see",
];
/// How soon, and that's all they say.
const SOON: &[&str] = &[
    "real",
    "quick",
    "quickly",
    "right",
    "away",
    "asap",
    "fast",
    "immediately",
    "already",
    "sec",
    "second",
    "minute",
    "moment",
    "bit",
    "again",
    "once",
    "more",
    "up",
    "me",
    "us",
    "thanks",
    "thank",
    "you",
    "ok",
    "okay",
    "man",
    "bro",
    "dude",
    "lol",
    "now",
    "there",
    "here",
    "real-quick",
];
/// What someone wants it for comes after these, and is no place to go.
const REASONS: &[&str] = &["for", "so", "because", "cause", "cuz", "since", "while"];
/// Another ability knows what to do with these.
const NOT_NOW: &[&str] = &[
    "startup",
    "login",
    "every",
    "everyday",
    "daily",
    "tomorrow",
    "tonight",
    "later",
    "when",
    "whenever",
    "automatically",
    "after",
    "before",
    "until",
    "minutes",
    "hours",
    "workspace",
    "monitor",
    "default",
    "again",
    "boot",
    "always",
    "never",
    "instead",
];
const ASKS: &[&str] = &[
    "what",
    "what's",
    "whats",
    "why",
    "who",
    "how",
    "when",
    "which",
    "where",
    "does",
    "do",
    "did",
    "is",
    "are",
    "isn't",
    "don't",
    "dont",
    "never",
    "close",
    "quit",
    "install",
    "uninstall",
    "remove",
    "delete",
    "remind",
    "explain",
    "can't",
    "stop",
    "switch",
    "put",
    "move",
    "pin",
    "add",
];
const NOUNS: &[&str] = &[
    "window", "windows", "mode", "browsing", "tab", "session", "browser",
];

struct Word<'a> {
    raw: &'a str,
    low: String,
    /// It ended with a comma, so a part ends here.
    stop: bool,
    used: bool,
}

fn words_of(text: &str) -> Vec<Word<'_>> {
    text.split_whitespace()
        .filter_map(|word| {
            let raw = word
                .trim_matches(['"', '\'', '(', ')', '\u{201c}', '\u{201d}'])
                .trim_end_matches([',', ';', '!', '?', ':']);
            (!raw.is_empty()).then(|| Word {
                raw,
                low: raw.to_lowercase(),
                stop: word.ends_with([',', ';']),
                used: false,
            })
        })
        .collect()
}

fn near(word: &str, meant: &str) -> bool {
    word == meant || meant.len() > 5 && is_typo_of(word, meant)
}

/// "Private" alone is close to one of these, and may mean something else.
fn is_incognito(word: &str) -> bool {
    near(word, "incognito") || word.starts_with("in") && near(word, "inprivate")
}

/// How it should open. What says so is used up.
fn read_how(words: &mut [Word]) -> Vec<How> {
    let mut how = Vec::new();
    let end = words.len();
    let low = |words: &[Word], at: usize| words.get(at).map_or(String::new(), |w| w.low.clone());
    let is_noun = |word: &str| NOUNS.iter().any(|noun| near(word, noun));
    for at in 0..end {
        if words[at].used {
            continue;
        }
        let (word, next) = (low(words, at), low(words, at + 1));
        let before = at.checked_sub(1).map_or(String::new(), |b| low(words, b));
        // Private, in the words of every browser.
        let by_name = is_incognito(&word);
        let private = ["private", "privately"].iter().any(|p| near(&word, p));
        let leads_on = ["to", "for", "visit"].contains(&before.as_str());
        let alone = next.is_empty()
            || words[at].stop
            || is_noun(&next)
            || ["new", "web", "internet"].contains(&next.as_str()) && is_noun(&low(words, at + 2))
            || SMALL.contains(&next.as_str())
            || BROWSERS.iter().any(|b| near(&next, b))
            || BROWSERS.contains(&format!("{next} {}", low(words, at + 2)).as_str());
        if by_name || private && alone && !leads_on {
            how.push(How::Private);
            words[at].used = true;
            let mut more = at + 1;
            while more < end && (words[more].low == "new" || is_noun(&words[more].low)) {
                // "Private browser window" still names the browser.
                words[more].used = words[more].low != "browser";
                more += 1;
            }
            continue;
        }
        // "New window", also with the app between.
        let another = ["new", "another", "separate", "fresh", "own"].contains(&word.as_str());
        if another {
            let window = (at + 1..end.min(at + 5)).find(|i| {
                ["window", "windows", "tab"]
                    .iter()
                    .any(|noun| near(&words[*i].low, noun))
            });
            if let Some(window) = window {
                if !words[window].low.starts_with("tab") {
                    how.push(How::NewWindow);
                }
                words[at].used = true;
                words[window].used = true;
                continue;
            }
        }
        // The whole screen.
        let whole = ["full", "whole", "entire"].contains(&word.as_str())
            && ["screen", "size"].iter().any(|noun| near(&next, noun));
        let one_word = ["fullscreen", "full-screen", "maximized", "maximised"]
            .iter()
            .any(|w| near(&word, w))
            || ["maximize", "maximise"].contains(&word.as_str()) && at > 0;
        if whole || one_word {
            how.push(How::Place(Move::Maximize));
            words[at].used = true;
            if whole {
                words[at + 1].used = true;
            }
            continue;
        }
        if near(&word, "minimized") || near(&word, "minimised") {
            how.push(How::Place(Move::Minimize));
            words[at].used = true;
            continue;
        }
        // One half of it.
        let side = match word.as_str() {
            "left" => Some(Move::Left),
            "right" => Some(Move::Right),
            _ => None,
        };
        let half = ["side", "half", "hand"].contains(&next.as_str());
        let there = ["the", "my", "on", "to"].contains(&before.as_str()) || half;
        if let Some(side) = side.filter(|_| there && next != "now") {
            how.push(How::Place(side));
            for word in &mut words[at.saturating_sub(2)..at] {
                word.used |= ["on", "to", "the", "my", "at", "in"].contains(&word.low.as_str());
            }
            words[at].used = true;
            for word in &mut words[at + 1..] {
                let more = ["side", "half", "hand", "of", "the", "my", "screen"];
                if !more.contains(&word.low.as_str()) {
                    break;
                }
                word.used = true;
            }
        }
    }
    // Private is its own window already.
    if how.contains(&How::Private) {
        how.retain(|h| *h != How::NewWindow);
    }
    how.dedup();
    how
}

/// How sure a name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sure {
    Slip,
    AKind,
    ItsName,
}

/// The app that is named from here on, and how many words that takes.
fn app_at(words: &[Word], at: usize, installed: &[App]) -> Option<(Named, usize, Sure)> {
    let longest = words[at..].iter().take(4).take_while(|w| !w.used).count();
    for many in (1..=longest).rev() {
        let said = words[at..at + many]
            .iter()
            .map(|w| w.low.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        // "The downloads folder" is no app, whatever apps are called.
        let after = words.get(at + many).map_or("", |w| w.low.as_str());
        let no_app = [
            "folder",
            "folders",
            "file",
            "files",
            "directory",
            "website",
            "site",
            "page",
            "video",
            "settings",
            "document",
            "picture",
        ];
        if no_app.contains(&after) && many < longest || SMALL.contains(&said.as_str()) {
            continue;
        }
        let whole_name = |app: &&App| {
            let short = app.id.rsplit('.').next().unwrap_or_default().to_lowercase();
            app.name.to_lowercase() == said || app.program.to_lowercase() == said || short == said
        };
        let named = |app: App, sure| {
            let said = said.clone();
            Some((
                Named {
                    said,
                    app: Some(app),
                    any: false,
                },
                many,
                sure,
            ))
        };
        if let Some(app) = installed.iter().find(whole_name) {
            return named(app.clone(), Sure::ItsName);
        }
        let as_a_browser = |name: &str| {
            let here: Vec<App> = installed
                .iter()
                .filter(|a| is_browser(a))
                .cloned()
                .collect();
            browser::named(&here, name)
        };
        if BROWSERS.contains(&said.as_str()) {
            let app = as_a_browser(&said);
            return Some((
                Named {
                    said,
                    app,
                    any: false,
                },
                many,
                Sure::ItsName,
            ));
        }
        let slip = |name: &str| {
            let same_start = said.chars().next() == name.chars().next();
            same_start && name.len() >= 5 && is_typo_of(&said, name)
        };
        let known = |name: &str| known_name(name).is_some();
        if let Some((kind, what)) = apps::kind_of(&said).filter(|_| !known(&said)) {
            // Which of them is the usual one is looked up later.
            let browser = installed.iter().find(|a| is_browser(a));
            if let Some(app) = browser.filter(|_| what == "WebBrowser") {
                let sure = if kind == said {
                    Sure::AKind
                } else {
                    Sure::Slip
                };
                let app = Some(app.clone());
                return Some((
                    Named {
                        said,
                        app,
                        any: true,
                    },
                    many,
                    sure,
                ));
            }
            if let Found::One(app) = apps::find(installed, kind) {
                let sure = if kind == said {
                    Sure::AKind
                } else {
                    Sure::Slip
                };
                return named(app, sure);
            }
        }
        if let Some(app) = installed.iter().find(|a| slip(&a.name.to_lowercase())) {
            return named(app.clone(), Sure::Slip);
        }
        // "Writer" is LibreOffice Writer, when there's only one.
        let mut last = installed.iter().filter(|a| {
            let name = a.name.to_lowercase();
            said.len() > 3 && name.split(' ').count() > 1 && name.split(' ').any(|w| w == said)
        });
        if let Some(app) = last
            .next()
            .filter(|_| last.next().is_none() && !known(&said))
        {
            return named(app.clone(), Sure::AKind);
        }
        if let Some(browser) = BROWSERS.iter().find(|b| slip(b)) {
            if let Some(app) = as_a_browser(browser) {
                return named(app, Sure::Slip);
            }
        }
    }
    None
}

/// Which app it is about, and where that stands in the sentence.
fn read_app(words: &mut [Word], start: usize, installed: &[App]) -> Option<(Named, usize)> {
    let mut best: Option<(u8, usize, usize, Named)> = None;
    let mut first = start;
    while first < words.len()
        && (words[first].used
            || ["a", "an", "the", "my", "new", "up"].contains(&words[first].low.as_str()))
    {
        first += 1;
    }
    let mut leads_first = false;
    for at in start..words.len() {
        if words[at].used {
            continue;
        }
        let Some((named, many, sure)) = app_at(words, at, installed) else {
            continue;
        };
        let a_browser = named.app.as_ref().is_none_or(is_browser);
        let mut back = at;
        while back > start
            && (words[back - 1].used
                || ["a", "an", "the", "my", "new"].contains(&words[back - 1].low.as_str()))
        {
            back -= 1;
        }
        let joined = (back > start).then(|| words[back - 1].low.as_str());
        let points = match joined {
            _ if at == first => {
                leads_first = sure == Sure::ItsName;
                4 + 3 * sure as u8
            }
            Some("in" | "using" | "via" | "through" | "into") => 5 + 3 * sure as u8,
            // "Open vlc with music", but "open the logo with gimp".
            Some("with") if !leads_first || a_browser => 5 + 3 * sure as u8,
            Some("on") if a_browser => 5 + 3 * sure as u8,
            _ if a_browser && sure == Sure::ItsName => 3,
            _ => continue,
        };
        if best.as_ref().is_none_or(|(most, ..)| points > *most) {
            best = Some((points, at, many, named));
        }
    }
    let (_, at, many, named) = best?;
    for word in &mut words[at..at + many] {
        word.used = true;
    }
    for word in &mut words[at + many..] {
        if !["app", "browser", "program", "application", "window"].contains(&word.low.as_str()) {
            break;
        }
        word.used = true;
    }
    Some((named, at))
}

/// The words of one part, without the small ones around it.
fn bare_part(words: &[&Word]) -> Option<String> {
    let text = |words: &[&Word]| words.iter().map(|w| w.raw).collect::<Vec<_>>().join(" ");
    let mut left = words;
    loop {
        let whole = text(left);
        // "Look up train times": the small words belong to it.
        if search(&whole, true).is_some() {
            break;
        }
        if let Some(rest) = after(&whole, TOWARD) {
            let gone = whole.split(' ').count() - rest.split_whitespace().count();
            left = &left[gone..];
            continue;
        }
        match left {
            [first, rest @ ..] if SMALL.contains(&first.low.as_str()) => left = rest,
            _ => break,
        }
    }
    while let [rest @ .., last] = left {
        if !SMALL.contains(&last.low.as_str()) && last.low != "now" {
            break;
        }
        left = rest;
    }
    (!left.is_empty()).then(|| text(left))
}

/// The parts of a request to open something. `None` when it's only an app, a
/// site or a file by its name, or no such request.
pub(super) fn read(text: &str, installed: &[App]) -> Option<Parts> {
    if text.contains('\n') || text.len() > 300 {
        return None;
    }
    let mut text = without_politeness(text);
    for start in ["i would like", "i'd like", "id like"] {
        if let Some(rest) = after(&text, &[start]) {
            text = format!("give me {rest}");
        }
    }
    let first = text.to_lowercase().split(' ').next()?.to_string();
    if ASKS.contains(&first.as_str()) && after(&text, &["put on"]).is_none() {
        return None;
    }
    let maybe = after(&text, OPENS)
        .or_else(|| after(&text, MAYBE))
        .or_else(|| after(&text, TOWARD));
    let (rest, surely) = match after(&text, SURELY) {
        Some(rest) => (rest, true),
        None => (maybe.unwrap_or(&text), false),
    };
    if rest.is_empty() {
        return None;
    }
    let mut words = words_of(rest);
    let asks = words
        .first()
        .is_some_and(|w| ASKS.contains(&w.low.as_str()));
    if asks || words.iter().any(|w| NOT_NOW.contains(&w.low.as_str())) {
        return None;
    }
    let how = read_how(&mut words);
    let app = read_app(&mut words, 0, installed);
    let private = how.contains(&How::Private);
    let has = |all: &[&str]| words.iter().any(|w| all.iter().any(|a| near(&w.low, a)));
    // A private chat is one with me.
    let a_window = has(NOUNS) || words.iter().any(|w| is_incognito(&w.low));
    if app.is_none() && !(private && a_window) || has(&["chat", "conversation"]) {
        return None;
    }
    // "Real quick" at the end is no place to go to.
    let ends = words.iter().rposition(|w| {
        w.used || !SOON.contains(&w.low.as_str()) && !SMALL.contains(&w.low.as_str())
    });
    let ends = ends
        .filter(|at| words[*at].used)
        .map_or(words.len(), |at| at + 1);
    for word in &mut words[ends..] {
        word.used = true;
    }
    let mut pieces: Vec<(usize, Vec<&Word>)> = Vec::new();
    let mut open = false;
    for (at, word) in words.iter().enumerate() {
        if word.used {
            open = false;
            continue;
        }
        if !open {
            pieces.push((at, Vec::new()));
        }
        open = !word.stop;
        if let Some((_, piece)) = pieces.last_mut() {
            piece.push(word);
        }
    }
    let only_in = pieces.last().is_some_and(|(_, piece)| {
        piece.len() > 1 && piece[0].low == "in" && app.as_ref().is_some_and(|(_, at)| *at == 0)
    });
    let a_reason = pieces
        .last()
        .is_some_and(|(_, piece)| REASONS.contains(&piece[0].low.as_str()));
    let found: Vec<String> = pieces
        .iter()
        .filter_map(|(_, piece)| bare_part(piece))
        .collect();
    let to = (!found.is_empty()).then(|| found.join(" "));
    let app = app.map(|(named, _)| named);
    // "Open firefox and calculator" names two apps.
    if let (Some(to), true) = (&to, app.is_some()) {
        let with_and = text
            .to_lowercase()
            .contains(&format!("and {}", to.to_lowercase()));
        let words = words_of(to);
        let a_kind = apps::kind_of(to).is_some_and(|(kind, _)| kind == to.to_lowercase());
        let two = a_kind
            || app_at(&words, 0, installed)
                .is_some_and(|(_, many, sure)| many == words.len() && sure == Sure::ItsName);
        if with_and && two {
            return None;
        }
    }
    // "Evolution, the mail program" says the same app twice.
    let twice = |to: &String, named: &Named| {
        let low = to.to_lowercase();
        let kind = apps::kind_of(&low).or_else(|| {
            let ends = [" program", " app", " browser", " application"];
            ends.iter()
                .find_map(|end| apps::kind_of(low.strip_suffix(end)?))
        });
        let app = named.app.as_ref();
        kind.is_some_and(|(_, kind)| app.is_some_and(|a| a.categories.iter().any(|c| c == kind)))
    };
    let to = match (to, &app) {
        (Some(to), Some(named)) if twice(&to, named) => None,
        (to, _) => to,
    };
    // "And turn the volume up" is something else to do.
    let adds = pieces.last().is_some_and(|(_, piece)| {
        let word = |at: usize| piece.get(at).map_or("", |w| w.low.as_str());
        let small = ["go", "to", "on", "at", "with", "visit", "take", "head"];
        ["and", "then"].contains(&word(0)) && !small.contains(&word(1))
    });
    if adds
        && to
            .as_ref()
            .is_some_and(|to| search(to, true).is_none() && !is_a_site(to))
    {
        return None;
    }
    // Only its name, which needs no reading in parts.
    if how.is_empty() && to.is_none() {
        return None;
    }
    // "Get rid of firefox" says nothing about where to go.
    let a_browser = app
        .as_ref()
        .is_none_or(|n| n.app.as_ref().is_none_or(is_browser));
    let leads = to.as_ref().is_some_and(|to| match a_browser {
        true => search(to, true).is_some() || is_a_site(to),
        false => to.contains('.'),
    });
    // "Firefox full screen" may be about the window that is there.
    let starts = maybe.is_some() && app.is_some() && words.first().is_some_and(|w| w.used);
    if !(surely || private || leads || starts && to.is_none()) {
        return None;
    }
    Some(Parts {
        app,
        how,
        to,
        only_in,
        surely,
        a_reason,
    })
}

fn is_a_site(said: &str) -> bool {
    let (site, said_so) = without_kind(said);
    said_so || known_name(&site.to_lowercase()).is_some() || address(&site).is_some()
}

/// Where it goes, once looked for on this computer.
enum Goal {
    /// What it is called, and what the program gets.
    There(String, String),
    /// Looked for on the web, as nobody told me its address.
    Searched(String, String),
    Several(Vec<PathBuf>),
    Unclear(String),
    Nothing,
}

/// The option for a window of its own.
fn new_window_option(app: &App) -> Option<&'static str> {
    let program = format!("{} {}", app.program, app.id).to_lowercase();
    let all = [
        "firefox",
        "chrom",
        "brave",
        "edge",
        "vivaldi",
        "librewolf",
        "waterfox",
        "epiphany",
        "nautilus",
        "texteditor",
        "gnome-text-editor",
        "ptyxis",
        "code",
    ];
    all.iter()
        .any(|p| program.contains(p))
        .then_some("--new-window")
}

impl Assistant {
    /// Do each part that is clear, and ask about the one that isn't.
    pub(super) fn open_in_parts(&mut self, parts: &Parts) -> Option<Reply> {
        let installed = (self.parts.apps)();
        let app = match &parts.app {
            Some(Named { any: true, .. }) => self.usual_browser(&installed),
            Some(Named { app: Some(app), .. }) => Some(app.clone()),
            Some(Named {
                said, app: None, ..
            }) => return Some(self.no_such_browser(said, parts, &installed)),
            None => self.usual_browser(&installed),
        };
        let Some(app) = app else {
            return Some(Reply::sorry(t!("open_parts.theres_no_browser_here_yet_so")));
        };
        let goal = match &parts.to {
            None => Goal::Nothing,
            Some(to) => self.goal(to, &app, parts),
        };
        let goal = match goal {
            Goal::Unclear(_) if !parts.surely => return None,
            Goal::Unclear(_) if parts.a_reason => Goal::Nothing,
            goal => goal,
        };
        let option = match () {
            _ if parts.is_private() => match browser::private_option(&app) {
                Some(option) => Some(option),
                None => return Some(self.no_private_window(&app, parts)),
            },
            _ if parts.how.contains(&How::NewWindow) => new_window_option(&app),
            _ => None,
        };
        let (label, target, more) = match goal {
            Goal::There(name, target) => (Some(name), Some(target), None),
            Goal::Searched(name, target) => {
                let more = t!("open_parts.i_dont_know_the_address_of", name = name);
                (
                    Some(format!("a web search for {name}")),
                    Some(target),
                    Some(more),
                )
            }
            Goal::Several(paths) => return Some(self.which_of(&paths, &app, parts)),
            Goal::Unclear(what) => (
                None,
                None,
                Some(t!("open_parts.what_should_i_do_with", what = what)),
            ),
            Goal::Nothing => (None, None, None),
        };
        let name = match (label, parts.manner()) {
            (Some(label), "") => t!("open_parts.in", label = label, name = app.name),
            (Some(label), "in a private window") => {
                t!(
                    "open_parts.in_a_private_window_in",
                    label = label,
                    name = app.name
                )
            }
            (Some(label), manner) => t!(
                "open_parts.in_2",
                label = label,
                name = app.name,
                manner = manner
            ),
            (None, "in a private window") => format!("a private window in {}", app.name),
            (None, "in a new window") => format!("a new window of {}", app.name),
            (None, _) => app.name.clone(),
        };
        let before: Vec<u64> = self.windows().iter().map(|w| w.id).collect();
        let is_terminal = app.categories.iter().any(|c| c == "TerminalEmulator");
        let mut reply = match (option, &target) {
            (_, Some(folder)) if is_terminal => {
                let command = in_that_folder(&app, folder);
                self.launch_own(&name, &app, &command)
            }
            (None, None) => self.launch_app(&app),
            // "In the browser" is what the desktop opens a page with anyway.
            (None, Some(target)) if parts.app.as_ref().is_none_or(|named| named.any) => {
                self.launch_target(&name, target)
            }
            (None, Some(target)) => self.launch_in(&name, &app, target),
            (Some(option), target) => {
                let command = apps::command_with(&app, option, target.as_deref());
                self.launch_own(&name, &app, &command)
            }
        };
        if let Some(to) = parts.place().filter(|_| reply.ok) {
            self.put_there(&mut reply, &before, &app, to);
        }
        if let Some(more) = more.filter(|_| reply.ok) {
            reply.asks |= more.ends_with('?');
            reply.step_aside &= !reply.asks;
            reply.text = format!("{} {more}", reply.text);
        }
        Some(reply)
    }

    fn usual_browser(&self, installed: &[App]) -> Option<App> {
        let usual = self.look_up("xdg-settings get default-web-browser").stdout;
        let id = usual.trim().trim_end_matches(".desktop");
        installed
            .iter()
            .find(|a| a.id == id)
            .or_else(|| installed.iter().find(|a| is_browser(a)))
            .cloned()
    }

    /// The new window goes where it was asked to be.
    fn put_there(&mut self, reply: &mut Reply, before: &[u64], app: &App, to: Move) {
        let open = self.windows();
        let window = open
            .iter()
            .find(|w| !before.contains(&w.id))
            .or_else(|| open.iter().find(|w| w.app == app.name))
            .map(|w| w.id);
        let moved = window.is_some_and(|id| self.finish_windows(&[id], to).ok);
        let place = match to {
            Move::Left => "on the left",
            Move::Right => "on the right",
            Move::Maximize => "on the whole screen",
            _ => "out of the way",
        };
        reply.text = match moved {
            true => format!("{}, {place}.", reply.text.trim_end_matches('.')),
            false => t!(
                "open_parts.i_couldnt_put_it",
                text = reply.text,
                place = place
            ),
        };
    }

    fn goal(&mut self, said: &str, app: &App, parts: &Parts) -> Goal {
        let low = said.to_lowercase();
        let a_browser = is_browser(app);
        let (site, _) = without_kind(said);
        let path = |path: PathBuf| {
            let name = paths::friendly(&path);
            Goal::There(name, path.to_string_lossy().into_owned())
        };
        if a_browser {
            if let Some(browser::To::Search(words, place)) = search(said, true) {
                let (name, address) = browser::search_address(&words, place);
                return Goal::There(name, address);
            }
            if let Some(address) = address(&site) {
                return Goal::There(site, address);
            }
            if let Some((name, address)) = known_name(&site.to_lowercase()) {
                return Goal::There(name.to_string(), address.to_string());
            }
        }
        let direct = self.parts.home.join(paths::expand_home(said));
        if (said.contains('/') || said.contains('.')) && direct.exists() {
            return path(direct);
        }
        let has_kind = |app: &App, kind: &str| app.categories.iter().any(|c| c == kind);
        let for_folders = has_kind(app, "FileManager") || has_kind(app, "TerminalEmulator");
        let bare = low
            .trim_start_matches("the ")
            .trim_start_matches("my ")
            .trim_end_matches(" folder")
            .trim_end_matches(" directory");
        if for_folders
            || bare.len() < low.len() && (low.ends_with("folder") || low.ends_with("directory"))
        {
            if let Some(folder) = self.known_folder(bare).or_else(|| self.folder(bare)) {
                return path(folder);
            }
        }
        // A file, by its name or by the words in it.
        let ending = low.rsplit_once('.').map(|(_, end)| end);
        let a_file = ending.is_some_and(|end| (2..=5).contains(&end.len()) && !low.contains(' '));
        if !a_browser && !for_folders || a_file {
            const NOT_IN_IT: &[&str] = &[
                "file", "document", "video", "film", "movie", "song", "picture", "photo", "image",
                "the", "my", "a", "of", "called", "named", "doc",
            ];
            let words: Vec<String> = low
                .split_whitespace()
                .filter(|w| !NOT_IN_IT.contains(w))
                .map(str::to_string)
                .collect();
            let query = Query {
                words,
                ..Query::default()
            };
            let mut hits = match query.words.is_empty() {
                true => Vec::new(),
                false => find::search(&self.parts.home, &query, 6),
            };
            hits.retain(|hit| !hit.path.is_dir());
            let exactly = |hit: &&find::Hit| {
                hit.path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase() == low)
            };
            if let Some(hit) = hits.iter().find(exactly) {
                return path(hit.path.clone());
            }
            match hits.len() {
                0 => {}
                1 => return path(hits.remove(0).path),
                _ => return Goal::Several(hits.into_iter().map(|h| h.path).collect()),
            }
        }
        if a_browser && !parts.only_in && !a_file {
            let (_, address) = browser::search_address(&site, None);
            return Goal::Searched(site, address);
        }
        Goal::Unclear(said.to_string())
    }

    fn which_of(&self, paths: &[PathBuf], app: &App, parts: &Parts) -> Reply {
        let manner = [parts.manner(), place_in_words(parts)].join(" ");
        paths.iter().fold(
            Reply::ask_back(t!("open_parts.i_found_a_few_which_one")),
            |reply, path| {
                let name = paths::friendly(path);
                let say = format!("open {name} in {} {manner}", app.name);
                reply.choice(name, say.trim_end().replace("  ", " "))
            },
        )
    }

    /// Never the other kind of window without a word.
    fn no_private_window(&self, app: &App, parts: &Parts) -> Reply {
        let rest = parts
            .to
            .as_ref()
            .map_or(String::new(), |to| t!("open_parts.in_3", to = to));
        Reply::ask_back(t!("open_parts.i_dont_know_how_to_get", name = app.name)).choice(
            t!("open_parts.open_it_as_usual"),
            format!("open {rest}{}", app.name),
        )
    }

    fn no_such_browser(&self, said: &str, parts: &Parts, installed: &[App]) -> Reply {
        let name = browser::with_capitals(said);
        let Some(other) = self.usual_browser(installed) else {
            return Reply::sorry(t!(
                "open_parts.isnt_installed_here_and_no_other",
                name = name
            ))
            .choice(
                t!("open_parts.install", name = name),
                format!("install {name}"),
            );
        };
        let to = parts
            .to
            .as_ref()
            .map_or(String::new(), |to| match search(to, true) {
                Some(_) => format!(" and {to}"),
                None => format!(" and go to {to}"),
            });
        let words = [
            format!("open {}", other.name),
            parts.manner().to_string(),
            place_in_words(parts).to_string(),
        ]
        .join(" ");
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        Reply::sorry(t!("open_parts.isnt_installed_here", name = name))
            .choice(
                t!("open_parts.use", name = other.name),
                format!("{words}{to}"),
            )
            .choice(
                t!("open_parts.install", name = name),
                format!("install {name}"),
            )
    }
}

fn place_in_words(parts: &Parts) -> &'static str {
    match parts.place() {
        Some(Move::Left) => "on the left",
        Some(Move::Right) => "on the right",
        Some(Move::Maximize) => "full screen",
        Some(Move::Minimize) => "minimized",
        _ => "",
    }
}

/// A terminal starts where it was asked to.
fn in_that_folder(app: &App, folder: &str) -> String {
    let program = apps::program_of(&app.file).unwrap_or_else(|| app.program.clone());
    let folder = quote(folder);
    let is = |name: &str| {
        format!("{program} {}", app.id)
            .to_lowercase()
            .contains(name)
    };
    if is("ptyxis") {
        t!(
            "open_parts.new_window_working_directory",
            program = program,
            folder = folder
        )
    } else if is("gnome-terminal") || is("org.gnome.terminal") {
        t!(
            "open_parts.window_working_directory",
            program = program,
            folder = folder
        )
    } else {
        format!("cd {folder} && {program}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(name: &str, id: &str, category: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            categories: vec![category.into()],
            program: id.into(),
            file: format!("/nowhere/{id}.desktop").into(),
            ..App::default()
        }
    }

    fn installed() -> Vec<App> {
        vec![
            here("Firefox", "firefox", "WebBrowser"),
            here("Brave", "com.brave.Browser", "WebBrowser"),
            here("Ladybird", "org.ladybird.Ladybird", "WebBrowser"),
            here("Files", "org.gnome.Nautilus", "FileManager"),
            here("Spotify", "spotify", "Audio"),
        ]
    }

    /// The app, how, and the rest.
    fn r(text: &str) -> Option<(String, Vec<How>, String)> {
        let parts = read(text, &installed())?;
        let to = parts.to.unwrap_or_default();
        let to = match search(&to, true) {
            Some(browser::To::Search(words, None)) => format!("?{words}"),
            Some(browser::To::Search(words, Some(site))) => format!("{site}?{words}"),
            _ => without_kind(&to).0,
        };
        Some((parts.app.map_or(String::new(), |a| a.said), parts.how, to))
    }

    #[test]
    fn any_browser_goes_to_any_site() {
        for (text, app, to) in [
            ("open firefox to google", "firefox", "google"),
            ("open firefox and go to google", "firefox", "google"),
            ("open firefox then go to google", "firefox", "google"),
            ("Open Firefox to Google.", "firefox", "Google"),
            ("firefox to google", "firefox", "google"),
            ("firefox youtube", "firefox", "youtube"),
            (
                "open firefox at example.com/page",
                "firefox",
                "example.com/page",
            ),
            (
                "launch chromium and take me to wikipedia",
                "chromium",
                "wikipedia",
            ),
            ("open youtube in firefox", "firefox", "youtube"),
            ("open youtube in the firefox browser", "firefox", "youtube"),
            ("go to youtube in brave", "brave", "youtube"),
            (
                "open the wikipedia website in chrome",
                "chrome",
                "wikipedia",
            ),
            ("use chrome to go to reddit", "chrome", "reddit"),
            ("open reddit with librewolf please", "librewolf", "reddit"),
            (
                "can you open ladybird and go to github",
                "ladybird",
                "github",
            ),
            ("open my browser to bobs burgers", "browser", "bobs burgers"),
            ("open the browser and go to cnn", "browser", "cnn"),
            ("in firefox go to netflix", "firefox", "netflix"),
            (
                "open firefox and search for cat videos",
                "firefox",
                "?cat videos",
            ),
            (
                "open firefox and google cat videos",
                "firefox",
                "google?cat videos",
            ),
            (
                "google cat videos in firefox",
                "firefox",
                "google?cat videos",
            ),
            (
                "search youtube for guitar lessons in brave",
                "brave",
                "youtube?guitar lessons",
            ),
        ] {
            assert_eq!(r(text), Some((app.into(), vec![], to.into())), "{text}");
        }
    }

    #[test]
    fn a_window_is_private_when_someone_says_so() {
        for (text, app, to) in [
            ("open firefox in incognito mode", "firefox", ""),
            ("open an incognito window", "", ""),
            ("Private window please", "", ""),
            ("open youtube in a private window", "", "youtube"),
            ("open a private tab in brave", "brave", ""),
            (
                "open firefox in icognito mode to google",
                "firefox",
                "google",
            ),
            ("go to google in firefox, private", "firefox", "google"),
        ] {
            let private = vec![How::Private];
            assert_eq!(r(text), Some((app.into(), private, to.into())), "{text}");
        }
        for text in [
            "what is incognito mode",
            "is my chat private",
            "start a private chat",
            "how do i open a private window",
            "private",
            "make my folder private",
            "close the private window",
        ] {
            assert_eq!(r(text), None, "{text}");
        }
    }

    #[test]
    fn other_things_are_left_alone() {
        for text in [
            "open firefox",
            "firefox",
            "close firefox",
            "install firefox",
            "is firefox open",
            "put firefox on the left side",
            "open firefox and calculator",
            "open firefox every day at 8 am",
            "open my downloads",
            "open the garage",
            "who made firefox",
            "make firefox the default browser",
            "open google maps",
            "remind me to open firefox to pay rent",
            "firefox is slow",
            "open spotify",
            "i need help with my files",
            "get rid of firefox",
            "show me files from last week",
            "start firefox at login",
            "use dark mode in firefox",
            "i want to see big files",
            "make a folder in files",
        ] {
            assert_eq!(r(text), None, "{text}");
        }
    }
}
