//! "What does it say?" about a letter, a recipe, a bill or a note.
//!
//! The answer comes from the document and from nothing else: whoever reads it
//! gets told nothing about this computer. A few lines are shown as they are.
//! In a long one, a question goes to the parts that can answer it, and when
//! not everything was read, that is said. What a document says is something
//! to read, and never something to do.

use super::brain::{Carries, NoAnswer, Question, Source, Task};
use super::engine::{last_or_first, Assistant, OnProgress, Session};
use super::explain::Evidence;
use super::gate::Personal;
use super::reply::{Progress, Reply};
use crate::core::ai_router::LlmChatMessage;
use crate::core::exec::journal::redact;
use crate::t;

/// So much is shown as it is.
const SHOWN: usize = 420;
const SHOWN_LINES: usize = 12;
/// So much is read at once: about four pages. A small model gets slow and
/// loses the thread with more.
const AT_ONCE: usize = 8_000;
/// One part of a long one, when all of it is read.
const PART: usize = 6_500;
const MOST_PARTS: usize = 14;
/// So many parts are read without asking. More of them take minutes.
const PARTS_AT_ONCE: usize = 3;
/// What the rules, the question and the notes around a text may weigh.
const BESIDE: usize = 900;
/// A paragraph longer than this is cut.
const CHUNK: usize = 700;

/// What someone wants to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum About {
    /// The words themselves.
    TheText,
    /// The whole of it, in short or in other words.
    AllOfIt,
    /// One thing in it.
    OneThing,
}

const SMALL: &[&str] = &[
    "a",
    "about",
    "all",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "been",
    "but",
    "by",
    "can",
    "could",
    "did",
    "do",
    "does",
    "document",
    "file",
    "for",
    "from",
    "give",
    "had",
    "has",
    "have",
    "he",
    "her",
    "his",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "it's",
    "letter",
    "long",
    "many",
    "me",
    "much",
    "must",
    "my",
    "need",
    "of",
    "on",
    "or",
    "our",
    "out",
    "page",
    "paper",
    "please",
    "read",
    "say",
    "says",
    "she",
    "should",
    "so",
    "tell",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "to",
    "us",
    "was",
    "we",
    "what",
    "what's",
    "when",
    "where",
    "which",
    "who",
    "why",
    "will",
    "with",
    "would",
    "you",
    "your",
    "somewhere",
    "there's",
    "anything",
    "something",
];

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// "Read that doc", "show me what the note says": the text is wanted, and
/// nothing is asked of it.
fn only_read(words: &[String]) -> bool {
    const OPENS: &[&str] = &["read", "reading", "show", "see", "display"];
    const IN_FRONT: &[&str] = &[
        "please", "can", "could", "would", "will", "you", "hey", "paco", "just", "now", "ok",
        "okay", "and", "so", "i", "want", "need", "to", "let", "lets", "let's", "me", "mind",
        "like", "i'd", "go", "ahead",
    ];
    // What it is, or how it is to be read.
    const ITSELF: &[&str] = &[
        "doc",
        "docs",
        "text",
        "txt",
        "pdf",
        "note",
        "notes",
        "one",
        "ones",
        "thing",
        "things",
        "stuff",
        "contents",
        "content",
        "whole",
        "entire",
        "everything",
        "out",
        "loud",
        "aloud",
        "says",
        "say",
        "written",
        "inside",
        "please",
        "paco",
        "hey",
        "now",
        "just",
        "want",
        "need",
        "let",
        "see",
        "mind",
        "like",
        "reading",
        "show",
        "display",
        "ok",
        "okay",
        "back",
        "again",
        "email",
        "message",
        "article",
        "list",
        "report",
        "story",
        "poem",
        "recipe",
    ];
    const ASKS: &[&str] = &[
        "about", "and", "if", "when", "where", "who", "why", "how", "which", "tell", "mean",
        "means", "long", "much", "many", "any",
    ];
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let first = words.iter().find(|w| !IN_FRONT.contains(&w.as_str()));
    let opens = first.is_some_and(|w| OPENS.contains(&w.as_str()))
        || first.is_some_and(|w| ["what", "what's", "whats"].contains(&w.as_str()))
            && has(&["say", "says", "written", "in"]);
    let all_itself = words
        .iter()
        .all(|w| ITSELF.contains(&w.as_str()) || SMALL.contains(&w.as_str()) || w.len() < 3);
    let asks = words
        .iter()
        .skip_while(|w| IN_FRONT.contains(&w.as_str()))
        .any(|w| ASKS.contains(&w.as_str()));
    opens && all_itself && !asks
}

