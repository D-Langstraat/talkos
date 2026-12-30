// ============================================================================
// File: talkos-core/src/core/assistant/relabel.rs
// Module: Relabel (own words in the window)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What someone can see, they can change by saying so: the words in the
// window, like the hint in the box or the name of a button.
//
//   - Early: a sentence that quotes something on the screen is about that
//     thing. So this comes before anything that only sounds alike. It needs
//     no model and takes quoted words exactly as they were typed.
//   - Honest: words that say what a switch does, or what a yes covers, stay
//     true, whatever someone would like to read there.
//   - How it fits: the engine calls understand() and then relabel(). Which
//     pieces there are is in WORDS in theme.rs, and the new words are saved
//     with the rest of the look.
//   - Limit: only sentences in English are understood.
// ============================================================================

use super::engine::{Assistant, Session};
use super::reply::Reply;
use crate::core::text::is_typo_of;
use crate::core::theme::{fit_to_show, true_words, Shown, Theme, WORDS};
use crate::core::undo::LOOK;
use crate::t;

// ============================================================================
// Public API: What Can Be Wished
// ============================================================================

/// What should happen to words on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// Other words for this piece. Empty takes it away, and `None` brings back
    /// the usual ones.
    Say(&'static Shown, Option<String>),
    /// Without its words nobody could find it again.
    MustSaySomething(&'static Shown),
    /// It says what something really does.
    StaysTrue(&'static str),
    /// It's on the screen, in an answer or on a button under one.
    Elsewhere(String),
}

// ============================================================================
// Internal Helpers: Reading Words and Quotes
// ============================================================================

/// A part of the sentence: quoted, or plain.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Bit {
    text: String,
    quoted: bool,
}

/// The sentence with each quote in one piece.
///
/// Returns the bits in their order. Plain ones that are empty are left out.
fn bits(text: &str) -> Vec<Bit> {
    let letters: Vec<char> = text.trim().chars().collect();
    // Which signs close a quote that begins with `open`. The curly ones come in
    // pairs, the straight ones close themselves.
    let closes = |open: char| match open {
        '"' => &['"'][..],
        '\'' => &['\''],
        '\u{201c}' => &['\u{201d}'],
        '\u{2018}' => &['\u{2019}'],
        _ => &[],
    };
    // True where no letter or digit stands, which also means the start and the
    // end of the text.
    let edge = |at: Option<&char>| at.is_none_or(|c| !c.is_alphanumeric());
    let (mut all, mut plain, mut at) = (Vec::new(), String::new(), 0);
    while at < letters.len() {
        let open = letters[at];
        let ends = closes(open);
        let starts_here = !ends.is_empty() && edge(at.checked_sub(1).and_then(|b| letters.get(b)));
        // An apostrophe closes nothing: "it's".
        let end = (at + 1..letters.len())
            .filter(|_| starts_here)
            .find(|&i| ends.contains(&letters[i]) && i > at + 1 && edge(letters.get(i + 1)));
        match end {
            // mem::take moves the plain text out and leaves an empty string for
            // what comes after the quote.
            Some(end) => {
                all.push(Bit {
                    text: std::mem::take(&mut plain),
                    quoted: false,
                });
                all.push(Bit {
                    text: letters[at + 1..end].iter().collect(),
                    quoted: true,
                });
                at = end + 1;
            }
            None => {
                plain.push(open);
                at += 1;
            }
        }
    }
    all.push(Bit {
        text: plain,
        quoted: false,
    });
    all.retain(|bit| bit.quoted || !bit.text.trim().is_empty());
    all
}

/// The words of `text` in small letters. A dot inside a word stays, so that the
/// name of a file can be told.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !(c.is_alphanumeric() || "'.".contains(c)))
        .map(|w| w.trim_matches(['.', '\'']).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The same words with one blank between them, for comparing.
fn plain(text: &str) -> String {
    words(text).join(" ")
}

/// Whether somebody means what is `shown` with what they `said`. In longer
/// words a typing mistake is forgiven.
fn same(said: &str, shown: &str) -> bool {
    let (said, shown) = (plain(said), plain(shown));
    said == shown || shown.len() >= 8 && is_typo_of(&said, &shown)
}

/// The piece that shows these words now, or did as it was made.
///
/// None when nothing in the window says that.
fn showing(said: &str, look: &Theme) -> Option<&'static Shown> {
    let now = WORDS.iter().find(|w| same(said, look.says(w)));
    now.or_else(|| WORDS.iter().find(|w| same(said, w.usual())))
}

/// What the plain words around a quote call it: "the typing hint".
///
/// `said` is a part of the sentence. None when no piece has such a name.
fn called(said: &str) -> Option<&'static Shown> {
    let said = words(said);
    let fits = |name: &str| {
        let name: Vec<&str> = name.split(' ').collect();
        said.windows(name.len()).any(|w| w == name)
    };
    WORDS
        .iter()
        .find(|w| w.called().iter().any(|name| fits(name)))
}

