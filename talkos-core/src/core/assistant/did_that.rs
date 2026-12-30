// ============================================================================
// File: talkos-core/src/core/assistant/did_that.rs
// Module: Why Did You Do That (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers "Why did you do that?" and "What did you just do?".
//
//   - Where the answer comes from: it is about something he did, so it comes
//     from what he did: the words he took it from, what came of it, and what
//     made him ask or stop. When nothing on record fits, he says that he
//     doesn't know.
//   - Why this goes first: no word in the question decides anything before
//     that, or "why did you make me sign in to the voice again?" is answered
//     with how a voice works.
//   - How it fits in: `note_the_deed` keeps each answer as a Deed.
//     `understand` reads the question, `which` finds the deed that is meant,
//     and `why_i_did_that` tells about it.
//   - Limits: only English questions are understood. The last KEPT deeds are
//     kept in memory. Older ones come from the list of changes and the chat.
// ============================================================================

use super::brain::Source;
use super::engine::{Assistant, Session};
use super::reply::Reply;
use super::said_at;
use crate::core::text::shorten;
use crate::t;

/// One thing that he did.
#[derive(Debug, Clone, Default)]
pub(super) struct Deed {
    /// Their words, which it came from.
    pub asked: String,
    /// What he said about it.
    pub answered: String,
    pub at: Option<i64>,
    /// Why it went that way, in a sentence. Only when that is certain.
    pub because: Option<String>,
    /// More words that it can be called by.
    pub also: Vec<&'static str>,
    /// What was done, from the list of changes.
    pub about: Option<String>,
    pub undone: bool,
    /// Said by a model.
    pub source: Source,
    pub failed: bool,
}

/// A question about a deed, as far as it says which one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    /// What he is said to have done. Empty for "that" and "it".
    words: Vec<String>,
    /// "Why didn't you ...?"
    pub not: bool,
}

/// Deeds that are kept.
const KEPT: usize = 60;

/// Different words for the same doing.
///
/// The first DOING lists are verbs, and the rest are things. The number behind
/// DOING has to fit when a list is added.
const SAME: &[&[&str]] = &[
    &[
        "delete", "remove", "trash", "erase", "throw", "threw", "bin", "rid", "lose", "lost",
        "wipe", "clear", "kill",
    ],
    &[
        "open", "start", "launch", "show", "shown", "bring", "brought", "pop",
    ],
    &["close", "quit", "shut", "end", "exit"],
    &[
        "change", "set", "make", "made", "turn", "switch", "put", "adjust",
    ],
    &["move", "put", "drag", "sort", "tidy", "place"],
    &["rename", "name", "call"],
    &[
        "say", "said", "tell", "told", "answer", "claim", "think", "write", "wrote",
    ],
    &["ask", "want", "need", "request", "require", "demand"],
    &["pick", "choose", "chose", "take", "took", "play"],
    &[
        "key", "login", "log", "sign", "signed", "account", "password",
    ],
    &["copy", "save", "keep", "kept", "store"],
    &[
        "big",
        "bigger",
        "large",
        "small",
        "smaller",
        "tiny",
        "size",
        "letters",
        "everything",
    ],
    &["picture", "pictures", "photo", "photos", "image", "images"],
    &["file", "files", "document", "documents"],
    &[
        "loud", "louder", "quiet", "quieter", "softer", "volume", "up", "down",
    ],
    &["color", "colors", "dark", "light"],
    &["browser", "firefox", "web", "internet"],
    &["alarm", "wake", "ring", "timer", "remind", "reminder"],
];

/// How many of the lists in SAME hold doing words. They stand first there, and
/// say less than what something was done to.
const DOING: usize = 9;