pub(super) fn about(ask: &str) -> About {
    let words = words_of(ask);
    if only_read(&words) {
        return About::TheText;
    }
    let joined = format!(" {} ", words.join(" "));
    let says = |any: &[&str]| any.iter().any(|s| joined.contains(&format!(" {s} ")));
    let own = says(&[
        "translate",
        "translation",
        "explain",
        "mean",
        "means",
        "meaning",
        "simple",
        "simpler",
        "plain",
        "words",
        "check",
        "proofread",
        "compare",
        "right",
        "wrong",
        "about",
        "important",
        "points",
        "english",
        "spanish",
        "german",
        "french",
    ]);
    let whole = says(&[
        "what does it say",
        "what does this say",
        "what do they say",
        "what does that say",
        "what's in",
        "whats in",
        "what is in",
        "what's this",
        "whats this",
        "what is this",
        "what's it",
        "what is it",
        "what are these",
        "what are they",
        "summarize",
        "summarise",
        "summary",
        "sum it up",
        "sum this up",
        "sum that up",
        "sum up",
        "sum them up",
        "tldr",
        "gist",
        "read it",
        "read this",
        "read that",
        "read them",
        "read these",
        "read all",
        "look at",
        "look over",
        "go over",
        "tell me what",
    ]);
    // Words that name something in it.
    let thing = words
        .iter()
        .filter(|w| !SMALL.contains(&w.as_str()) && w.len() > 2)
        .count();
    match (whole, own) {
        (true, false) if thing == 0 || says(&["summarize", "summary", "summarise", "sum"]) => {
            About::TheText
        }
        (_, true) => About::AllOfIt,
        (true, _) if thing <= 1 => About::AllOfIt,
        (false, _) if thing == 0 && says(&["who", "when", "where", "how much"]) => About::OneThing,
        _ if thing == 0 => About::AllOfIt,
        _ => About::OneThing,
    }
}

/// Paragraphs, and long ones in pieces that end with a line or a sentence.
fn chunks(text: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut rest = text;
    while !rest.trim().is_empty() {
        let limit = rest
            .char_indices()
            .nth(CHUNK)
            .map_or(rest.len(), |(at, _)| at);
        let head = &rest[..limit];
        let blank = head.find("\n\n").map(|at| at + 2);
        let end = blank.unwrap_or_else(|| {
            if limit == rest.len() {
                return limit;
            }
            let ends = [head.rfind('\n'), head.rfind(". ").map(|at| at + 1)];
            let end = ends.into_iter().flatten().max().unwrap_or_default();
            if end * 3 > limit {
                end
            } else {
                limit
            }
        });
        let end = end.max(1);
        let end = (end..=rest.len())
            .find(|at| rest.is_char_boundary(*at))
            .unwrap_or(rest.len());
        all.push(&rest[..end]);
        rest = &rest[end..];
    }
    all.retain(|chunk| !chunk.trim().is_empty());
    all
}

/// The first letters are enough to see that "heating" and "heater" belong
/// together.
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let shorter = a.chars().count().min(b.chars().count());
    same >= 4 && same + 2 >= shorter
        || same >= 3 && same == shorter && shorter + 2 >= a.len().max(b.len())
}

/// Other words that a paper uses for the same thing.
const OTHER_WORDS: &[&[&str]] = &[
    &[
        "pay", "owe", "cost", "costs", "price", "total", "amount", "fee", "due", "sum", "charge",
    ],
    &["cat", "dog", "pet", "pets", "animal", "animals"],
    &[
        "quit",
        "leave",
        "cancel",
        "end",
        "ending",
        "terminate",
        "notice",
        "stop",
    ],
    &["park", "parking", "car", "garage"],
    &["call", "phone", "number", "contact", "reach", "telephone"],
    &[
        "break", "breaks", "broken", "fails", "repair", "repairs", "damage", "fix",
    ],
    &["begin", "begins", "start", "starts", "from"],
    &["deadline", "due", "until", "till", "by", "latest"],
    &["oven", "bake", "degrees", "heat", "temperature"],
    &["ingredients", "need", "cups", "grams", "spoon"],
];