/// Between what it says and what it should say.
const TURNS: &[&str] = &[
    "to say",
    "to read",
    "should say",
    "should read",
    "to",
    "into",
    "with",
    "say",
    "says",
    "read",
    "as",
];
/// Words that ask for a change.
const VERBS: &[&str] = &[
    "change", "rename", "replace", "make", "turn", "set", "call", "let", "have", "swap", "switch",
    "edit", "label", "want", "instead", "relabel", "should", "when",
];
/// Words that take a piece away.
const AWAY: &[&str] = &["hide", "remove", "drop", "lose", "delete"];
/// Words that bring the usual words back.
const BACK: &[&str] = &["back", "restore", "show", "reset", "unhide"];
/// These are about files, names, chats and the like, and not about the window.
const OTHER: &[&str] = &[
    "file",
    "files",
    "folder",
    "folders",
    "document",
    "wallpaper",
    "clock",
    "dock",
    "my",
    "this",
    "wifi",
    "called",
    "named",
    "search",
    "find",
];

/// Words that want nothing to be there. They count only in a sentence that
/// has nothing else to say, see AROUND.
const EMPTY: &[&str] = &[
    "blank", "empty", "nothing", "clear", "gone", "without", "hide", "remove", "drop", "lose",
    "delete", "erase",
];
/// Words that want the usual text again.
const AS_IT_WAS: &[&str] = &[
    "back",
    "restore",
    "reset",
    "unhide",
    "original",
    "originally",
    "normal",
    "default",
    "before",
];
/// Around what is pointed at and what has to come of it. With any other word
/// the sentence is about something else.
const AROUND: &[&str] = &[
    "a",
    "actually",
    "all",
    "an",
    "and",
    "any",
    "around",
    "as",
    "at",
    "be",
    "box",
    "bring",
    "can",
    "change",
    "completely",
    "could",
    "cursor",
    "do",
    "don't",
    "dont",
    "field",
    "fine",
    "for",
    "get",
    "give",
    "have",
    "hint",
    "i",
    "i'd",
    "id",
    "in",
    "instead",
    "is",
    "it",
    "it's",
    "its",
    "just",
    "keep",
    "label",
    "leave",
    "let",
    "let's",
    "like",
    "line",
    "make",
    "me",
    "my",
    "need",
    "no",
    "not",
    "now",
    "of",
    "ok",
    "okay",
    "old",
    "on",
    "one",
    "only",
    "or",
    "out",
    "over",
    "part",
    "piece",
    "place",
    "please",
    "put",
    "rather",
    "read",
    "reads",
    "reading",
    "really",
    "rid",
    "said",
    "say",
    "saying",
    "says",
    "screen",
    "set",
    "should",
    "show",
    "so",
    "some",
    "space",
    "spot",
    "stay",
    "take",
    "text",
    "that",
    "the",
    "then",
    "there",
    "thing",
    "this",
    "to",
    "top",
    "turn",
    "up",
    "want",
    "was",
    "way",
    "what",
    "when",
    "where",
    "which",
    "window",
    "with",
    "word",
    "words",
    "would",
    "you",
];

// ============================================================================
// Internal Helpers: Pointing at Words
// ============================================================================

