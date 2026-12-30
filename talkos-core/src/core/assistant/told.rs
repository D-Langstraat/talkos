// ============================================================================
// File: talkos-core/src/core/assistant/told.rs
// Module: What Someone Tells (facts to remember)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what someone tells about a person, a place, a band or a project, and
// keeps it.
//
//   - Example: "That's not right, please remember slow harvey is a band the
//     rain barrel is the album name, they are from cedar falls" holds an ask
//     and three facts.
//   - The ask may stand anywhere, and "they" is whoever came first.
//   - Each fact is kept as a sentence of its own, with the name in it. So a
//     question about it finds it in any chat.
//   - The way: `without_the_ask` takes "remember" out, `bare` takes the talk
//     off, `clauses` cuts the rest into pieces, and `facts_in` makes a
//     sentence of each.
//   - How it fits in: engine.rs calls `read` and `be_told`. learned.rs keeps
//     the facts, and uses `name_asked` to find them again.
//   - Limit: it goes by lists of English words and not by grammar.
// ============================================================================

use super::engine::{Assistant, Session};
use super::learned::{Care, Lesson};
use super::private_chat::Later;
use super::reply::Reply;
use super::voice;
use crate::core::text::is_typo_of;
use crate::t;

/// What was found in a message that tells something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Told {
    /// They said to remember it.
    pub asked: bool,
    /// What was said before it was wrong.
    pub corrects: bool,
    /// Each fact by itself, with the name in it.
    pub notes: Vec<String>,
    /// All of them the way one says it: "Slow Harvey is a band. They're from
    /// Cedar Falls."
    pub says: String,
}

// ============================================================================
// Word Lists
// ============================================================================

/// Talk that can stand before a fact. It is taken off.
const BEFORE: &[&str] = &[
    "please",
    "pls",
    "plz",
    "can you",
    "could you",
    "would you",
    "will you",
    "just",
    "also",
    "and",
    "so",
    "ok",
    "okay",
    "hey",
    "paco",
    "well",
    "oh",
    "um",
    "always",
    "you should",
    "you need to",
    "i want you to",
    "i need you to",
    "but",
    "then",
    "now",
    "really",
    "that",
    "it",
    "this",
    ":",
    "for the record",
    "just so you know",
    "fyi",
    "by the way",
    "btw",
    "note that",
    "you know",
    "to",
    "for me",
    "i said",
    "i told you",
];
/// Talk that can stand after a fact. It is taken off too.
const AFTER: &[&str] = &[
    "please",
    "pls",
    "plz",
    "ok",
    "okay",
    "by the way",
    "btw",
    "fyi",
    "for the record",
    "thanks",
    "just so you know",
    "for me",
    "and",
    "always",
    "this",
    "that",
    "it",
    "can you",
    "could you",
    "paco",
    "will you",
    "will you please",
    "now",
];
/// Words that say that what Paco said before was wrong.
const WRONG: &[&str] = &[
    "that's not correct",
    "that is not correct",
    "that isn't correct",
    "that's incorrect",
    "that's not right",
    "that is not right",
    "that isn't right",
    "that's wrong",
    "that is wrong",
    "that's not true",
    "that isn't true",
    "this is wrong",
    "you're wrong",
    "you got that wrong",
    "you got it wrong",
    "that was wrong",
    "not correct",
    "not right",
    "not true",
    "wrong",
    "incorrect",
    "nope",
    "no",
    "nah",
    "actually",
    "correction",
    "sorry",
    "it's not that",
];
/// Asks to keep something, besides the word itself.
const KEEP: &[&str] = &[
    "keep in mind that",
    "keep in mind",
    "keep that in mind",
    "keep this in mind",
    "keep it in mind",
    "don't forget that",
    "don't forget this",
    "don't forget it",
    "don't forget",
    "never forget that",
    "never forget",
    "make a note that",
    "make a note of that",
    "make a note",
    "take note that",
    "write down that",
    "write that down",
];
/// Words that stand for a name, and what the name gets in their place: "their
/// album" becomes "Slow Harvey's album".
const THEY: &[(&str, &str)] = &[
    ("they", ""),
    ("he", ""),
    ("she", ""),
    ("it", ""),
    ("that", ""),
    ("their", "'s"),
    ("his", "'s"),
    ("her", "'s"),
    ("its", "'s"),
];
/// Forms of "to be" that can stand in a fact.
const BE: &[&str] = &["is", "are", "was", "were"];
/// What people, places and things do in a sentence worth keeping.
const DOES: &[&str] = &[
    "lives", "live", "works", "work", "meets", "meet", "runs", "run", "wrote", "writes", "plays",
    "play", "owns", "own", "makes", "made", "sells", "opens", "closes", "starts", "ends",
    "teaches", "drives", "built", "founded", "started", "directed", "sings", "likes", "loves",
    "hates", "has", "have", "comes", "come", "came", "moved", "belongs", "means", "stands",
    "costs", "studies", "manages", "leads", "leaves", "arrives", "speaks", "needs", "uses", "died",
    "retired",
];
/// Kinds of things. "Slow Harvey is band" misses its small word, and gets it
/// back when one of these follows.
const KINDS: &[&str] = &[
    "band",
    "singer",
    "film",
    "movie",
    "book",
    "album",
    "song",
    "town",
    "city",
    "village",
    "street",
    "company",
    "shop",
    "cafe",
    "restaurant",
    "bar",
    "school",
    "friend",
    "person",
    "place",
    "project",
    "game",
    "show",
    "podcast",
    "team",
    "club",
    "dog",
    "cat",
    "boat",
    "river",
    "lake",
    "musician",
    "writer",
    "painter",
    "teacher",
    "doctor",
    "group",
    "country",
    "island",
];

