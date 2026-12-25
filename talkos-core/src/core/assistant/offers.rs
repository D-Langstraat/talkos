//! What a model offers in its own words, made real.
//!
//! "Want me to play it?" is a question, so the yes to it has to do that. An
//! offer that ends an answer becomes a request, as if the person had typed
//! it, with no more rights than that. One that is about nothing there is, or
//! nothing I can do, isn't made at all.
//!
//! And what an answer says about their own things has to be there: a name
//! that isn't in their music or their files is no name of theirs.

use super::again::CHATTER;
use super::claims;
use super::engine::{is_about_the_computer, is_writing, might_be_an_order, Assistant, Pending};
use super::engine::{OnProgress, Session};
use super::playing;
use super::reply::Reply;
use super::suggest;
use crate::core::files::find;
use crate::core::files::media::{self, Item, Match, Wanted};
use crate::core::text::shorten;
use crate::t;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Offer {
    /// Something to do, as they would ask for it.
    Do(String),
    /// More talk, which a yes gets by itself.
    Say,
}

const STARTS: &[&str] = &[
    "do you want me to ",
    "would you like me to ",
    "you want me to ",
    "want me to ",
    "would you like to ",
    "do you want to ",
    "you want to ",
    "want to ",
    "should i ",
    "shall i ",
    "shall we ",
    "should we ",
    "may i ",
    "can i ",
];
/// Done by talking on, and nothing else.
const TALK: &[&str] = &[
    "explain",
    "tell",
    "hear",
    "talk",
    "know",
    "go",
    "walk",
    "continue",
    "keep",
    "chat",
    "share",
    "discuss",
    "describe",
    "learn",
    "read",
    "brainstorm",
    "think",
    "compare",
    "write",
    "choose",
    "dive",
    "dig",
    "see",
    "get",
    "draft",
    "summarize",
    "suggest",
    "recommend",
    "list",
    "break",
    "try",
    "practice",
    "elaborate",
    "expand",
    "translate",
    "answer",
    "say",
    "be",
    "have",
    "plan",
    "help",
    "guess",
    "sketch",
    "look",
];

/// What is offered in a sentence of an answer. `named` is what the answer
/// spoke of last, for the "it" in the offer.
pub(super) fn read(sentence: &str, named: Option<&str>) -> Option<Offer> {
    let said = sentence.trim().replace('\u{2019}', "'");
    let said = said.strip_suffix('?')?.trim();
    let low = said.to_lowercase();
    if low.len() != said.len() {
        return None;
    }
    // "I have it here, want me to open it?"
    let (at, start) = STARTS
        .iter()
        .filter_map(|start| {
            let at = low.find(start)?;
            let begins = at == 0 || low[..at].ends_with([' ', ',', ';', ':']);
            begins.then_some((at, *start))
        })
        .min_by_key(|(at, start)| (*at, std::cmp::Reverse(start.len())))?;
    let mut rest = said[at + start.len()..].trim();
    if let Some(what) = strip(rest, "help you ") {
        rest = what;
    }
    let ends = [
        " for you",
        " right now",
        " now",
        " instead",
        " then",
        " first",
        " as well",
        " too",
    ];
    while let Some(cut) = ends.iter().find_map(|end| {
        let at = rest.len().checked_sub(end.len())?;
        rest.is_char_boundary(at)
            .then(|| rest[at..].eq_ignore_ascii_case(end).then(|| &rest[..at]))?
    }) {
        rest = cut.trim_end_matches([',', ' ']);
    }
    let verb = rest.split_whitespace().next()?.to_lowercase();
    if TALK.contains(&verb.as_str()) {
        return Some(Offer::Say);
    }
    let words: Vec<String> = rest
        .split_whitespace()
        .enumerate()
        .map(|(n, word)| {
            let bare = word.trim_end_matches([',', '.']).to_lowercase();
            match (bare.as_str(), named) {
                ("it" | "that" | "them" | "this", Some(name)) if n > 0 => name.to_string(),
                ("your", _) => "my".to_string(),
                ("you", _) => "me".to_string(),
                _ => word.to_string(),
            }
        })
        .collect();
    Some(Offer::Do(words.join(" ")))
}

fn strip<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let begins = text.get(..start.len())?.eq_ignore_ascii_case(start);
    begins.then(|| text[start.len()..].trim())
}