/// Words that say nothing about which deed is meant.
const SMALL: &[&str] = &[
    "a",
    "again",
    "all",
    "already",
    "always",
    "an",
    "and",
    "at",
    "away",
    "back",
    "by",
    "do",
    "doing",
    "done",
    "even",
    "ever",
    "for",
    "from",
    "get",
    "go",
    "got",
    "have",
    "i",
    "in",
    "into",
    "it",
    "it's",
    "its",
    "just",
    "like",
    "me",
    "my",
    "now",
    "of",
    "off",
    "on",
    "one",
    "out",
    "over",
    "please",
    "so",
    "some",
    "still",
    "suddenly",
    "that",
    "that's",
    "the",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "to",
    "us",
    "way",
    "whole",
    "with",
    "without",
    "you",
    "your",
    "yourself",
    "thing",
    "things",
    "something",
    "anything",
    "stuff",
    "is",
    "was",
    "be",
    "been",
    "being",
    "as",
    "about",
    "earlier",
    "today",
    "yesterday",
    "before",
];

/// Where the question ends and what they think of it begins.
const AND_THEN: &[&str] = &[
    " i already ",
    " i gave ",
    " i was ",
    " i just ",
    " i told ",
    " i said ",
    " i wanted ",
    " i didn't ",
    " i didnt ",
    " i never ",
    " i only ",
    " when i ",
    " but ",
    " even though ",
    " even if ",
    " instead ",
    " because ",
    " after i ",
    " if i ",
    " lol",
];

// ============================================================================
// Internal Helpers: Reading the Question
// ============================================================================