// ============================================================================
// Internal Helpers: Taking the Talk Off
// ============================================================================

/// Returns the text in small letters, with the plain apostrophe.
fn low(text: &str) -> String {
    text.to_lowercase().replace('\u{2019}', "'")
}

/// Takes `start` off the front of the text and returns the rest, or None when
/// the text begins with something else.
///
/// Only whole words count, and capitals don't matter. `'a` tells Rust that the
/// result is a piece of `text` and no copy.
fn cut<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let head = text.get(..start.len())?;
    let rest = &text[start.len()..];
    let whole = rest
        .chars()
        .next()
        .is_none_or(|c| !c.is_alphanumeric() && c != '\'');
    (head.eq_ignore_ascii_case(start) && whole)
        .then(|| rest.trim_start_matches([' ', ',', ':', '.', '!', ';', '-']))
}

/// The same for the end of the text.
fn cut_end<'a>(text: &'a str, end: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(end.len())?;
    let tail = text.get(at..)?;
    let whole = text[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric());
    (tail.eq_ignore_ascii_case(end) && whole)
        .then(|| text[..at].trim_end_matches([' ', ',', ':', '.', '!', ';', '-']))
}

/// Takes the first of `all` that fits off the text, by `cut` or `cut_end`. The
/// longest is tried first, so that "that's not right" goes as a whole.
fn cut_any<'a>(
    text: &'a str,
    all: &[&str],
    cut: fn(&'a str, &str) -> Option<&'a str>,
) -> Option<&'a str> {
    let mut all: Vec<&&str> = all.iter().collect();
    all.sort_by_key(|w| std::cmp::Reverse(w.len()));
    all.into_iter().find_map(|w| cut(text, w))
}

/// Returns true if this is the word "remember", also with a slip in it.
fn is_remember(word: &str) -> bool {
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    word == "remember" || word.starts_with("re") && word.len() >= 7 && is_typo_of(&word, "remember")
}