/// "Where it says start just leave that blank": points at words on the screen,
/// quoted or not, or at what was changed a moment ago, and says what has to
/// come of them.
///
/// `look` is how the window looks now, `last` the piece that was changed a
/// moment ago, and `quotes` how many quotes are in the text. None when nothing
/// is pointed at, or when a word is left that does not belong to such a
/// sentence.
fn pointed_at(
    text: &str,
    look: &Theme,
    last: Option<&'static Shown>,
    quotes: usize,
) -> Option<Wish> {
    // `low` has one entry for each entry of `whole`, also an empty one. So a
    // position means the same word in both, and the new text can be cut from
    // what was really typed.
    let whole: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = whole.iter().map(|w| plain(w)).collect();
    if whole.len() > 24 {
        return None;
    }
    let asks = ["how", "why", "who", "does", "is", "did"];
    let first = low.first().map_or("", String::as_str);
    if asks.contains(&first)
        || first == "what"
        || first == "where" && low.get(1).is_some_and(|w| asks.contains(&w.as_str()))
    {
        return None;
    }
    // Whether something right before this word points to it: "it says ...",
    // "the word ...".
    let points = |at: usize| {
        let before = |back: usize| at.checked_sub(back).map_or("", |i| low[i].as_str());
        match before(1) {
            "says" | "said" | "saying" | "reads" => true,
            "word" | "words" | "text" | "label" => ["the", "that"].contains(&before(2)),
            _ => false,
        }
    };
    // "The start up there": an article before it, and a place after it.
    let up_there = |at: usize, end: usize| {
        let before = at.checked_sub(1).map_or("", |i| low[i].as_str());
        let after = low[end..].join(" ");
        ["the", "that"].contains(&before)
            && ["up there", "on top", "in the box", "at the top", "there"]
                .iter()
                .any(|place| after.starts_with(place))
    };
    // Every place in the sentence is tried, and at each one the longest text
    // first. So "new chat" is found before "chat" could be.
    let found = (0..low.len()).find_map(|at| {
        (1..=6.min(low.len() - at)).rev().find_map(|many| {
            let end = at + many;
            let said = low[at..end].join(" ");
            let piece = WORDS.iter().find(|w| {
                let now = plain(look.says(w));
                !said.is_empty() && (now == said || plain(w.usual()) == said)
            })?;
            (points(at) || up_there(at, end)).then_some((piece, at, end))
        })
    });
    let (piece, at, end) = match found {
        Some(found) => found,
        None => {
            let named = called(text);
            // The piece can also be meant by its own name, or be the last one
            // that was changed. Then no words of the sentence belong to it.
            (named.or(last)?, 0, 0)
        }
    };
    let rest: Vec<usize> = (0..low.len()).filter(|i| *i < at || *i >= end).collect();
    let known = |i: usize| {
        let word = low[i].as_str();
        word.is_empty()
            || AROUND.contains(&word)
            || EMPTY.contains(&word)
            || AS_IT_WAS.contains(&word)
    };
    let has = |some: &[&str]| rest.iter().any(|i| some.contains(&low[*i].as_str()));
    let two = |a: &str, b: &str| {
        // Whether these two words follow each other in what is left.
        let pair = |w: &[usize]| low[w[0]] == a && low[w[1]] == b;
        rest.windows(2).any(pair)
    };
    // Two quotes are what it says and what it should say, letter for letter.
    if quotes < 2 && rest.iter().all(|i| known(*i)) {
        let empty = has(EMPTY)
            || has(&["cursor"])
            || has(&["take"]) && has(&["out"])
            || ["text", "words", "word", "hint", "label"]
                .iter()
                .any(|w| two("no", w) || two("any", w) && has(&["don't", "dont", "not"]));
        if has(AS_IT_WAS) || !empty && has(&["old"]) && has(&["bring", "want", "put"]) {
            return Some(Wish::Say(piece, None));
        }
        if empty {
            return Some(match piece.can_go {
                true => Wish::Say(piece, Some(String::new())),
                false => Wish::MustSaySomething(piece),
            });
        }
    }
    // Other words for it, and only for what was pointed at.
    // A `?` alone on a line: without words that were pointed at, the function
    // ends here.
    found?;
    let from = (end..low.len()).find(|i| {
        ["to", "say", "read", "put", "write", "with", "into"].contains(&low[*i].as_str())
    })?;
    if !(0..at).chain(end..from).all(known) {
        return None;
    }
    let mut new: Vec<&str> = whole[from + 1..].to_vec();
    // "To start instead please": what only rounds off the sentence is not part
    // of the new words.
    while new
        .last()
        .is_some_and(|w| ["there", "instead", "please", "now"].contains(&plain(w).as_str()))
        && new.len() > 1
    {
        new.pop();
    }
    let new = new.join(" ");
    let new = new.trim_matches(['"', '\'', '\u{201c}', '\u{201d}', '\u{2018}', '\u{2019}']);
    Some(Wish::Say(piece, Some(fit_to_show(new)?)))
}