/// Names in quotes, in their order.
fn quoted(text: &str) -> Vec<String> {
    let text = text.replace(['\u{201c}', '\u{201d}'], "\"");
    let mut names = Vec::new();
    for (n, part) in text.split('"').enumerate() {
        let part = part.trim().trim_end_matches([',', '.']);
        if n % 2 == 1 && !part.is_empty() && part.len() <= 80 {
            names.push(part.to_string());
        }
    }
    names
}

/// "that steady pulse you like": what the person's taste is.
fn tells_their_taste(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    if sentence.trim_end().ends_with('?') {
        return false;
    }
    let taste = [
        "you like",
        "you love",
        "you enjoy",
        "you prefer",
        "you're into",
        "you always play",
        "you usually play",
        "your favorite",
        "your favourite",
        "your taste",
        "your kind of",
    ];
    let only_polite = [
        "if you like",
        "if you'd like",
        "would you like",
        "whatever you like",
        "whenever you like",
        "whichever you like",
        "as you like",
        "you like to",
        "anything you like",
        "if you love",
        "if you enjoy",
        "if you prefer",
        "if you're into",
        "do you like",
        "what you like",
        "which you like",
    ];
    taste.iter().any(|said| low.contains(said)) && !only_polite.iter().any(|p| low.contains(p))
}

/// "in your library", "you have": it speaks of things that are theirs.
fn speaks_of_theirs(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    [
        "you have ",
        "you've got ",
        "you own ",
        "your library",
        "your music",
        "your collection",
        "your playlist",
        "your movies",
        "your films",
        "your files",
        "your folder",
        "your documents",
        "your downloads",
        "your list",
        "your song",
        "your album",
        "on this computer",
        "on your computer",
    ]
    .iter()
    .any(|said| low.contains(said))
}

/// Whether the question is about what they have to listen to or to watch.
fn asks_about_media(question: &str) -> bool {
    question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| {
            [
                "song", "songs", "music", "album", "albums", "movie", "movies", "film", "films",
                "listen", "watch", "play", "band",
            ]
            .contains(&w)
        })
}

impl Assistant {
    /// An answer from a model, with only offers that hold and names that are
    /// there.
    pub(super) fn with_real_offers(
        &mut self,
        session: &mut Session,
        text: &str,
        mut reply: Reply,
        progress: OnProgress,
    ) -> Reply {
        if !reply.ok || reply.asks || session.pending.is_some() || is_writing(text) {
            return reply;
        }
        let all: Vec<String> = claims::sentences(&reply.text)
            .into_iter()
            .map(str::to_string)
            .collect();
        let touchy = |s: &String| {
            tells_their_taste(s)
                || speaks_of_theirs(s) && !quoted(s).is_empty()
                || matches!(read(s, None), Some(Offer::Do(_)))
        };
        if !all.iter().any(touchy) {
            return reply;
        }
        let items = match asks_about_media(text) || all.iter().any(|s| asks_about_media(s)) {
            true => self.media().0,
            false => Vec::new(),
        };
        let mut kept: Vec<&str> = Vec::new();
        let mut offered = None;
        let mut named: Option<String> = None;
        let mut dropped = false;
        for sentence in &all {
            let names = quoted(sentence);
            let not_there = speaks_of_theirs(sentence)
                && names.iter().any(|name| !self.is_theirs(name, text, &items));
            let stays = match read(
                sentence,
                names.last().or(named.as_ref()).map(String::as_str),
            ) {
                _ if not_there => false,
                Some(Offer::Do(request)) => match self.can_do(&request, &items) {
                    Some(request) => {
                        offered = Some(request);
                        true
                    }
                    None => false,
                },
                _ => !tells_their_taste(sentence) || self.told_me_so(sentence),
            };
            if let Some(name) = names.last() {
                named = Some(name.clone());
            }
            match stays {
                true => kept.push(sentence),
                false => dropped = true,
            }
        }
        if dropped {
            self.log(
                "WARN",
                &format!(
                    "not there or not possible, not said: {}",
                    shorten(&reply.text, 200)
                ),
            );
            reply.text = kept.concat().trim().to_string();
        }
        if reply.text.is_empty() {
            if let Some(wish) = suggest::understand(text) {
                return self.suggest(session, wish, progress);
            }
            return Reply {
                source: reply.source,
                took_ms: reply.took_ms,
                ..Reply::say(t!("offers.i_had_nothing_real"))
            };
        }
        // Only what the answer ends with is still open.
        let last = kept
            .last()
            .is_some_and(|s| matches!(read(s, None), Some(Offer::Do(_))));
        let Some(request) = offered.filter(|_| last) else {
            return reply;
        };
        session.pending = Some(Pending::Offered(request));
        let ask = Reply::ask(reply.text.clone(), "yes");
        Reply {
            asks: true,
            choices: ask.choices,
            ..reply
        }
    }