/// Returns `text` in small letters, without punctuation and with one space
/// between words.
fn plain(text: &str) -> String {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let kept: String = low
        .chars()
        .map(|c| match c {
            '.' | ',' | '!' | '?' | ';' | '"' | '(' | ')' | '\n' => ' ',
            c => c,
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads a question about something he did. Returns None if it's about anything
/// else.
///
/// "Why do you need a password?" is about how he works, and "why did it crash?"
/// about a program. So it needs a word for why, him, and something in the past.
pub(super) fn understand(text: &str) -> Option<Asked> {
    // A new sentence is a thought of its own.
    let first = text.split_inclusive(['?', '\n']).next()?;
    let low = plain(first);
    if low.split_whitespace().count() > 40 {
        return None;
    }
    let low = format!(" {low} ");
    const WHY: &[&str] = &[
        " why ",
        " why'd ",
        " how come ",
        " what made ",
        " what makes ",
        " for what reason ",
        " what's the reason ",
        " what was the reason ",
    ];
    let (at, why) = WHY
        .iter()
        .filter_map(|why| low.find(why).map(|at| (at, *why)))
        .min()?;
    // Only a word or two of hello may stand before it.
    const BEFORE: &[&str] = &[
        "hey",
        "hi",
        "paco",
        "so",
        "ok",
        "okay",
        "wait",
        "um",
        "uh",
        "and",
        "but",
        "lol",
        "wtf",
        "dude",
        "no",
        "hm",
        "hmm",
        "man",
        "well",
        "oh",
        "huh",
        "what",
        "tell",
        "me",
        "please",
        "explain",
        "then",
        "bro",
        "ugh",
        "sorry",
        "seriously",
        "yo",
        "hold",
        "on",
    ];
    if !low[..at].split_whitespace().all(|w| BEFORE.contains(&w)) {
        return None;
    }
    let mut rest: Vec<&str> = low[at + why.len()..].split_whitespace().collect();
    let mut past = why == " why'd ";
    let mut not = false;
    let mut he = false;
    // Takes the words in front of the verb away one by one, and learns from
    // them whether it is about him, about the past, or about what he didn't do.
    while let Some(word) = rest.first().copied() {
        match word {
            "did" | "have" | "had" | "were" | "would" | "was" | "didja" => past = true,
            "didn't" | "didnt" | "haven't" | "havent" | "wouldn't" | "weren't" => {
                past = true;
                not = true;
            }
            "not" | "never" if he => not = true,
            "you" | "u" | "ya" | "paco" if !he => he = true,
            "you've" | "you'd" if !he => {
                he = true;
                past = true;
            }
            "the" | "on" | "in" | "earth" | "world" | "hell" | "heck" | "fuck" | "exactly"
            | "tf" | "even" | "just" | "that" | "again" | "suddenly"
                if !he || rest.len() > 1 && !matches!(word, "the" | "that" | "again") => {}
            _ => break,
        }
        rest.remove(0);
    }
    if !he {
        return None;
    }
    let verb = rest.first().copied().unwrap_or_default();
    // "How come you opened that", "what made you ask".
    past |= why == " what made " || verb.ends_with("ed") || is_past(verb);
    // About who he is, or about him as a program that broke.
    const NOT_A_DEED: &[&str] = &[
        "crash", "crashed", "freeze", "froze", "frozen", "hang", "hung", "die", "died", "become",
        "born", "called", "named", "like", "love", "hate", "exist", "live", "come",
    ];
    let whole = rest.join(" ");
    let his_name = whole.contains("your name") || whole.contains("the name paco");
    if !past || his_name || NOT_A_DEED.contains(&verb) {
        return None;
    }
    let mut about = format!(" {whole} ");
    for end in AND_THEN {
        if let Some(at) = about.find(end).filter(|at| *at > 0) {
            about.truncate(at);
        }
    }
    let words = about
        .split_whitespace()
        .map(|w| w.trim_matches(['\'', ':', '*']))
        .filter(|w| !w.is_empty() && !SMALL.contains(w))
        .map(str::to_string)
        .collect();
    Some(Asked { words, not })
}

/// Reads "what did you just do?" and "what have you done to my letter?".
/// Returns what it was done to, with no words if they didn't say, or None if it
/// is another question.
pub(super) fn asks_what_he_did(text: &str) -> Option<Asked> {
    let low = plain(text.split_inclusive(['?', '\n']).next()?);
    let words: Vec<&str> = low.split_whitespace().collect();
    let what = words.iter().position(|w| ["what", "wat"].contains(w))?;
    let rest = &words[what + 1..];
    let he = rest
        .iter()
        .position(|w| ["you", "u", "ya", "paco"].contains(w))?;
    let asks = rest[..he].iter().all(|w| {
        [
            "did", "have", "just", "the", "hell", "heck", "exactly", "on", "earth",
        ]
        .contains(w)
    }) && rest[..he].iter().any(|w| ["did", "have"].contains(w));
    let after: Vec<&str> = rest[he + 1..]
        .iter()
        .copied()
        .skip_while(|w| ["just", "even", "actually"].contains(w))
        .collect();
    let (verb, about) = after.split_first()?;
    // Over a longer time, or in someone's absence, it is another question.
    let long = [
        "while",
        "since",
        "yesterday",
        "today",
        "last",
        "week",
        "gone",
        "away",
        "before",
        "all",
        "day",
        "for",
        "say",
        "mean",
    ];
    if words.len() > 16
        || !asks
        || !["do", "done"].contains(verb)
        || about.iter().any(|w| long.contains(w))
    {
        return None;
    }
    let words = about
        .iter()
        .filter(|w| !SMALL.contains(w) && !["there", "exactly", "to", "with"].contains(w))
        .map(|w| w.to_string())
        .collect();
    Some(Asked { words, not: false })
}

/// Returns whether `verb` is one of the common past forms that don't end in
/// "ed".
fn is_past(verb: &str) -> bool {
    [
        "made", "put", "took", "sent", "said", "told", "went", "gave", "ran", "got", "chose",
        "threw", "lost", "wrote", "kept", "shut", "set", "did", "read", "forgot", "brought",
        "left", "quit",
    ]
    .contains(&verb)
}

/// Returns the word without its ending, so that "moved" and "move" are one. The
/// result is for comparing only and needn't be a real word.
fn stem(word: &str) -> String {
    let mut word = word.trim_end_matches("'s").to_string();
    for (end, least) in [("ing", 5), ("ed", 4), ("es", 5), ("s", 4), ("e", 4)] {
        if word.len() > least && word.ends_with(end) && !word.ends_with("ss") {
            word.truncate(word.len() - end.len());
            break;
        }
    }
    // "dropped", "dropping".
    let two: Vec<char> = word.chars().rev().take(2).collect();
    if two.len() == 2 && two[0] == two[1] && word.len() > 3 {
        word.pop();
    }
    if word.ends_with('e') && word.len() > 3 {
        word.pop();
    }
    word
}

// ============================================================================
// Internal Helpers: Finding the Deed
// ============================================================================

/// Returns the places of all lists in SAME that this word is on. `stemmed` is a
/// word that went through `stem`.
fn kinds(stemmed: &str) -> Vec<usize> {
    SAME.iter()
        .enumerate()
        .filter(|(_, all)| all.iter().any(|word| stem(word) == stemmed))
        .map(|(at, _)| at)
        .collect()
}

/// Returns how well this fits, from 0 to 100, where 0 is not at all. What it was
/// done to counts most, so "why did you delete my music?" isn't about the
/// invoices.
fn fits(asked: &Asked, deed: &Deed) -> u32 {
    let own = |text: &str| -> Vec<String> {
        plain(text)
            .split_whitespace()
            .filter(|w| !SMALL.contains(w))
            .map(stem)
            .collect()
    };
    let mut theirs = own(&deed.asked);
    theirs.extend(own(&deed.answered));
    theirs.extend(own(deed.about.as_deref().unwrap_or_default()));
    theirs.extend(deed.also.iter().map(|w| stem(w)));
    let their_kinds: Vec<usize> = theirs.iter().flat_map(|w| kinds(w)).collect();
    let (mut things, mut found, mut doings, mut done) = (0, 0, 0, 0);
    for word in &asked.words {
        let word = stem(word);
        let kinds = kinds(&word);
        let exactly =
            // A longer word may also be the beginning of one of theirs, as in
            // "print" and "printer".
            theirs.contains(&word) || word.len() > 4 && theirs.iter().any(|t| t.starts_with(&word));
        let alike = kinds.iter().any(|kind| their_kinds.contains(kind));
        if kinds.iter().any(|kind| *kind < DOING) {
            doings += 1;
            done += u32::from(exactly || alike);
        } else {
            things += 1;
            found += if exactly { 2 } else { u32::from(alike) };
        }
    }
    // No words at all fit everything a little, and the newest deed wins. With
    // only a verb, that has to fit. With things named, at least one has to be
    // found, and more than that may be needed if the verb doesn't fit.
    match (things, doings) {
        (0, 0) => 1,
        (0, _) if done == 0 => 0,
        (0, _) => 40 + 40 * done / doings,
        // Named, and not found.
        _ if found == 0 => 0,
        _ if found < things && done == 0 => 0,
        _ => 30 + 25 * found / things + if done > 0 { 15 } else { 0 },
    }
}

/// Returns the deed that is meant: the best fit, and the newest of those. None
/// if nothing fits.
///
/// `deeds` go from the oldest to the newest. The `'a` says that the result is
/// borrowed from them.
pub(super) fn which<'a>(asked: &Asked, deeds: &'a [Deed]) -> Option<&'a Deed> {
    let mut best: Option<(u32, &Deed)> = None;
    for deed in deeds.iter().rev() {
        let fit = fits(asked, deed);
        if fit > best.map_or(0, |(most, _)| most) {
            best = Some((fit, deed));
        }
    }
    best.map(|(_, deed)| deed)
}

/// Returns whether this only asks "why?" or "what for?", right after he asked
/// something himself. Any word about another subject makes it false.
pub(super) fn asks_what_for(text: &str) -> bool {
    let low = plain(text);
    let words: Vec<&str> = low.split_whitespace().collect();
    const KNOWN: &[&str] = &[
        "why",
        "what",
        "for",
        "how",
        "come",
        "do",
        "you",
        "are",
        "u",
        "asking",
        "ask",
        "need",
        "want",
        "that",
        "this",
        "it",
        "to",
        "know",
        "me",
        "is",
        "the",
        "reason",
        "my",
        "password",
        "key",
        "permission",
        "does",
        "must",
        "i",
        "should",
        "a",
        "yes",
        "hm",
        "ok",
        "wait",
        "but",
        "have",
        "whats",
        "what's",
        "still",
        "again",
        "keep",
        "necessary",
        "needed",
    ];
    let asks = words.contains(&"why")
        || low.contains("what for")
        || low.contains("how come")
        || low.contains("the reason");
    asks && words.len() <= 9 && words.iter().all(|w| KNOWN.contains(w))
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Notes why something goes the way it goes, for whoever asks later.
    /// `note_the_deed` puts it into the next deed.
    pub(super) fn because(&self, why: impl Into<String>) {
        *self.because.borrow_mut() = Some(why.into());
    }

    /// Puts on record what was just done. `asked` are their words and `reply` is
    /// what he said to them. An answer about an earlier deed is none itself.
    pub(super) fn note_the_deed(&mut self, session: &Session, asked: &str, reply: &Reply) {
        let because = self.because.borrow_mut().take();
        if std::mem::take(&mut self.told_why) {
            return;
        }
        let mut also = Vec::new();
        if reply.secret.is_some() {
            also.extend([
                "key", "log", "sign", "api", "cloud", "paste", "code", "account",
            ]);
        }
        if session.pending.is_some() || reply.asks {
            also.extend(["ask", "question", "confirm", "permission", "yes"]);
        }
        if self.ran.borrow().iter().any(|c| c.contains("sudo")) {
            also.extend(["password", "administrator", "sudo", "ask"]);
        }
        if reply.step_aside {
            also.extend(["hide", "disappear", "leave", "minimize"]);
        }
        let newest = self.parts.undo.all().pop();
        let now = said_at::now();
        let change = newest.filter(|c| (now - c.when).num_seconds() < 90 && !c.undone);
        // Each change belongs to the words that made it, and not to the "ok"
        // after it.
        let noted = |about: &String| {
            let before = self.deeds.iter().rev().take(5);
            before
                .filter_map(|d| d.about.as_ref())
                .any(|had| had == about)
        };
        let change = change.filter(|c| !noted(&c.about) || c.asked == asked);
        self.deeds.push(Deed {
            asked: asked.to_string(),
            answered: reply.text.clone(),
            at: Some(now.timestamp()),
            because,
            also,
            about: change.map(|c| c.about),
            undone: false,
            source: reply.source.clone(),
            failed: !reply.ok,
        });
        if self.deeds.len() > KEPT {
            self.deeds.remove(0);
        }
    }

    /// Returns everything there is on record, oldest first: what was changed on
    /// this computer, this chat, and what was done since the start.
    fn all_deeds(&self) -> Vec<Deed> {
        // The deeds in memory know the most. From the other two sources only
        // what is older than those is taken, so nothing is in it twice.
        let since = self.deeds.first().and_then(|deed| deed.at);
        let before = |at: Option<i64>| since.is_none() || at.is_some_and(|at| Some(at) < since);
        let changes = self.parts.undo.all();
        let mut all: Vec<Deed> = changes
            .iter()
            .map(|change| Deed {
                asked: change.asked.clone(),
                at: Some(change.when.timestamp()),
                about: Some(change.about.clone()),
                undone: change.undone,
                ..Deed::default()
            })
            .filter(|deed| before(deed.at))
            .collect();
        all.extend(
            self.this_chat()
                .into_iter()
                .map(|said| Deed {
                    asked: said.asked,
                    answered: said.answer,
                    at: said.at,
                    ..Deed::default()
                })
                .filter(|deed| before(deed.at) && !deed.asked.is_empty()),
        );
        all.sort_by_key(|deed| deed.at.unwrap_or_default());
        all.extend(self.deeds.iter().cloned());
        for deed in &mut all {
            let same = |c: &&crate::core::undo::Change| {
                Some(&c.about) == deed.about.as_ref() && c.asked == deed.asked
            };
            if let Some(change) = changes.iter().rev().find(same) {
                deed.undone = change.undone;
            }
        }
        all
    }

    /// Answers "what did you just do?". That is about the last thing he did, and
    /// not about what was only said since.
    pub(super) fn what_i_just_did(&mut self, asked: &Asked) -> Reply {
        if asked.words.is_empty() {
            let newest = self.deeds.iter().rev().take(4);
            let deed = newest
                .filter(|d| d.about.is_some())
                .map(|d| &d.asked)
                .next();
            if let Some(asked) = deed.cloned() {
                let words = plain(&asked)
                    .split_whitespace()
                    .map(str::to_string)
                    .collect();
                return self.why_i_did_that(&Asked { words, not: false });
            }
        }
        self.why_i_did_that(asked)
    }

    /// Answers "why did you ...?" from what is on record, or says that he doesn't
    /// know. If the deed was the last change, a button takes it back.
    pub(super) fn why_i_did_that(&mut self, asked: &Asked) -> Reply {
        self.told_why = true;
        let all = self.all_deeds();
        let Some(deed) = which(asked, &all) else {
            return match asked.not {
                true => Reply::say(t!("did_that.you_didnt_ask")),
                false => Reply::say(t!("did_that.i_dont_know"))
                    .choice(t!("did_that.what_changed"), "what changed today?"),
            };
        };
        let at = deed.at.map_or(String::new(), |at| {
            said_at::beside(at, said_at::now(), self.counts_to_24)
        });
        let said = match at.is_empty() || deed.asked.is_empty() {
            true => t!("did_that.you_said", what = shorten(&deed.asked, 90)),
            false => t!(
                "did_that.you_said_at",
                what = shorten(&deed.asked, 90),
                at = at
            ),
        };
        let answered = shorten(deed.answered.lines().next().unwrap_or_default(), 160);
        if let Some(because) = &deed.because {
            return Reply::say(t!("did_that.because", because = because, said = said));
        }
        if let Some(about) = &deed.about {
            if deed.undone {
                return Reply::say(t!("did_that.taken_back", said = said, about = about));
            }
            let last = self.parts.undo.all().into_iter().rev().find(|c| !c.undone);
            let reply = Reply::say(t!("did_that.changed", said = said, about = about));
            return match last.is_some_and(|c| c.about == *about && c.asked == deed.asked) {
                true => reply.choice(t!("did_that.take_it_back"), "undo that"),
                false => reply,
            };
        }
        Reply::say(match &deed.source {
            _ if deed.failed => t!("did_that.it_failed", said = said, answered = answered),
            Source::Local(_) => t!("did_that.the_model_said_so", said = said),
            Source::Cloud(_) => t!("did_that.the_cloud_said_so", said = said),
            Source::BuiltIn => t!("did_that.i_took_it_so", said = said, answered = answered),
        })
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads test lines of deeds, a question and the deed that is meant, with tabs
    /// between them. Returns how many there are, and a message for each wrong one.
    fn right_of(all: &str) -> (usize, Vec<String>) {
        let lines: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
        let mut wrong = Vec::new();
        for line in &lines {
            let mut parts = line.split('\t');
            let (Some(before), Some(question), Some(wanted)) =
                (parts.next(), parts.next(), parts.next())
            else {
                panic!("not a line: {line}");
            };
            let deeds: Vec<Deed> = before
                .split('|')
                .filter_map(|one| one.split_once(" > "))
                .map(|(asked, answered)| Deed {
                    asked: asked.to_string(),
                    answered: answered.to_string(),
                    ..Deed::default()
                })
                .collect();
            let got = match understand(question) {
                None => "-".to_string(),
                Some(asked) => {
                    which(&asked, &deeds).map_or("nothing".into(), |deed| deed.asked.clone())
                }
            };
            if got != wanted {
                wrong.push(format!("{question}: {got}, not {wanted}"));
            }
        }
        (lines.len(), wrong)
    }

    /// Every question in the test list finds the deed that is meant.
    #[test]
    fn the_right_deed_is_found() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/did_that.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Questions about what he just did are understood, and those about a
    /// longer time or other people are not.
    #[test]
    fn what_he_just_did_is_asked_in_many_ways() {
        let words = |text: &str| asks_what_he_did(text).map(|asked| asked.words.join(" "));
        for (text, about) in [
            ("what did you just do", ""),
            ("wait what did u do??", ""),
            ("hey, what have you done to my letter?", "letter"),
            ("what the hell did you just do to the desktop", "desktop"),
        ] {
            assert_eq!(words(text).as_deref(), Some(about), "{text}");
        }
        for text in [
            "what did you do while I was gone?",
            "what did you do today",
            "what can you do",
            "what do you do",
            "what did you say",
            "what did you change",
            "what should i do",
            "what did my sister do",
        ] {
            assert_eq!(words(text), None, "{text}");
        }
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn deeds_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/did_that_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }
}

// END OF FILE