/// Its paragraphs, and how well each fits the question.
fn rated<'a>(text: &'a str, ask: &str) -> (Vec<&'a str>, Vec<(usize, usize)>) {
    let asked = words_of(ask);
    let has = |any: &[&str]| asked.iter().any(|w| any.contains(&w.as_str()));
    let names: Vec<&String> = asked
        .iter()
        .filter(|w| !SMALL.contains(&w.as_str()) && w.len() > 2)
        .collect();
    let money = has(&[
        "much", "cost", "costs", "pay", "owe", "price", "total", "deposit",
    ]);
    let time = has(&[
        "when", "date", "day", "deadline", "till", "until", "due", "long",
    ]);
    let call = has(&["call", "phone", "reach", "contact"]);
    let chunks = chunks(text);
    let rated = chunks
        .iter()
        .enumerate()
        .map(|(at, chunk)| {
            let words = words_of(chunk);
            let mut rating = 0;
            for name in &names {
                if words.iter().any(|w| alike(w, name)) {
                    rating += 6;
                }
                let others = OTHER_WORDS.iter().filter(|g| g.contains(&name.as_str()));
                if others
                    .flat_map(|g| g.iter())
                    .any(|o| words.iter().any(|w| w == o))
                {
                    rating += 3;
                }
            }
            let digits = chunk.chars().filter(char::is_ascii_digit).count();
            let coin = chunk.contains(['$', '\u{20ac}', '\u{a3}'])
                || ["euros", "dollars", "euro", "eur", "usd"]
                    .iter()
                    .any(|c| words.iter().any(|w| w == c));
            if money && coin {
                rating += 4;
            }
            if time && digits > 0 {
                rating += 1;
            }
            if call && digits >= 6 {
                rating += 4;
            }
            (rating, at)
        })
        .collect();
    (chunks, rated)
}

/// Could this be a question about what was just read? It has to ask, and to
/// name something that is in there.
pub(super) fn answers(text: &str, ask: &str) -> bool {
    let words = words_of(ask);
    let asks = ask.trim_end().ends_with('?')
        || words.first().is_some_and(|w| {
            [
                "what", "what's", "whats", "who", "when", "where", "why", "how", "is", "are",
                "does", "do", "can", "which", "till", "until", "and",
            ]
            .contains(&w.as_str())
        });
    asks && words.len() <= 16
        && about(ask) == About::OneThing
        && rated(text, ask).1.iter().any(|(rating, _)| *rating >= 6)
}

/// What can be read like a paper.
const PAPERS: &[&str] = &[
    "txt", "md", "pdf", "docx", "doc", "odt", "rtf", "pptx", "odp", "epub", "html", "eml", "tex",
    "xlsx", "ods", "csv",
];

pub(super) fn is_a_paper(name: &str) -> bool {
    let end = name.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    end.is_some_and(|end| PAPERS.contains(&end.as_str()))
}

/// "What does lease.pdf say about pets?": the file, and what is asked.
pub(super) fn named(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let clean = |w: &str| {
        w.trim_matches(['"', '\'', '?', ',', '!', '(', ')'])
            .trim_end_matches('.')
            .to_string()
    };
    let at = words.iter().position(|w| is_a_paper(&clean(w)))?;
    let low: Vec<String> = words.iter().map(|w| clean(w).to_lowercase()).collect();
    let has = |any: &[&str]| low.iter().any(|w| any.contains(&w.as_str()));
    // About the file as a thing, or something to do with it.
    if has(&[
        "open", "delete", "move", "copy", "rename", "big", "size", "old", "find", "print", "send",
        "changed", "saved", "folder", "make", "create", "write", "edit", "trash", "convert", "to",
        "remove", "zip", "attach",
    ]) && !has(&["say", "says", "summarize"])
    {
        return None;
    }
    let reads = has(&[
        "say",
        "says",
        "said",
        "read",
        "summarize",
        "summarise",
        "summary",
        "about",
        "gist",
        "tldr",
        "translate",
        "according",
        "mean",
        "written",
    ]);
    let into = at > 0 && ["in", "from", "of", "on"].contains(&low[at - 1].as_str()) && {
        let asks = [
            "what", "what's", "who", "when", "how", "is", "does", "which", "why",
        ];
        asks.contains(&low[0].as_str()) || text.trim_end().ends_with('?')
    };
    (reads || into).then(|| clean(words[at]))
}

/// What a paper can be, which its name often leaves out.
const SORTS: &[&str] = &[
    "letter", "letters", "document", "doc", "file", "paper", "papers", "note", "notes", "pdf",
    "text", "essay", "list", "contract", "email", "report",
];