    /// The request behind an offer, when I can do it with what is there.
    fn can_do(&self, request: &str, items: &[Item]) -> Option<String> {
        if let Some(playing::Wish::Play(play)) = playing::understand(request) {
            let mut wanted = Wanted::read(&play.name);
            (wanted.kind, wanted.whole) = (play.kind, play.whole);
            return match media::find(items, &wanted) {
                Match::One(item) => Some(format!("play {}", item.path.display())),
                Match::Nothing => None,
                _ => Some(request.to_string()),
            };
        }
        let known = self.knows(request);
        let here = might_be_an_order(request) && is_about_the_computer(request);
        (known || here).then(|| request.to_string())
    }

    /// Whether something of theirs is called that, or they said it.
    fn is_theirs(&self, name: &str, question: &str, items: &[Item]) -> bool {
        let low = name.to_lowercase();
        let words = media::plain(name);
        let same = |other: &str| !other.is_empty() && media::plain(other) == words;
        let said = |text: &str| text.to_lowercase().contains(&low);
        let in_media = items
            .iter()
            .any(|i| same(&i.title) || same(&i.of) || same(&i.by) || same(&i.also));
        let has_file = || {
            self.files_with_words(name)
                .iter()
                .any(|hit: &find::Hit| hit.is_called(name))
        };
        in_media
            || said(question)
            || said(&self.learned.for_prompt(name))
            || self
                .turns
                .iter()
                .any(|turn| turn.role == "user" && said(&turn.text))
            || has_file()
            || (self.parts.apps)().iter().any(|app| same(&app.name))
    }

    /// Whether they said themselves that they like it.
    fn told_me_so(&self, sentence: &str) -> bool {
        let liking = [
            "like",
            "love",
            "enjoy",
            "prefer",
            "favorite",
            "favourite",
            "into",
            "fan",
        ];
        let words = |text: &str| -> Vec<String> {
            text.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() > 3 && !CHATTER.contains(w))
                .filter(|w| !liking.contains(w) && !["your", "that", "with", "have"].contains(w))
                .map(str::to_string)
                .collect()
        };
        let about = words(sentence);
        let facts = self.learned.for_prompt(sentence);
        let said = self.turns.iter().filter(|t| t.role == "user");
        facts
            .lines()
            .chain(said.map(|t| t.text.as_str()))
            .any(|line| {
                let low = line.to_lowercase();
                let likes = low
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| liking.contains(&w.trim_end_matches('s')));
                likes && words(line).iter().any(|w| about.contains(w))
            })
    }

    /// The last thing I said, when it ended with a question.
    pub(super) fn asked_last(&self) -> bool {
        self.turns
            .iter()
            .rev()
            .find(|turn| turn.role == "assistant")
            .is_some_and(|turn| turn.text.trim_end().ends_with('?'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offer_is_read_as_a_request() {
        let does = |what: &str| Some(Offer::Do(what.into()));
        for (says, named, offer) in [
            (
                "Want to play it now?",
                Some("The Lost Kite"),
                does("play The Lost Kite"),
            ),
            (
                "Would you like me to set a timer for 10 minutes?",
                None,
                does("set a timer for 10 minutes"),
            ),
            ("Should I open your letter?", None, does("open my letter")),
            (
                "I found it, want me to open it for you?",
                Some("plan.txt"),
                does("open plan.txt"),
            ),
            ("Want me to explain more?", None, Some(Offer::Say)),
            ("Do you want to hear a joke?", None, Some(Offer::Say)),
            ("How was your day?", None, None),
            ("I can play it.", None, None),
        ] {
            assert_eq!(read(says, named), offer, "{says}");
        }
    }

    #[test]
    fn their_taste_is_theirs_to_tell() {
        assert!(tells_their_taste("It has that steady pulse you like."));
        assert!(tells_their_taste("It's your favorite band."));
        for no in [
            "Ask again whenever you like.",
            "Would you like tea?",
            "If you like jazz, try it.",
            "It's a slow song.",
        ] {
            assert!(!tells_their_taste(no), "{no}");
        }
        assert_eq!(quoted("Try \"One\" or “Two.”"), ["One", "Two"]);
    }
}