/// Returns the text without the ask to remember, and whether there was one.
///
/// When "remember" is about something else, as in "do you remember" or
/// "remember to buy milk", the text comes back whole and the answer is false.
fn without_the_ask(text: &str) -> (String, bool) {
    let words: Vec<&str> = text.split_whitespace().collect();
    if let Some(at) = words.iter().position(|w| is_remember(w)) {
        let before = words[..at].join(" ");
        let after = words[at + 1..].join(" ");
        let lead = low(&before);
        let last = lead
            .split_whitespace()
            .next_back()
            .unwrap_or("")
            .to_string();
        let mine = [
            "i", "you", "we", "don't", "can't", "cannot", "do", "didn't", "they", "never", "to",
            "me", "i'll", "i'd", "always", "hardly",
        ];
        let polite = [
            "can you",
            "could you",
            "would you",
            "will you",
            "should",
            "want you to",
            "need you to",
            "like you to",
            "ask you to",
            "sure to",
        ]
        .iter()
        .any(|p| lead.ends_with(p));
        let next = low(&after);
        let next = next.split_whitespace().next().unwrap_or("");
        let other = [
            "when", "what", "how", "me", "to", "where", "who", "why", "if", "our", "us",
        ];
        // The word before tells who remembers. "I remember" is no ask, but "can
        // you remember" is one, and the word after can still make it a question
        // or a reminder.
        if mine.contains(&last.as_str()) && !polite || other.contains(&next) {
            return (text.to_string(), false);
        }
        let after = cut_any(&after, &["that", "this", "it"], cut)
            .unwrap_or(&after)
            .to_string();
        let keep = [before.trim().to_string(), after.trim().to_string()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        return (keep, true);
    }
    let lower = low(text);
    let mut keep: Vec<&&str> = KEEP.iter().collect();
    keep.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for ask in keep {
        if let Some(at) = lower.find(*ask).filter(|_| lower.len() == text.len()) {
            let rest = format!("{}, {}", text[..at].trim(), text[at + ask.len()..].trim());
            return (rest.trim_matches([',', ' ', ':']).to_string(), true);
        }
    }
    (text.to_string(), false)
}

/// Returns the text without the talk around it, and whether that talk said
/// that something was wrong.
fn bare(text: &str) -> (&str, bool) {
    let mut text = text.trim_matches([' ', ',', '.', '!', ':', ';', '-']);
    let mut corrects = false;
    loop {
        if let Some(rest) = cut_any(text, WRONG, cut) {
            corrects = true;
            text = rest;
        } else if let Some(rest) =
            cut_any(text, BEFORE, cut).filter(|rest| !starts_a_clause(text, rest))
        {
            text = rest;
        } else if let Some(rest) = cut_any(text, AFTER, cut_end).filter(|rest| rest.contains(' ')) {
            text = rest;
        } else {
            return (text.trim(), corrects);
        }
    }
}

/// Returns true if `whole` begins with "it", "that" or "this" as the start of
/// a fact, like "it is a cat". The same words are also just talk. `rest` is
/// the text without that word.
fn starts_a_clause(whole: &str, rest: &str) -> bool {
    let first = low(whole.split_whitespace().next().unwrap_or(""));
    let next = low(rest.split_whitespace().next().unwrap_or(""));
    ["it", "that", "this"].contains(&first.as_str()) && is_verb(&next)
}

// ============================================================================
// Internal Helpers: Finding the Facts
// ============================================================================

/// Returns true if the word is a verb that is known here, in small letters.
fn is_verb(word: &str) -> bool {
    BE.contains(&word) || DOES.contains(&word)
}

/// Returns the text with short forms written out: "they're" is "they are", and
/// "it's" is "it is".
fn in_full(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let lower = low(word);
            match lower.as_str() {
                "they're" | "theyre" => "they are".to_string(),
                "he's" | "hes" => "he is".to_string(),
                "she's" | "shes" => "she is".to_string(),
                "it's" => "it is".to_string(),
                "that's" | "thats" => "that is".to_string(),
                _ => word.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns where the first known verb stands, looking from place `from` on. It
/// has at least one word before it and one after it.
fn verb_at(words: &[&str], from: usize) -> Option<usize> {
    let from = from.max(1);
    (from..words.len()).find(|&i| is_verb(&low(words[i])) && i + 1 < words.len())
}

/// Returns the clauses of a text one after the other, also where nobody put a
/// comma. A piece without a verb of its own is added to the one before.
fn clauses(text: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for part in text.split(['.', ';', ',', '!', '\n']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        for (i, piece) in part.split(" and ").enumerate() {
            let words: Vec<&str> = piece.split_whitespace().collect();
            let whole = verb_at(&words, 0).is_some_and(|at| at <= 6);
            match all.last_mut().filter(|_| !whole) {
                Some(last) => {
                    last.push_str(if i > 0 { " and " } else { ", " });
                    last.push_str(piece);
                }
                None => all.push(piece.to_string()),
            }
        }
    }
    all.iter().flat_map(|clause| run_on(clause)).collect()
}

/// Cuts a clause that holds two: "slow harvey is band the rain barrel is the
/// album name". Returns it whole when there is only one.
fn run_on(clause: &str) -> Vec<String> {
    let words: Vec<&str> = clause.split_whitespace().collect();
    let Some(first) = verb_at(&words, 0) else {
        return vec![clause.to_string()];
    };
    let Some(second) = (first + 2..words.len())
        .find(|&i| BE.contains(&low(words[i]).as_str()) && i + 1 < words.len())
    else {
        return vec![clause.to_string()];
    };
    const BEGINS: &[&str] = &[
        "the", "they", "he", "she", "it", "their", "his", "her", "its", "my", "our", "his",
    ];
    // The next one begins at the last word that can begin one.
    let at = (first + 2..second)
        .rev()
        .find(|&i| BEGINS.contains(&low(words[i]).as_str()));
    match at {
        Some(at) => {
            let mut all = vec![words[..at].join(" ")];
            all.extend(run_on(&words[at..].join(" ")));
            all
        }
        None => vec![clause.to_string()],
    }
}

/// Returns a name with capitals: "cedar falls" gives "Cedar Falls". When the
/// text has a capital already, the writer chose them and it stays as it is.
fn as_a_name(text: &str) -> String {
    if text.chars().any(char::is_uppercase) {
        return text.to_string();
    }
    // "The prime minister of ..." is no name, but what someone is.
    if text.starts_with("the ") && text.contains(" of ") {
        return text.to_string();
    }
    const SMALL: &[&str] = &[
        "of", "the", "and", "in", "on", "at", "for", "a", "an", "de", "la",
    ];
    text.split(' ')
        .enumerate()
        .map(|(i, word)| match i > 0 && SMALL.contains(&word) {
            true => word.to_string(),
            false => first_up(word),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns the word with its first letter big.
fn first_up(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// "It's a boat, not a bar" is about a boat. "She is not at home" and "it is
/// not a boat" say something with their "not", so they stay whole.
fn without_what_it_isnt(clause: &str) -> &str {
    let says_enough = |before: &&str| {
        let words: Vec<&str> = before.split_whitespace().collect();
        verb_at(&words, 0).is_some_and(|at| at + 1 < words.len())
    };
    let parts = [" not a ", " not an "].into_iter();
    let before = parts.filter_map(|not| Some(clause.split_once(not)?.0));
    before
        .map(|before| before.trim_end_matches([',', ' ']))
        .find(says_enough)
        .unwrap_or(clause)
}

/// The facts in a text that tells something, one sentence for each.
/// `about` is who was spoken of before.
fn facts_in(text: &str, about: Option<&str>) -> Vec<(String, String)> {
    // `main` is who the text is about, and the form of "to be" that goes with
    // that name.
    let mut main: Option<(String, String)> = about.map(|a| (as_a_name(a), "is".to_string()));
    let mut all = Vec::new();
    for clause in clauses(&in_full(text)) {
        let clause = clause.trim();
        let clause = without_what_it_isnt(clause);
        let words: Vec<&str> = clause.split_whitespace().collect();
        let Some(at) = verb_at(&words, 0).filter(|at| *at <= 6) else {
            continue;
        };
        let (who, verb) = (words[..at].join(" "), low(words[at]));
        let mut rest = words[at + 1..].join(" ");
        let first = low(words[0]);
        let mine = ["my", "our", "i", "we"].contains(&first.as_str());
        let they = THEY.iter().find(|(word, _)| *word == first);
        // "The rain barrel is the album name"
        let name_of = low(&rest)
            .strip_prefix("the ")
            .and_then(|r| r.strip_suffix(" name").or_else(|| r.strip_suffix(" title")))
            .map(str::to_string);
        if let (Some(kind), Some((main, _)), true) = (&name_of, &main, BE.contains(&verb.as_str()))
        {
            let value = as_a_name(&who);
            all.push((
                t!("told.s_is", main = main, kind = kind, value = value),
                t!("told.the_is", kind = kind, value = value),
            ));
            continue;
        }
        // "from cedar falls", also after "a band"
        if let Some(at) = format!(" {}", low(&rest)).find(" from ") {
            if let (Some(before), Some(place)) = (rest.get(..at), rest.get(at + 5..)) {
                rest = t!(
                    "told.from",
                    before = before,
                    place = as_a_name(place.trim())
                );
            }
        }
        if BE.contains(&verb.as_str()) && KINDS.contains(&low(&rest).as_str()) {
            rest = format!("a {rest}");
        }
        match (they, &main) {
            (Some((_, belongs)), Some((name, be))) => {
                let verb = if BE.contains(&verb.as_str()) {
                    be.clone()
                } else {
                    verb
                };
                let more = words[1..at].join(" ");
                let who = [format!("{name}{belongs}"), more].join(" ");
                let said = first_up(&format!("{} {} {rest}", words[..at].join(" "), words[at]));
                all.push((format!("{} {verb} {rest}", who.trim()), said));
            }
            // Nobody knows who "they" are.
            (Some(_), None) => {}
            (None, _) => {
                let says_what = BE.contains(&verb.as_str())
                    && ["a ", "an ", "the ", "my ", "from ", "our "]
                        .iter()
                        .any(|start| low(&rest).starts_with(start));
                let small = ["the", "a", "an", "this", "that"].contains(&first.as_str());
                let who = match says_what && !mine && !small {
                    true => as_a_name(&who),
                    false => who,
                };
                // "Tess runs it"
                if let (Some((name, _)), Some(start)) =
                    (&main, cut_end(&rest, "it").or(cut_end(&rest, "them")))
                {
                    rest = format!("{start} {name}").trim().to_string();
                }
                let whole = format!("{who} {verb} {rest}");
                if main.is_none() && !mine {
                    let be = if verb == "are" { "are" } else { "is" };
                    main = Some((who, be.to_string()));
                }
                all.push((whole.clone(), first_up(&whole)));
            }
        }
    }
    all
}

// ============================================================================
// Public API
// ============================================================================

/// Reads what a message tells, or returns None when there is nothing to keep.
///
/// There is something when they asked for it to be remembered, or when they put
/// an answer of Paco's right. `about` is who was spoken of before, for a
/// "they".
pub(super) fn read(text: &str, about: Option<&str>) -> Option<Told> {
    if text.trim_end().ends_with('?') && !text.to_lowercase().contains("remember")
        || text.len() > 400
    {
        return None;
    }
    let (without, asked) = without_the_ask(text.trim().trim_end_matches('?'));
    let mut parts = Vec::new();
    let mut corrects = false;
    // The talk can stand before each sentence.
    for part in without.split_inclusive(['.', '!', ',']) {
        let (rest, wrong) = bare(part);
        corrects |= wrong;
        if !rest.is_empty() {
            parts.push(rest.to_string());
        }
    }
    if !asked && !corrects {
        return None;
    }
    let mut facts = facts_in(&parts.join(", "), about);
    if !asked {
        // Without the word for it, only what is said of someone by name.
        let named = |note: &str| {
            let first = note.split(' ').next().unwrap_or("");
            let first = if first.eq_ignore_ascii_case("the") {
                note.split(' ').nth(1).unwrap_or("")
            } else {
                first
            };
            first.chars().next().is_some_and(char::is_uppercase)
                && ![
                    "I", "It", "That", "This", "There", "You", "He", "She", "They", "We",
                ]
                .contains(&first)
        };
        facts.retain(|(note, _)| named(note));
    }
    if facts.is_empty() {
        return None;
    }
    let says: Vec<String> = facts.iter().map(|(_, says)| format!("{says}.")).collect();
    Some(Told {
        asked,
        corrects,
        notes: facts.into_iter().map(|(note, _)| note).collect(),
        says: says.join(" "),
    })
}

/// Returns who or what a question is about, by name: "where is slow harvey
/// from" gives "slow harvey". None when it names nobody.
pub(super) fn name_asked(text: &str) -> Option<String> {
    let bare = text.trim().trim_end_matches(['?', '!', '.', ' ']);
    let whole = in_full(bare);
    let whole = cut_any(
        &whole,
        &["hey", "ok", "so", "paco", "and", "do you know"],
        cut,
    )
    .unwrap_or(&whole);
    const ASKS: &[&str] = &[
        "who is",
        "who are",
        "who was",
        "who were",
        "who's",
        "whos",
        "what is",
        "what are",
        "what's",
        "whats",
        "where is",
        "where are",
        "where's",
        "wheres",
        "where does",
        "where do",
        "when was",
        "when were",
        "tell me about",
        "have you heard of",
        "do you know",
        "what do you know about",
        "what can you tell me about",
        "ever heard of",
    ];
    let rest = cut_any(whole, ASKS, cut)?;
    let rest = [
        "from",
        "born",
        "founded",
        "formed",
        "started",
        "come from",
        "live",
        "located",
        "based",
        "made",
        "released",
    ]
    .iter()
    .find_map(|end| cut_end(rest, end))
    .unwrap_or(rest);
    let name = rest.split("'s ").next().unwrap_or(rest).trim();
    let first = low(name.split(' ').next().unwrap_or(""));
    let plain = [
        "my", "your", "this", "that", "it", "he", "she", "they", "you", "i", "a", "an", "there",
        "here", "his", "her", "their", "our", "these", "those", "up", "wrong", "new", "using",
    ];
    let words = name.split(' ').count();
    ((1..=5).contains(&words) && name.len() > 2 && !plain.contains(&first.as_str()))
        .then(|| name.to_string())
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Keeps each fact, and reads them back in one line.
    ///
    /// A fact that needs a question first, or may not be kept, is handed on by
    /// itself. In a private chat it is asked first whether to write at all.
    pub(super) fn be_told(&mut self, session: &mut Session, told: Told) -> Reply {
        // What I said before was wrong, and shouldn't be said again.
        if told.corrects {
            let last = self.turns.iter_mut().rev().find(|t| t.role == "assistant");
            if let Some(turn) = last {
                turn.text = format!("(That was wrong. {})", told.says);
                turn.sent = None;
            }
        }
        if let [only] = told.notes.as_slice() {
            return self.learn(session, Lesson::Note(only.clone()));
        }
        let (plain, rest): (Vec<Lesson>, Vec<Lesson>) = told
            .notes
            .into_iter()
            .map(Lesson::Note)
            .partition(|lesson| lesson.care() == Care::Keep);
        // One that needs a question, or may not be kept, goes its own way.
        if let Some(lesson) = rest.into_iter().next() {
            for lesson in plain {
                self.keep_lesson(lesson, false);
            }
            return self.learn(session, lesson);
        }
        let later = (plain.clone(), told.says.clone());
        if let Some(ask) = self.ask_to_write(session, || Later::LearnAll(later.0, later.1)) {
            return ask;
        }
        self.keep_all(plain, &told.says)
    }

    /// Keeps all of these and reads them back with `says`. The first one that
    /// can't be kept ends it, and its reply says why.
    pub(super) fn keep_all(&mut self, lessons: Vec<Lesson>, says: &str) -> Reply {
        for lesson in lessons {
            let reply = self.keep_lesson(lesson, false);
            if !reply.ok {
                return reply;
            }
        }
        Reply::say(format!("{says} {}", voice::will_remember()))
    }

    /// Returns who was spoken of in the message before this one, for a "they".
    /// None when that message asked about nobody by name.
    pub(super) fn spoken_of(&self) -> Option<String> {
        let mut said = self.turns.iter().rev().filter(|turn| turn.role == "user");
        said.next();
        name_asked(&said.next()?.text)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The ask is found in any place of the sentence, and each fact becomes a
    /// sentence with the name. Sentences that only have such words in them give
    /// nothing.
    #[test]
    fn a_not_that_says_something_stays() {
        for (clause, left) in [
            ("it is a boat not a bar", "it is a boat"),
            ("the Mill is a pub, not a bakery", "the Mill is a pub"),
            (
                "my aunt is not at home on fridays",
                "my aunt is not at home on fridays",
            ),
            (
                "the red ones are not all mine",
                "the red ones are not all mine",
            ),
            ("Otto is not a baker", "Otto is not a baker"),
        ] {
            assert_eq!(without_what_it_isnt(clause), left, "{clause}");
        }
    }

    #[test]
    fn an_ask_to_remember_is_heard_anywhere() {
        for (text, notes) in [
            (
                "thats not correct pleaes remember slow harvey is band the rain barrel is the album name, they are from cedar falls",
                &[
                    "Slow Harvey is a band",
                    "Slow Harvey's album is The Rain Barrel",
                    "Slow Harvey is from Cedar Falls",
                ][..],
            ),
            ("remember that slow harvey is a band from cedar falls", &["Slow Harvey is a band from Cedar Falls"]),
            ("my desk is number 12, remember that", &["my desk is number 12"]),
            ("Priya's cafe is on Elm Street. Please remember.", &["Priya's cafe is on Elm Street"]),
            ("no, the Larks are from Cork", &["the Larks are from Cork"]),
            ("keep in mind that otto is a baker and he works at night", &["Otto is a baker", "Otto works at night"]),
        ] {
            let told = read(text, None).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(told.notes, notes, "{text}");
        }
        for text in [
            "take a snapshot so i don't have to remember it",
            "a record of it without me having to try to remember it",
            "do you remember slow harvey?",
            "i can't remember the name",
            "remember to buy milk",
            "remember when we went to oslo",
            "no",
            "actually open firefox",
            "that's not right",
            "wrong folder",
            "no, the folder",
            "you remember it wrong",
        ] {
            assert_eq!(read(text, None), None, "{text}");
        }
    }

    /// "They" becomes the name that was spoken of before.
    #[test]
    fn they_is_whoever_was_spoken_of() {
        let told = read("no, they are from Duluth", Some("copper lantern")).unwrap();
        assert_eq!(told.notes, ["Copper Lantern is from Duluth"]);
        assert_eq!(told.says, "They are from Duluth.");
    }

    /// The name is found in questions about someone, and other questions give
    /// none.
    #[test]
    fn a_question_about_a_name() {
        for (text, name) in [
            ("where is slow harvey from?", Some("slow harvey")),
            ("who is Ana Ruiz", Some("Ana Ruiz")),
            (
                "tell me about the quiet mapmakers",
                Some("the quiet mapmakers"),
            ),
            ("what's tin sparrow's album", Some("tin sparrow")),
            ("what is my name", None),
            ("where am i", None),
            ("what time is it", None),
        ] {
            assert_eq!(name_asked(text).as_deref(), name, "{text}");
        }
    }
}

// END OF FILE