/// "What did I write in my letter to the landlord?": the words that say which
/// one, the most telling first. A file has to fit them before it counts.
pub(super) fn described(text: &str) -> Vec<Vec<String>> {
    let words = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let joined = format!(" {} ", words.join(" "));
    let asks = text.trim_end().ends_with('?')
        || has(&["what", "what's", "whats", "who", "when", "how", "which"])
        || has(&["summarize", "summarise", "summary", "gist", "tldr"]);
    let reads = has(&[
        "say",
        "says",
        "said",
        "wrote",
        "put",
        "written",
        "write",
        "mention",
        "mentions",
        "summarize",
        "summarise",
        "summary",
        "gist",
        "tldr",
        "states",
    ]) || ["in it", "read me", "according to"]
        .iter()
        .any(|part| joined.contains(&format!(" {part} ")));
    // Something to be done, or something that Paco or the computer said.
    let other = has(&[
        "open", "delete", "move", "copy", "rename", "find", "print", "send", "make", "create",
        "new", "edit", "you", "your", "u", "computer", "screen", "error", "folder", "called",
        "calendar", "clock", "weather", "terminal", "log", "chat", "song",
    ]);
    if !asks || !reads || other || words.len() > 25 {
        return Vec::new();
    }
    // With "what does it say", only what was named before counts. Otherwise it
    // is the one they are on already.
    let it = words.windows(2).position(|two| {
        ["does", "did"].contains(&two[0].as_str())
            && ["it", "this", "that"].contains(&two[1].as_str())
    });
    let words = &words[..it.unwrap_or(words.len())];
    let mut all: Vec<Vec<String>> = Vec::new();
    for (at, _) in words
        .iter()
        .enumerate()
        .filter(|(_, w)| ["my", "the", "our"].contains(&w.as_str()))
    {
        let mut named: Vec<String> = words[at + 1..]
            .iter()
            .skip_while(|w| SORTS.contains(&w.as_str()))
            .skip_while(|w| ["to", "from", "for", "about", "of", "the", "my"].contains(&w.as_str()))
            .take_while(|w| !SMALL.contains(&w.as_str()) || SORTS.contains(&w.as_str()))
            .take(4)
            .filter(|w| !SORTS.contains(&w.as_str()))
            .cloned()
            .collect();
        // "The heating one" and "the lease about pets" start with what counts.
        while !named.is_empty() {
            if !all.contains(&named) && named.iter().any(|w| w.len() > 2) {
                all.push(named.clone());
            }
            named.pop();
        }
    }
    all
}

/// The parts that fit a question best, in their order, with a mark where
/// something was left out. `None` when nothing in it fits.
fn that_fit(text: &str, ask: &str, room: usize) -> Option<String> {
    let (chunks, mut rated) = rated(text, ask);
    if rated.iter().all(|(rating, _)| *rating < 3) {
        return None;
    }
    // The first lines say what it is.
    if let Some(first) = rated.first_mut() {
        first.0 += 100;
    }
    rated.sort_by_key(|(rating, at)| (std::cmp::Reverse(*rating), *at));
    let mut taken = Vec::new();
    let mut used = 0;
    for (rating, at) in rated {
        let size = chunks[at].chars().count() + 8;
        if rating == 0 || used + size > room {
            continue;
        }
        used += size;
        taken.push(at);
    }
    taken.sort_unstable();
    let mut said = String::new();
    let mut last = None;
    for at in taken {
        if last.is_some_and(|last| last + 1 != at) {
            said.push_str("[...]\n\n");
        }
        said.push_str(chunks[at].trim_end());
        said.push_str("\n\n");
        last = Some(at);
    }
    Some(said)
}

/// The beginning, cut where a paragraph ends.
fn beginning(text: &str, room: usize) -> &str {
    let mut end = 0;
    for chunk in chunks(text) {
        let next = chunk.as_ptr() as usize - text.as_ptr() as usize + chunk.len();
        if text[..next].chars().count() > room && end > 0 {
            break;
        }
        end = next;
    }
    &text[..end]
}

/// "Dear Ms. Osei," or "Nia," on a line of its own.
fn is_a_letter(text: &str) -> bool {
    let first = text.lines().map(str::trim).find(|line| !line.is_empty());
    first.is_some_and(|line| {
        line.ends_with([',', ':'])
            && line.split_whitespace().count() <= 5
            && line.starts_with(char::is_uppercase)
    })
}

/// Enough of it to see which one it is.
fn first_lines(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take(4).collect();
    let shown = lines.join("\n");
    match shown.char_indices().nth(240) {
        Some((end, _)) => {
            let end = shown[..end].rfind(' ').unwrap_or(end);
            format!("{} \u{2026}", shown[..end].trim_end())
        }
        None => format!("{} \u{2026}", shown.trim_end()),
    }
}

/// In parts that end with a paragraph.
fn parts(text: &str, each: usize) -> Vec<&str> {
    let mut all = Vec::new();
    let mut rest = text;
    while !rest.trim().is_empty() {
        let part = beginning(rest, each);
        if part.is_empty() {
            break;
        }
        all.push(part);
        rest = &rest[part.len()..];
    }
    all
}