// ============================================================================
// Public API
// ============================================================================

/// Finds out whether `text` wants other words in the window, and which.
///
/// `look` is how the window looks now. `shown` is what else can be seen: the
/// last answer and the buttons under it. `last` is what was changed a moment
/// ago. None means that the sentence is for other code.
pub(super) fn understand(
    text: &str,
    look: &Theme,
    shown: &[String],
    last: Option<&'static Shown>,
) -> Option<Wish> {
    if text.len() > 240 || text.contains('\n') {
        return None;
    }
    let bits = bits(text);
    let around: String = bits
        .iter()
        .filter(|b| !b.quoted)
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let around_words = words(&around);
    let has = |any: &[&str]| around_words.iter().any(|w| any.contains(&w.as_str()));
    let quotes: Vec<&str> = bits
        .iter()
        .filter(|b| b.quoted)
        .map(|b| b.text.as_str())
        .collect();
    let first = around_words.first().map_or("", String::as_str);
    // First what points at words, then a sentence without quotes, and only then
    // the quotes. The first two are more exact about the rest of the sentence.
    if let Some(wish) = pointed_at(text, look, last, quotes.len()) {
        return Some(wish);
    }
    if let Some((piece, new)) = without_quotes(text, look).filter(|_| quotes.is_empty()) {
        return Some(Wish::Say(piece, Some(new)));
    }
    if ["how", "what", "why", "who", "where"].contains(&first) || has(OTHER) {
        return None;
    }
    // Something with a dot in it is a file.
    if around_words.iter().any(|w| w.contains('.')) {
        return None;
    }
    let away = has(AWAY) || around.to_lowercase().contains("get rid of");
    let back = !away && has(BACK) && !has(&["say", "says"]);
    if away || back {
        let piece = match quotes[..] {
            [one] => showing(one, look),
            [] => called(&around),
            _ => None,
        }?;
        return match away {
            true => piece.can_go.then(|| Wish::Say(piece, Some(String::new()))),
            false => Some(Wish::Say(piece, None)),
        };
    }
    if !has(VERBS) {
        return None;
    }
    let (old, new) = match quotes[..] {
        [one, two] => match around.to_lowercase() {
            // "Say this instead of that"
            low if low.contains("instead of") && !first.starts_with("instead") => (two, one),
            _ => (one, two),
        },
        // One quote is what it should say, or what it says now.
        [one] => {
            let at = bits.iter().position(|b| b.quoted)?;
            let before = bits[..at]
                .iter()
                .map(|b| b.text.as_str())
                .collect::<String>();
            let after = bits[at + 1..]
                .iter()
                .map(|b| b.text.as_str())
                .collect::<String>();
            if let Some(piece) = called(&before).or_else(|| ends_in_a_piece(&before, look)) {
                return Some(Wish::Say(piece, Some(fit_to_show(one)?)));
            }
            let (_, new) = split_at_turn(after.trim())?;
            return known(one, &new, look, shown);
        }
        [] => {
            let (old, new) = split_at_turn(around.trim())?;
            // Without quotes only a piece with a name of its own is sure.
            let piece = called(&old)?;
            return Some(Wish::Say(piece, Some(fit_to_show(&new)?)));
        }
        _ => return None,
    };
    known(old, new, look, shown)
}

// ============================================================================
// Internal Helpers: From the Old Words to the New
// ============================================================================

