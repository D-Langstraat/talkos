//! What someone tells me about a person, a place, a band or a project.
//!
//! "That's not right, please remember slow harvey is a band the rain barrel is
//! the album name, they are from cedar falls" holds an ask and three facts. The
//! ask may stand anywhere, and "they" is whoever came first. Each fact is kept
//! as a sentence of its own, so a question about it finds it in any chat.

use super::engine::{Assistant, Session};
use super::learned::{Care, Learned, Lesson};
use super::private_chat::Later;
use super::reply::Reply;
use super::voice;
use crate::core::text::is_typo_of;
use crate::t;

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

/// Talk around a fact, before it or after it.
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
/// "Slow Harvey is band" misses its small word.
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

fn low(text: &str) -> String {
    text.to_lowercase().replace('\u{2019}', "'")
}

/// Take whole words off the front, whatever the size of their letters.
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

fn cut_any<'a>(
    text: &'a str,
    all: &[&str],
    cut: fn(&'a str, &str) -> Option<&'a str>,
) -> Option<&'a str> {
    let mut all: Vec<&&str> = all.iter().collect();
    all.sort_by_key(|w| std::cmp::Reverse(w.len()));
    all.into_iter().find_map(|w| cut(text, w))
}

/// The word that asks for it, also with a slip in it.
fn is_remember(word: &str) -> bool {
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    word == "remember" || word.starts_with("re") && word.len() >= 7 && is_typo_of(&word, "remember")
}

/// Splits the ask off, when there is one. `None` when "remember" is about
/// something else: "do you remember", "remember to buy milk".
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

/// Without the talk around it, and whether that said something was wrong.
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

/// "It is a cat" begins with a word that is also just talk.
fn starts_a_clause(whole: &str, rest: &str) -> bool {
    let first = low(whole.split_whitespace().next().unwrap_or(""));
    let next = low(rest.split_whitespace().next().unwrap_or(""));
    ["it", "that", "this"].contains(&first.as_str()) && is_verb(&next)
}

fn is_verb(word: &str) -> bool {
    BE.contains(&word) || DOES.contains(&word)
}

/// "they're" is "they are", and "it's" is "it is".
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

/// Where the first verb stands, after at least one word.
fn verb_at(words: &[&str], from: usize) -> Option<usize> {
    let from = from.max(1);
    (from..words.len()).find(|&i| is_verb(&low(words[i])) && i + 1 < words.len())
}

/// One clause after the other, also where nobody put a comma.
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

/// "slow harvey is band the rain barrel is the album name" is two.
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

/// "cedar falls" is Cedar Falls. Someone who writes capitals chose them.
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