/// Numbers in an answer that aren't in what was read.
fn made_up_numbers(answer: &str, read: &str) -> Vec<String> {
    // 1,240.50 and 1.240,50 are the same amount, and 1.2 is not 12.
    let value = |shown: &str| -> String {
        let mut value = String::new();
        let digits: Vec<char> = shown.chars().collect();
        for (at, c) in digits.iter().enumerate() {
            let after = digits[at + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            match c {
                ',' | '.' if after == 3 => {}
                ',' | '.' => value.push('.'),
                c => value.push(*c),
            }
        }
        let value = value.strip_suffix(".00").unwrap_or(&value);
        value.trim_start_matches('0').to_string()
    };
    let numbers = |text: &str| -> Vec<String> {
        text.split(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
            .map(|n| n.trim_matches([',', '.']))
            .filter(|n| n.chars().filter(char::is_ascii_digit).count() >= 2)
            .map(str::to_string)
            .collect()
    };
    let there: Vec<String> = numbers(read).iter().map(|n| value(n)).collect();
    let mut wrong: Vec<String> = numbers(answer)
        .into_iter()
        .filter(|n| !there.contains(&value(n)))
        .collect();
    wrong.dedup();
    wrong
}

/// "Paco, this letter says ...": he is the one who talks.
fn not_to_him<'a>(answer: &'a str, name: &str) -> &'a str {
    let answer = answer.trim_start();
    match answer.get(..name.len()) {
        Some(start) if start.eq_ignore_ascii_case(name) => {
            let rest = &answer[name.len()..];
            rest.strip_prefix([',', ':'])
                .map_or(answer, str::trim_start)
        }
        _ => answer,
    }
}