/// Decides what happens when `old` should become `new`.
///
/// The result says whether it is a piece that can change, words that have to
/// stay true, or a part of an answer. None when `old` is nowhere on the screen.
fn known(old: &str, new: &str, look: &Theme, shown: &[String]) -> Option<Wish> {
    if let Some(piece) = showing(old, look) {
        return Some(Wish::Say(piece, Some(fit_to_show(new)?)));
    }
    if let Some(stays) = true_words().find(|w| same(old, w)) {
        return Some(Wish::StaysTrue(stays));
    }
    let old = plain(old);
    let there = shown.iter().any(|s| {
        let s = plain(s);
        // A single word is found in many answers by chance, so only several
        // words count as a part of one.
        s == old || old.contains(' ') && s.contains(&old)
    });
    there.then_some(Wish::Elsewhere(old))
}

/// "Change say what you want to ask me anything", "call the box ask me
/// anything": most people type no quotes. What stands on the screen, word for
/// word where the old words belong, tells just as much.
///
/// Returns the piece and its new words, or None when it is not that clear.
fn without_quotes(text: &str, look: &Theme) -> Option<(&'static Shown, String)> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_end_matches(" please").trim();
    let text = ["please ", "can you ", "could you "]
        .iter()
        .find_map(|polite| text.strip_prefix(polite))
        .unwrap_or(text);
    let (verb, rest) = text.split_once(' ')?;
    let verb = verb.to_lowercase();
    if ["call", "name", "label"].contains(&verb.as_str()) {
        let rest = rest.strip_prefix("the ")?;
        let low = rest.to_lowercase();
        // The longest name that fits wins, so a name is not cut by a shorter
        // one.
        let (piece, name) = WORDS
            .iter()
            .flat_map(|w| w.called().iter().map(move |name| (w, name.as_str())))
            .filter(|(_, name)| low.starts_with(&format!("{name} ")))
            .max_by_key(|(_, name)| name.len())?;
        return Some((piece, fit_to_show(rest.get(name.len()..)?.trim())?));
    }
    if !["change", "rename", "replace", "make", "turn", "swap"].contains(&verb.as_str()) {
        return None;
    }
    // Every "to" in the sentence could be the turn. Only one that has the words
    // of a piece right before it counts, and of those the first.
    [" to say ", " to read ", " to ", " into ", " with "]
        .iter()
        .flat_map(|turn| rest.match_indices(turn))
        .filter_map(|(at, turn)| {
            let piece = ends_in_a_piece(&rest[..at], look)?;
            // One word alone is as well about something else.
            let said = plain(&rest[..at]);
            let several =
                plain(look.says(piece)).contains(' ') || plain(piece.usual()).contains(' ');
            let only = [plain(look.says(piece)), plain(piece.usual())]
                .iter()
                .any(|shown| {
                    // "?" is in no list, so it stands for "does not end with
                    // these words".
                    let before = said.strip_suffix(shown.as_str()).unwrap_or("?").trim();
                    [
                        "",
                        "the",
                        "the words",
                        "the text",
                        "where it says",
                        "the hint",
                        "the button",
                    ]
                    .contains(&before)
                });
            (several && only).then_some((at, turn, piece))
        })
        .min_by_key(|(at, turn, _)| (*at, std::cmp::Reverse(turn.len())))
        .and_then(|(at, turn, piece)| Some((piece, fit_to_show(rest[at + turn.len()..].trim())?)))
}

/// "Change where it says Paco to": the words on the screen, without quotes.
///
/// `before` is the text up to the new words. None when it does not end with
/// words that the window shows.
fn ends_in_a_piece(before: &str, look: &Theme) -> Option<&'static Shown> {
    let mut said = words(before);
    while said.last().is_some_and(|w| {
        TURNS.iter().any(|t| t.split(' ').any(|t| t == w))
            || ["button", "label"].contains(&w.as_str())
    }) {
        said.pop();
    }
    (1..=said.len().min(6)).rev().find_map(|many| {
        let tail = said[said.len() - many..].join(" ");
        WORDS
            .iter()
            .find(|w| plain(look.says(w)) == tail || plain(w.usual()) == tail)
    })
}