fn first_up(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// The facts in a text that tells something, one sentence for each.
/// `about` is who was spoken of before.
fn facts_in(text: &str, about: Option<&str>) -> Vec<(String, String)> {
    let mut main: Option<(String, String)> = about.map(|a| (as_a_name(a), "is".to_string()));
    let mut all = Vec::new();
    for clause in clauses(&in_full(text)) {
        let clause = clause.trim();
        // "a boat not a bar"
        let clause = clause.split(" not a").next().unwrap_or(clause).trim();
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

/// Something to keep: they asked for it, or put an answer of mine right.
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

/// The facts in something said in an older chat. Only those about someone or
/// something by name: "the weather in Oslo is bad" was true that day.
pub(super) fn facts_said(text: &str) -> Vec<String> {
    if text.trim_end().ends_with('?') || text.len() > 400 {
        return Vec::new();
    }
    let (without, _) = without_the_ask(text);
    let parts: Vec<String> = without
        .split_inclusive(['.', '!', ','])
        .map(|part| bare(part).0.to_string())
        .filter(|part| !part.is_empty())
        .collect();
    const NO_NAME: &[&str] = &[
        "i",
        "we",
        "you",
        "it",
        "this",
        "that",
        "there",
        "he",
        "she",
        "they",
        "what",
        "who",
        "how",
        "where",
        "when",
        "why",
        "which",
        "if",
        "someone",
        "everyone",
        "nothing",
        "everything",
        "today",
        "tomorrow",
        "yesterday",
        "weather",
        "time",
        "can",
        "do",
        "does",
        "open",
        "make",
        "show",
        "tell",
        "play",
        "computer",
        "screen",
        "wifi",
        "internet",
        "a",
        "an",
        "here",
        "is",
    ];
    facts_in(&parts.join(", "), None)
        .into_iter()
        .map(|(note, _)| note)
        .filter(|note| {
            let low = low(note);
            let mut words = low.split_whitespace();
            let first = words.next().unwrap_or("");
            let first = if first == "the" {
                words.next().unwrap_or("")
            } else {
                first
            };
            !NO_NAME.contains(&first)
        })
        .collect()
}

/// Who or what a question is about, by name: "where is slow harvey from".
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

/// Whether a few tries at one line about a name agree with each other. A model
/// that knows someone says the same year and the same things each time, and
/// one that makes them up does not.
pub(super) fn agree(name: &str, lines: &[String]) -> bool {
    let name = low(name);
    let own: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    const SMALL: &[&str] = &[
        "born",
        "known",
        "with",
        "from",
        "that",
        "this",
        "were",
        "active",
        "year",
        "place",
        "town",
        "located",
        "founded",
        "established",
        "released",
        "famous",
        "renowned",
        "created",
        "made",
        "their",
        "york",
        "united",
        "states",
        "city",
    ];
    let read = |line: &String| {
        let lower = low(line);
        let words: Vec<String> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 3 && !own.contains(w) && !SMALL.contains(w))
            // "Argentina" and "Argentinian" are about the same place.
            .map(|w| w.chars().take(6).collect())
            .filter(|w: &String| !w.chars().all(|c| c.is_ascii_digit()))
            .collect();
        let years: Vec<i32> = lower
            .split(|c: char| !c.is_ascii_digit())
            .filter(|n| n.len() == 4)
            .filter_map(|n| n.parse().ok())
            .collect();
        (words, years)
    };
    let all: Vec<_> = lines.iter().map(read).collect();
    (0..all.len()).any(|a| {
        (a + 1..all.len()).any(|b| {
            let shared = all[a].0.iter().filter(|w| all[b].0.contains(w)).count();
            let apart = all[a]
                .1
                .iter()
                .flat_map(|x| all[b].1.iter().map(move |y| (x - y).abs()))
                .min();
            match apart {
                Some(apart) if apart <= 3 => shared >= 1,
                Some(apart) if apart <= 10 => shared >= 2,
                Some(_) => false,
                None => shared >= 3,
            }
        })
    })
}

/// Says that something is kept now, which only a real save can say.
pub(super) fn claims_to_keep(reply: &str) -> bool {
    let low = low(reply);
    let first = low
        .split(['.', '!', ','])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    [
        "okay",
        "ok",
        "got it",
        "noted",
        "understood",
        "sure",
        "alright",
        "will do",
        "thanks",
    ]
    .contains(&first.as_str())
        || [
            "i'll remember",
            "i will remember",
            "i've noted",
            "i have noted",
            "i've saved",
            "i've updated",
            "i'll keep",
        ]
        .iter()
        .any(|claim| low.contains(claim))
}

/// They want it kept, or say that I was wrong.
pub(super) fn wants_it_kept(text: &str) -> bool {
    let (rest, asked) = without_the_ask(text);
    asked || bare(&rest).1
}

impl Assistant {
    /// Keep each fact, and read them back in one line.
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

    pub(super) fn keep_all(&mut self, lessons: Vec<Lesson>, says: &str) -> Reply {
        for lesson in lessons {
            let reply = self.keep_lesson(lesson, false);
            if !reply.ok {
                return reply;
            }
        }
        Reply::say(format!("{says} {}", voice::will_remember()))
    }

    /// Who was spoken of last, for a "they".
    pub(super) fn spoken_of(&self) -> Option<String> {
        let mut said = self.turns.iter().rev().filter(|turn| turn.role == "user");
        said.next();
        name_asked(&said.next()?.text)
    }

    /// What they told me about this in another chat, in their own words.
    pub(super) fn told_before(&mut self, question: &str) -> Option<Reply> {
        let name = name_asked(question);
        let first = low(question.split_whitespace().next()?);
        let asks = ["who", "when", "where", "which"].contains(&first.as_str());
        let word = match &name {
            Some(name) => name.trim_start_matches("the ").to_string(),
            // The longest word is the rarest one.
            None if asks => question
                .split(|c: char| !c.is_alphanumeric())
                .max_by_key(|w| w.len())
                .filter(|w| w.len() >= 5)?
                .to_string(),
            None => return None,
        };
        let said = self.parts.memory.said_with(&word).ok()?;
        let notes: Vec<(i64, String)> = said
            .into_iter()
            .filter(|(_, text)| !text.trim().eq_ignore_ascii_case(question.trim()))
            .flat_map(|(at, text)| facts_said(&text).into_iter().map(move |note| (at, note)))
            .filter(|(_, note)| low(note).contains(&low(&word)))
            .collect();
        let told = Learned::from_talk(notes);
        let answer = told.recall(question)?;
        let day = told
            .last_told()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|at| at.with_timezone(&chrono::Local).date_naive());
        let today = chrono::Local::now().date_naive();
        let when = match day {
            Some(day) if day == today => t!("told.you_told_me_today").to_string(),
            Some(day) => t!("told.you_told_me_on", format = day.format("%B %-d")),
            None => t!("told.you_told_me").to_string(),
        };
        Some(Reply::say(format!("{when}: {answer}")))
    }

    /// Whether the small model really knows a name, or would make something
    /// up. `None` when nobody can be asked.
    fn can_place(&mut self, name: &str) -> Option<bool> {
        let ask = t!("told.encyclopedia_entry_in_one_line_at", name = name);
        let mut lines = Vec::new();
        for _ in 0..3 {
            lines.push(self.brain.try_out(&ask)?);
            if agree(name, &lines) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// A question about a name that nothing here can place gets an honest
    /// answer, not a story.
    pub(super) fn does_not_know(&mut self, question: &str) -> Option<Reply> {
        if !self.brain.keeps_it_here() || self.learned.knows_about(question) {
            return None;
        }
        let name = name_asked(question)?;
        let low_question = low(question);
        let about_someone = low_question.starts_with("who")
            || [" from", " born", " formed", " founded"]
                .iter()
                .any(|w| low_question.contains(w));
        let looks_like_one = name.split(' ').any(|w| w.starts_with(char::is_uppercase));
        if !about_someone && !looks_like_one || self.can_place(&name)? {
            return None;
        }
        let name = as_a_name(&name);
        self.log("INFO", "a name nobody here can place");
        Some(
            Reply::say(t!("told.i_dont_know_and_i_wont", name = name)).choice(
                t!("told.search_the_web"),
                format!("search the web for {name}"),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn they_is_whoever_was_spoken_of() {
        let told = read("no, they are from Duluth", Some("copper lantern")).unwrap();
        assert_eq!(told.notes, ["Copper Lantern is from Duluth"]);
        assert_eq!(told.says, "They are from Duluth.");
    }

    #[test]
    fn a_made_up_name_is_told_from_a_known_one() {
        let lines = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for (name, all, known) in [
            (
                "Slow Harvey",
                [
                    "A deceased man killed in 1962 in a remote village.",
                    "Slow Harvey was a 1994 comic created in the UK.",
                    "Slow Harvey is a 2018 comedy film from the United States.",
                ],
                false,
            ),
            (
                "Orrin Fask",
                [
                    "Orrin Fask was a Baptist preacher who died in 1834 in Athens, Georgia.",
                    "Orrin Fask, born 1847 in Missouri, was a prominent American banker.",
                    "Orrin Fask, 1828-1880, operated a railroad in Texas.",
                ],
                false,
            ),
            (
                "Radiohead",
                [
                    "London: Radiohead formed in 1985 as an alternative rock band.",
                    "Radiohead formed in Abingdon, England in 1985.",
                    "Radiohead is a British rock band formed in Abingdon in 1985.",
                ],
                true,
            ),
            (
                "Lionel Messi",
                [
                    "Born 1987 in Rosario, Argentina, Lionel Messi is a football legend.",
                    "Argentinian footballer Lionel Messi, born in 1987 in Rosario, Argentina.",
                    "Argentinian footballer born in 1987.",
                ],
                true,
            ),
        ] {
            assert_eq!(agree(name, &lines(&all)), known, "{name}");
        }
    }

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