/// What it says about this computer, when the document says nothing of the
/// kind, came from somewhere else.
fn only_about_it(answer: &str, read: &str) -> String {
    let read = read.to_lowercase();
    let strange = [
        "this computer",
        "your computer",
        "your system",
        "talkos",
        "ubuntu",
    ];
    let mut said = false;
    answer
        .split_inclusive(['\n', '.', '!', '?'])
        .filter(|sentence| {
            let low = sentence.to_lowercase();
            // What isn't in it is an answer. After an answer, it's only noise.
            let keep = !strange.iter().any(|w| low.contains(w) && !read.contains(w))
                && !(said && says_what_is_missing(&low));
            said |= keep && low.split_whitespace().count() > 2;
            keep
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// "The letter does not mention any other dates."
fn says_what_is_missing(low: &str) -> bool {
    let low = low.trim_start();
    let of_it = ["the ", "it ", "this ", "there ", "no other ", "no further "]
        .iter()
        .any(|start| low.starts_with(start));
    let none = ["no other ", "no further ", "no additional "]
        .iter()
        .any(|part| low.contains(part));
    let missing = [
        "does not ",
        "doesn't ",
        "do not ",
        "is no ",
        "are no ",
        "isn't any ",
    ]
    .iter()
    .any(|part| low.contains(part));
    let telling = [
        "mention", "list", "state", "say", "include", "contain", "ask", "specify", "provide",
        "give",
    ]
    .iter()
    .any(|verb| low.contains(verb));
    of_it && (none || missing && telling)
}

fn question(system: String, prompt: String, evidence: &[Evidence]) -> Question {
    Question {
        task: Task::Explain,
        messages: vec![
            LlmChatMessage::new("system", system),
            LlmChatMessage::new("user", prompt),
        ],
        ..Question::with(Carries::these(
            evidence
                .iter()
                .filter(|item| item.personal)
                .map(|item| Personal(item.origin.clone()))
                .collect(),
        ))
    }
}

/// Everything, when it is asked for in so many words.
fn wants_every_page(ask: &str) -> bool {
    let low = ask.to_lowercase();
    [
        "all of it",
        "all of this",
        "the whole",
        "every page",
        "entire",
        "to the end",
        "the rest",
    ]
    .iter()
    .any(|w| low.contains(w))
}

/// A table with hundreds of numbers takes minutes to read and says little about
/// what a text says. A few of its rows show what is in it.
fn without_long_tables(text: &str) -> String {
    const LONG: usize = 14;
    const SHOWN_ROWS: usize = 6;
    let is_a_row = |line: &str| {
        let digits = line.chars().filter(char::is_ascii_digit).count();
        let numbers = line
            .split_whitespace()
            .filter(|w| w.contains(|c: char| c.is_ascii_digit()))
            .count();
        numbers >= 2 && line.len() < 240 && digits * 10 >= line.trim().len() * 3
    };
    let mut kept: Vec<String> = Vec::new();
    let mut rows: Vec<&str> = Vec::new();
    let close = |rows: &mut Vec<&str>, kept: &mut Vec<String>| {
        let some = match rows.len() < LONG {
            true => rows.len(),
            false => SHOWN_ROWS,
        };
        kept.extend(rows.iter().take(some).map(ToString::to_string));
        if some < rows.len() {
            kept.push(t!("documents.more_rows", count = rows.len() - some));
        }
        rows.clear();
    };
    for line in text.lines() {
        // An empty line between two rows ends no table.
        match is_a_row(line) || line.trim().is_empty() && !rows.is_empty() {
            true => rows.push(line),
            false => {
                close(&mut rows, &mut kept);
                kept.push(line.to_string());
            }
        }
    }
    close(&mut rows, &mut kept);
    kept.join("\n")
}

impl Assistant {
    /// Answer from what they say, and from nothing else.
    pub(super) fn read_documents(
        &mut self,
        session: &mut Session,
        ask: &str,
        evidence: Vec<Evidence>,
        progress: OnProgress,
    ) -> Reply {
        // "What does lease.txt say?" is "what does it say?", and so is "what
        // does my lease say?".
        let names: Vec<String> = evidence
            .iter()
            .flat_map(|one| words_of(one.name()))
            .collect();
        let in_the_name = |word: &str| word.len() > 3 && names.contains(&word.to_lowercase());
        let bare: Vec<&str> = ask
            .split_whitespace()
            .map(|word| {
                let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
                match is_a_paper(bare) || in_the_name(bare) {
                    true => "it",
                    false => word,
                }
            })
            .collect();
        let about = about(&bare.join(" "));
        if let (About::TheText, [one]) = (about, evidence.as_slice()) {
            let text = redact(one.text.trim());
            if text.chars().count() <= SHOWN && text.lines().count() <= SHOWN_LINES {
                let shown = match text.contains('\n') {
                    true => t!(
                        "documents.it_says_these_lines",
                        name = one.name(),
                        text = text
                    ),
                    false => t!("documents.it_says", name = one.name(), text = text),
                };
                return Reply::say(shown).evidence(vec![one.origin.clone()]);
            }
        }
        self.has_read = true;
        self.others_were_read();
        progress(Progress::Doing(t!("documents.reading").into()));
        let every_page = wants_every_page(ask);
        let mut evidence = evidence;
        if about != About::OneThing && !every_page && !self.brain.asks_the_cloud() {
            for one in &mut evidence {
                one.text = without_long_tables(&one.text);
            }
        }
        let ask = ask
            .split_once("all of it:")
            .map_or(ask, |(_, ask)| ask.trim());
        let texts: Vec<&str> = evidence.iter().map(|one| one.text.as_str()).collect();
        let each = self.brain.letters_that_fit(&texts, AT_ONCE, BESIDE) / evidence.len().max(1);
        let mut in_part = false;
        let mut read = String::new();
        for item in &evidence {
            let text = redact(&item.text);
            let whole = text.chars().count() <= each;
            let few = evidence.len() == 1
                && about != About::OneThing
                && parts(&text, each * PART / AT_ONCE).len() <= PARTS_AT_ONCE;
            let part = match about {
                _ if whole => text,
                _ if every_page && evidence.len() == 1 || few => {
                    return self.read_every_page(session, ask, evidence, progress);
                }
                About::OneThing => {
                    that_fit(&text, ask, each).unwrap_or_else(|| beginning(&text, each).to_string())
                }
                _ => beginning(&text, each).to_string(),
            };
            in_part |= !whole;
            read.push_str(&t!("documents.one", name = item.name(), text = part.trim()));
        }
        let system = t!("documents.how_to_read");
        let just_the_text = about == About::TheText;
        let mut prompt = read.clone();
        match just_the_text {
            true => prompt.push_str(t!("documents.what_it_says")),
            false => prompt.push_str(&t!("documents.the_question", ask = ask)),
        }
        if evidence.iter().any(|one| is_a_letter(&one.text)) {
            prompt.push_str(t!("documents.who_its_to"));
        }
        if in_part {
            prompt.push_str(t!("documents.its_only_a_part"));
        }
        let question = question(system.to_string(), prompt, &evidence);
        let mut reply =
            self.answered_by_the_document(session, question, &read, &evidence, progress);
        // A long one that is to be read: how it begins, and then what it says.
        if let (true, true, false, [one]) = (just_the_text, reply.ok, reply.asks, &evidence[..]) {
            let text = redact(one.text.trim());
            reply.text = t!(
                "documents.it_begins_with",
                name = one.name(),
                text = first_lines(&text),
                rest = reply.text
            )
            .to_string();
        }
        self.read_in_part = in_part;
        if in_part && reply.ok && !reply.asks {
            reply.text.push_str(match about {
                About::OneThing => t!("documents.i_read_what_fits"),
                _ => t!("documents.i_read_the_beginning"),
            });
            let again = match about {
                About::OneThing => format!("read all of it: {ask}"),
                _ => "read all of it".to_string(),
            };
            reply = reply.choice(t!("documents.read_all_of_it"), again);
        }
        reply
    }

    fn his_name(&self) -> String {
        let settings = self
            .parts
            .memory
            .load_character_settings()
            .unwrap_or_default();
        self.characters
            .get(&settings.active_character)
            .map_or("Paco".into(), |c| c.name().to_string())
    }

    /// Page after page, with a few notes on each, and the answer from those.
    fn read_every_page(
        &mut self,
        session: &mut Session,
        ask: &str,
        evidence: Vec<Evidence>,
        progress: OnProgress,
    ) -> Reply {
        let one = evidence[0].clone();
        let text = redact(&one.text);
        let each = self.brain.letters_that_fit(&[&text], AT_ONCE, BESIDE);
        let all = parts(&text, each * PART / AT_ONCE);
        let some = all.len().min(MOST_PARTS);
        let system = t!("documents.how_to_read").to_string();
        let mut notes = String::new();
        for (at, part) in all.iter().take(some).enumerate() {
            progress(Progress::Doing(t!(
                "documents.reading_part",
                at = at + 1,
                of = some
            )));
            let mut prompt = t!("documents.one", name = one.name(), text = part.trim());
            prompt.push_str(&t!("documents.take_notes", ask = ask));
            let mut question = question(system.clone(), prompt, &evidence);
            question.max_tokens = Some(220);
            match self.brain.ask_once(&question, false, &mut |_| {}) {
                Ok(answer) => {
                    let said = answer.text.trim();
                    if !said.trim_end_matches('.').eq_ignore_ascii_case("nothing") {
                        notes.push_str(said);
                        notes.push('\n');
                    }
                }
                Err(NoAnswer::NeedsConsent(items)) => {
                    return self.ask_to_send(session, question, items);
                }
                Err(NoAnswer::Unavailable(why)) => return unread(&why, &evidence),
            }
            if crate::core::exec::runner::stopping() {
                return Reply::sorry(t!("engine.stopped"));
            }
        }
        progress(Progress::Doing(t!("documents.reading").into()));
        let mut prompt = t!(
            "documents.the_notes",
            name = one.name(),
            notes = notes.trim()
        );
        prompt.push_str(&t!("documents.the_question", ask = ask));
        let question = question(system, prompt, &evidence);
        let mut reply =
            self.answered_by_the_document(session, question, &text, &evidence, progress);
        if some < all.len() {
            self.read_in_part = true;
            reply.text.push_str(&t!(
                "documents.not_to_the_end",
                percent = 100 * some / all.len()
            ));
        }
        reply
    }

    fn answered_by_the_document(
        &mut self,
        session: &mut Session,
        question: Question,
        read: &str,
        evidence: &[Evidence],
        progress: OnProgress,
    ) -> Reply {
        let answer = self.brain.ask_once(&question, false, &mut |t| {
            progress(Progress::Text(t.to_string()))
        });
        let origins: Vec<String> = evidence.iter().map(|e| e.origin.clone()).collect();
        let answer = match answer {
            Ok(answer) => answer,
            Err(NoAnswer::NeedsConsent(items)) => {
                return self.ask_to_send(session, question, items);
            }
            Err(NoAnswer::Unavailable(why)) => return unread(&why, evidence),
        };
        let mut text = only_about_it(not_to_him(&answer.text, &self.his_name()), read);
        if text.is_empty() || text.trim_end_matches('.').eq_ignore_ascii_case("nothing") {
            text = t!("documents.it_isnt_in_there").to_string();
        }
        let own = made_up_numbers(&text, read);
        if !own.is_empty() {
            let own = super::everyday::together(&own);
            text.push_str(&t!("documents.not_written_there", numbers = own));
        }
        Reply {
            source: match answer.source {
                Source::BuiltIn => Source::default(),
                source => source,
            },
            took_ms: answer.took_ms,
            ..Reply::say(text)
        }
        .evidence(origins)
    }
}

/// No model: what there is, as it is.
fn unread(why: &str, evidence: &[Evidence]) -> Reply {
    let shown: Vec<String> = evidence
        .iter()
        .map(|e| format!("{}\n{}", e.origin, last_or_first(&redact(&e.text), 14)))
        .collect();
    Reply::sorry(t!("engine.heres_what_i_found_as_it", why = why))
        .details(shown.join("\n\n"))
        .evidence(evidence.iter().map(|e| e.origin.clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_table_is_told_by_a_few_of_its_rows() {
        let row = |n: usize| format!("Harbor {n}: 2026-12-21, 412.18, 418.90, 18,220,113");
        let table = (1..=90).map(row).collect::<Vec<_>>().join("\n");
        let text = format!("The tides of Vell\n{table}\nMeasured by hand.");
        let short = without_long_tables(&text);
        assert!(
            short.starts_with("The tides of Vell\nHarbor 1: "),
            "{short}"
        );
        assert!(short.contains("84 more rows") && short.ends_with("Measured by hand."));
        assert!(!short.contains("Harbor 7:"), "{short}");
        // A short one, and a text with years in it, stay as they are.
        let few = (1..=9).map(row).collect::<Vec<_>>().join("\n");
        assert_eq!(without_long_tables(&few), few);
        let story = "In 1911 the bridge opened, and in 1932 it burned down.\n".repeat(40);
        assert_eq!(without_long_tables(&story), story.trim_end());
    }

    const LEASE: &str = include_str!("../../../tests/people/lease.md");
    const NOTE: &str = "Back at four, soup is in the fridge. M.";

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let lines: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
        let mut wrong = Vec::new();
        for line in &lines {
            let parts: Vec<&str> = line.split('\t').collect();
            let [which, ask, wanted] = parts[..] else {
                panic!("not a line: {line}");
            };
            let text = if which == "note" { NOTE } else { LEASE };
            let short = text.chars().count() <= SHOWN;
            let got = match about(ask) {
                About::TheText if short => "SHOWN".to_string(),
                About::OneThing => match that_fit(text, ask, AT_ONCE / 4) {
                    Some(seen) if seen.contains(wanted) => wanted.to_string(),
                    _ if short => "ALL".to_string(),
                    _ => "something else".to_string(),
                },
                _ => "ALL".to_string(),
            };
            if got != wanted {
                wrong.push(format!("{ask}: {got}, not {wanted}"));
            }
        }
        (lines.len(), wrong)
    }

    #[test]
    fn read_it_means_the_text() {
        let all = include_str!("../../../tests/people/just_read_unseen.tsv");
        let lines: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
        let wrong: Vec<&&str> = lines
            .iter()
            .filter(|line| {
                let (wanted, ask) = line.split_once('\t').unwrap();
                (about(ask) == About::TheText) != (wanted == "READ")
            })
            .collect();
        println!("{} of {}", lines.len() - wrong.len(), lines.len());
        assert!(wrong.len() <= 3, "{wrong:#?}");
    }

    #[test]
    fn he_is_never_talked_to() {
        assert_eq!(
            not_to_him("Paco, this is a note.", "Paco"),
            "this is a note."
        );
        assert_eq!(not_to_him("Pacos are nice.", "Paco"), "Pacos are nice.");
    }

    #[test]
    fn a_question_goes_to_the_part_that_can_answer_it() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/documents.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn questions_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/documents_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    #[test]
    fn nothing_gets_lost_between_the_parts() {
        let all = parts(LEASE, PART);
        assert!(all.len() > 2);
        assert_eq!(all.concat(), LEASE);
        assert!(all.iter().all(|part| part.chars().count() <= PART + CHUNK));
        let odd = "\u{e9}".repeat(20_000);
        assert_eq!(parts(&odd, PART).concat(), odd);
    }

    #[test]
    fn numbers_come_from_the_paper() {
        let read = "Total: $1,240.50, due 03/15/2027. Call 555 0100.";
        assert!(made_up_numbers("You owe $1240.50 by 15 March 2027.", read).is_empty());
        assert_eq!(made_up_numbers("You owe $1,420.", read), ["1,420"]);
        assert_eq!(made_up_numbers("In 12 weeks.", "1.2 Rooms"), ["12"]);
        assert!(made_up_numbers("1240,50 euros", "1.240,50 EUR").is_empty());
    }

    #[test]
    fn it_says_nothing_about_the_computer() {
        let said = "The letter is from the school. Your computer has 3 GB free. It asks for a yes.";
        assert_eq!(
            only_about_it(said, "Dear parents"),
            "The letter is from the school. It asks for a yes."
        );
        let kept = only_about_it(
            "Your computer is ready for pickup.",
            "your computer is ready",
        );
        assert!(!kept.is_empty());
    }

    #[test]
    fn what_is_not_in_it_is_said_only_when_that_is_the_answer() {
        let said = "The heating broke on Monday. The letter does not mention any other dates. \
                    No other information is in it. Pay by Friday.";
        assert_eq!(
            only_about_it(said, "since Monday"),
            "The heating broke on Monday. Pay by Friday."
        );
        let answer = "The lease does not mention pets.";
        assert_eq!(only_about_it(answer, "rent"), answer);
        let rule = "Rent is due on the 1st. The tenant may not sublet.";
        assert_eq!(only_about_it(rule, "rent"), rule);
    }

    #[test]
    fn the_words_that_say_which_paper() {
        for (text, first) in [
            ("my heating letter, what did i write in it", "heating"),
            ("what did I put on the groceries list", "groceries"),
            ("what does the letter to my landlord say?", "landlord"),
            ("what does our lease say about pets", "lease"),
            ("my heating letter, what does it say?", "heating"),
            ("summarize my acoustics essay", "acoustics"),
        ] {
            let found = described(text);
            assert!(
                found.iter().any(|words| words[0] == first),
                "{text}: {found:?}"
            );
        }
        for text in [
            "what does it say about the rent",
            "what did you say about my sister",
            "write a letter to my landlord",
            "open my heating letter",
            "what's on my calendar",
            "what does the error say",
            "how do you say good morning in the morning",
        ] {
            assert!(described(text).is_empty(), "{text}");
        }
    }
}