/// "the hint to type here": what it's about, and the new words.
///
/// None when there is no such word in between, or nothing behind it.
fn split_at_turn(text: &str) -> Option<(String, String)> {
    let low = text.to_lowercase();
    // The positions found in the small letters are used in the original. That
    // works only when both have the same length, and a few letters of the world
    // change theirs.
    if low.len() != text.len() {
        return None;
    }
    let mut turns: Vec<&&str> = TURNS.iter().collect();
    // Of two turns at the same place the longer one counts: "to say" before
    // "to".
    turns.sort_by_key(|t| std::cmp::Reverse(t.len()));
    let (at, end) = turns
        .iter()
        .filter_map(|turn| {
            let inside = low
                .find(&format!(" {turn} "))
                .map(|at| (at, at + turn.len() + 2));
            let start = low
                .starts_with(&format!("{turn} "))
                .then_some((0, turn.len() + 1));
            start.or(inside)
        })
        .min_by_key(|(at, end)| (*at, std::cmp::Reverse(*end)))?;
    let new = text[end..].trim().trim_end_matches(" please").trim();
    (!new.is_empty()).then(|| (text[..at].to_string(), new.to_string()))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// What else can be read in the window: the last answer and its buttons.
    pub(super) fn on_the_screen(&self, session: &Session) -> Vec<String> {
        let last = self.turns.iter().rev().find(|turn| turn.role != "user");
        let buttons = session.choices.iter().map(|choice| choice.label.clone());
        buttons.chain(last.map(|turn| turn.text.clone())).collect()
    }

    /// Carries out `wish`: saves the new words with the look, or explains why
    /// they can not change.
    ///
    /// The reply comes with an undo. The piece is remembered, so that "make
    /// that blank" right after it is understood.
    pub(super) fn relabel(&mut self, wish: Wish) -> Reply {
        let (piece, new) = match wish {
            Wish::Say(piece, new) => (piece, new),
            Wish::MustSaySomething(piece) => {
                return Reply::sorry(t!("relabel.must_say_something", name = piece.name()))
            }
            Wish::StaysTrue(what) => {
                return Reply::sorry(t!("relabel.says_what_really_happens_there_so", what = what))
            }
            Wish::Elsewhere(what) => {
                self.parts
                    .journal
                    .note("Someone wanted to change words that can't be changed yet");
                return Reply::sorry(t!("relabel.is_part_of_an_answer_and", what = what));
            }
        };
        self.relabelled = Some((piece, self.asked_so_far));
        let before = Theme::load();
        let mut look = before.clone();
        match &new {
            // The usual words are not saved. The piece then follows the
            // language again.
            Some(new) if new != piece.usual() => {
                look.words.insert(piece.id.to_string(), new.clone());
            }
            _ => {
                look.words.remove(piece.id);
            }
        }
        if look == before {
            return Reply::say(t!("relabel.it_says_that_already"));
        }
        if let Err(e) = look.save() {
            return Reply::sorry(t!("relabel.i_couldnt_keep_that", e = e));
        }
        let says = match new.as_deref() {
            Some("") => t!("relabel.is_gone", name = piece.name()),
            Some(new) => t!("relabel.says_now", name = piece.name(), new = new),
            None => t!(
                "relabel.says_again",
                name = piece.name(),
                usual = piece.usual()
            ),
        };
        let back = before.way_back(&look);
        self.remember_change(
            &says,
            "the words in the window".into(),
            Vec::new(),
            vec![format!("{LOOK}{back}")],
        )
        .in_a_word(t!("few_words.done"), "")
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs understand() on the usual look with one answer on the screen, and
    /// puts the result into two short texts for comparing.
    fn u(text: &str) -> Option<(String, String)> {
        let shown = ["I can start a new chat for you.".to_string()];
        Some(match understand(text, &Theme::default(), &shown, None)? {
            Wish::Say(piece, new) => (piece.usual().into(), new.unwrap_or("USUAL".into())),
            Wish::StaysTrue(_) => ("FIXED".into(), String::new()),
            Wish::MustSaySomething(piece) => ("STAYS".into(), piece.id.into()),
            Wish::Elsewhere(what) => ("ELSEWHERE".into(), what),
        })
    }

    /// Proves what is changed by many sentences, and that others are left
    /// alone.
    #[test]
    fn what_is_seen_can_be_said_another_way() {
        for (text, piece, new) in [
            (
                "change 'say what you want' to \"start\"",
                "Say what you want",
                "start",
            ),
            (
                "change \"say what you want\" to start",
                "Say what you want",
                "start",
            ),
            ("rename 'Chats' to 'Talks'", "Chats", "Talks"),
            (
                "change say what you want to ask me anything",
                "Say what you want",
                "ask me anything",
            ),
            (
                "Rename where it says new chat to start my day",
                "New chat",
                "start my day",
            ),
            (
                "call the box ask me anything",
                "Say what you want",
                "ask me anything",
            ),
            (
                "make the hint say \"It's time\"",
                "Say what you want",
                "It's time",
            ),
            ("change paco to \"Rosie\"", "Paco", "Rosie"),
            ("hide the paco label", "Paco", ""),
            ("put 'copy' back", "copy", "USUAL"),
            ("change 'Never' to 'Maybe'", "FIXED", ""),
            (
                "change 'start a new chat' to 'go'",
                "ELSEWHERE",
                "start a new chat",
            ),
        ] {
            assert_eq!(u(text), Some((piece.into(), new.into())), "{text}");
        }
        for text in [
            "rename 'a.txt' to 'b.txt'",
            "change the volume to 30",
            "rename my folder to chats",
            "say \"hello\"",
            "change 'foo' to 'bar'",
            "copy that",
            "change chats to dark",
            "call the plumber back",
            "make a new chat to plan the trip",
            "it's what's shown",
        ] {
            assert_eq!(u(text), None, "{text}");
        }
    }

    /// Only the number, so that nobody writes code for these.
    ///
    /// At least 8 of 10 sentences in the file have to be right.
    #[test]
    fn others_can_too() {
        let all = include_str!("../../../tests/people/words_unseen.tsv");
        let right = all.lines().filter(|line| {
            let [said, piece, new] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            match piece {
                "NONE" => u(said).is_none(),
                "FIXED" => u(said).is_some_and(|(p, _)| p == "FIXED"),
                piece => u(said) == Some((piece.into(), new.into())),
            }
        });
        let (right, all) = (right.count(), all.lines().count());
        println!("{right} of {all}");
        assert!(right * 10 >= all * 8, "{right} of {all}");
    }

    /// After the hint was made to say "Start".
    ///
    /// Runs all lines of a test file. Returns how many are right, and a line
    /// about each wrong one.
    fn points(all: &str) -> (usize, Vec<String>) {
        let mut look = Theme::default();
        look.words.insert("hint".into(), "Start".into());
        let last = WORDS.iter().find(|w| w.id == "hint");
        let (mut right, mut wrong) = (0, Vec::new());
        for line in all.lines().filter(|l| !l.starts_with('#')) {
            let [said, piece, new] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let got = match understand(said, &look, &[], last) {
                Some(Wish::Say(piece, None)) => (piece.id, "USUAL".to_string()),
                Some(Wish::Say(piece, Some(new))) if new.is_empty() => (piece.id, "EMPTY".into()),
                Some(Wish::Say(piece, Some(new))) => (piece.id, new),
                Some(Wish::MustSaySomething(piece)) => (piece.id, "STAYS".into()),
                Some(Wish::StaysTrue(_)) => ("FIXED", String::new()),
                Some(Wish::Elsewhere(_)) => ("ELSEWHERE", String::new()),
                None => ("NONE", String::new()),
            };
            match got == (piece, new.to_string()) {
                true => right += 1,
                false => wrong.push(format!("{said:?} -> {got:?}")),
            }
        }
        (right, wrong)
    }

    /// Proves that every sentence in this file about pointing is understood.
    #[test]
    fn words_on_the_screen_are_pointed_at() {
        let (_, wrong) = points(include_str!("../../../tests/people/pointing.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Only the number, so that nobody writes code for these.
    ///
    /// At least 21 lines of the file have to be right.
    #[test]
    fn others_point_too() {
        let (right, wrong) = points(include_str!("../../../tests/people/pointing_unseen.tsv"));
        println!("{right} of {}", right + wrong.len());
        assert!(right >= 21, "{right} of {}", right + wrong.len());
    }
}

// END OF FILE
