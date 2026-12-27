//! "Recommend a song", "what should I watch tonight?"
//!
//! The answer is something that is really there and plays with one yes. A
//! model may choose from the list, by number, and never writes a name of its
//! own onto it. Now and then it's something from the rest of the world, said
//! to be that, and only when the model names the same maker for it each time.

use std::path::PathBuf;

use rand::seq::SliceRandom;
use serde_json::json;

use super::again::CHATTER;
use super::brain::{json_in, Carries, Question, Task};
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::playing::{in_full, Play};
use super::reply::{Progress, Reply};
use crate::core::ai_router::LlmChatMessage;
use crate::core::files::media::{plain, Item, Kind};
use crate::t;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wish {
    pub kind: Kind,
    /// "for a rainy day": what it should be like, in their words.
    pub like: String,
    /// Something they don't have.
    pub new: bool,
}

/// "A random song", "a few songs by the Brass Otters", "any episode of Harbor
/// Lights": which ones is up to me, and they play at once.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Any {
    pub kind: Option<Kind>,
    /// Only episodes.
    pub episode: bool,
    /// Whose, or of what.
    pub of: String,
    /// `None` for all of them, in any order.
    pub count: Option<usize>,
    /// "something quiet"
    pub like: String,
    /// All of it as it was said, in case something is called that.
    pub said: String,
}

/// What was suggested in this chat, so that the next one is another.
#[derive(Debug, Default)]
pub(super) struct Suggested {
    last: Option<(Wish, usize)>,
    /// What played without a name, to go on with.
    any: Option<(Any, usize)>,
    items: Vec<PathBuf>,
    outside: Vec<String>,
}

/// So many names fit in front of a small model.
const LIST: usize = 60;
/// With fewer than this, the rest of the world gets a turn too.
const FEW: usize = 12;
const TRIES: usize = 2;
/// A player gets no more files than this in one go.
const AT_ONCE: usize = 100;

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    const SONGS: &[&str] = &[
        "song", "songs", "music", "tune", "tunes", "track", "album", "albums", "listen",
    ];
    const FILMS: &[&str] = &[
        "movie", "movies", "film", "films", "show", "shows", "series", "watch",
    ];
    // "Show me" is no show.
    let shows = has(&["show"]) && low.contains("show me");
    let films = words
        .iter()
        .any(|w| FILMS.contains(w) && !(shows && *w == "show"));
    let kind = match (has(SONGS), films) {
        (true, false) => Kind::Audio,
        (false, true) => Kind::Video,
        _ => return None,
    };
    const ASKS: &[&str] = &[
        "recommend",
        "recommendation",
        "recommendations",
        "suggest",
        "suggestion",
        "suggestions",
        "surprise",
    ];
    let which = ["what", "which", "what's"].contains(&words[0]);
    let good = has(&["should", "good", "nice"]) && has(&["listen", "watch", "play", "hear"]);
    if !(has(ASKS) || which && good) {
        return None;
    }
    // It's about a thing that is named, or how that works.
    if has(&["how", "why", "who", "when", "because", "like"]) && !low.contains("i'd like")
        || low.contains("recommended")
    {
        return None;
    }
    const NEW: &[&str] = &[
        "new", "don't", "haven't", "never", "else", "outside", "dont",
    ];
    const SMALL: &[&str] = &[
        "can",
        "could",
        "would",
        "you",
        "me",
        "to",
        "a",
        "an",
        "any",
        "some",
        "the",
        "i",
        "i'd",
        "should",
        "what",
        "which",
        "what's",
        "is",
        "are",
        "good",
        "nice",
        "with",
        "give",
        "got",
        "have",
        "do",
        "one",
        "for",
        "something",
        "play",
        "hear",
        "my",
        "of",
        "from",
        "in",
        "on",
        "here",
        "want",
        "that",
        "right",
        "tonight",
        "today",
        "today's",
        "like",
        "it",
        "there",
        "need",
        "your",
        "us",
        "we",
        "or",
        "at",
        "pick",
    ];
    let known = |w: &&str| {
        SMALL.contains(w)
            || ASKS.contains(w)
            || SONGS.contains(w)
            || FILMS.contains(w)
            || NEW.contains(w)
    };
    let left = words.iter().any(|w| !known(w));
    Some(Wish {
        kind,
        like: match left {
            true => text.trim().to_string(),
            false => String::new(),
        },
        new: has(NEW),
    })
}

/// A wish to hear or see something, without saying which.
pub(super) fn any_of(text: &str) -> Option<Any> {
    shortly(text).or_else(|| politely(text))
}

/// "Could you kindly choose an entertaining song and play it for me?": what
/// stands between "a" and the song says what it should be like, and besides
/// the wish to have it played there is nothing else in it.
/// Something to play is wanted, in words no rule accounts for to the last one:
/// what to ask back about. "Give me a flick", "hit a tune", "I hope you can
/// select a soft song and present it to my ears".
pub(super) fn roughly(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    const WANTS: &[&str] = &[
        "play", "playing", "start", "starting", "watch", "watching", "hear", "listen", "pick",
        "choose", "select", "begin", "give", "throw", "put", "hit", "need", "want", "find", "spin",
        "blast", "fancy", "dive", "feel", "mood",
    ];
    // These want something else done with one, or tell about one.
    const ELSE: &[&str] = &[
        "how",
        "why",
        "who",
        "when",
        "where",
        "what",
        "which",
        "did",
        "was",
        "were",
        "don't",
        "not",
        "never",
        "stop",
        "write",
        "record",
        "edit",
        "convert",
        "delete",
        "remove",
        "trash",
        "download",
        "rename",
        "move",
        "copy",
        "send",
        "burn",
        "buy",
        "about",
        "called",
        "named",
        "list",
        "folder",
        "file",
        "files",
        "remind",
        "yesterday",
        "wrote",
        "name",
        "words",
        "lyrics",
    ];
    let noun = words.iter().position(|w| {
        matches!(
            *w,
            "song"
                | "tune"
                | "track"
                | "movie"
                | "film"
                | "flick"
                | "episode"
                | "video"
                | "clip"
                | "show"
        )
    })?;
    let near = &words[noun.saturating_sub(3)..noun];
    let open = near
        .iter()
        .rposition(|w| ["a", "an", "any", "some", "random"].contains(w))?;
    let plain = near[open + 1..]
        .iter()
        .all(|w| !["the", "is", "of", "and", "to", "in"].contains(w));
    let wants = words.iter().any(|w| WANTS.contains(w));
    if !plain || !wants || words.len() > 30 || words.iter().any(|w| ELSE.contains(w)) {
        return None;
    }
    Some(match words[noun] {
        "song" | "tune" | "track" => "play a random song",
        "episode" => "play a random episode",
        _ => "play a random movie",
    })
}

fn politely(text: &str) -> Option<Any> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let kind_of = |w: &str| match w {
        "song" | "songs" | "tune" | "tunes" | "track" | "music" => Some(Kind::Audio),
        "movie" | "film" | "episode" | "video" | "movies" | "films" => Some(Kind::Video),
        _ => None,
    };
    const PLAYS: &[&str] = &[
        "play", "playing", "playback", "start", "starting", "watch", "hear", "listen", "pick",
        "choose", "select", "begin", "run", "launch", "open",
    ];
    const AROUND: &[&str] = &[
        "can",
        "could",
        "would",
        "will",
        "might",
        "you",
        "kindly",
        "possible",
        "be",
        "it",
        "is",
        "to",
        "and",
        "for",
        "me",
        "my",
        "i",
        "i'd",
        "want",
        "wanna",
        "need",
        "like",
        "love",
        "if",
        "appreciate",
        "its",
        "have",
        "find",
        "found",
        "put",
        "on",
        "up",
        "right",
        "away",
        "immediately",
        "instantly",
        "quickly",
        "soon",
        "that",
        "wonder",
        "make",
        "let",
        "let's",
        "go",
        "ahead",
        "the",
        "of",
        "in",
        "at",
        "this",
        "here",
        "computer",
        "from",
        "library",
        "collection",
        "show",
        "give",
        "get",
        "us",
        "do",
        "favor",
        "moment",
        "tonight",
        "today",
        "greatly",
        "nice",
        "good",
        "great",
        "random",
        "randomly",
        "something",
        "some",
        "any",
        "one",
        "your",
        "choice",
        "by",
        "yourself",
        "then",
        "with",
        "own",
        "surprise",
        "whatever",
        "along",
        "straight",
        "directly",
        "once",
        "as",
        "time",
        "listening",
        "watching",
    ];
    let noun = words.iter().position(|w| kind_of(w).is_some())?;
    // "A", and at most three words between it and what it is about.
    let article = words[..noun]
        .iter()
        .rposition(|w| ["a", "an", "any", "some", "another"].contains(w))
        .filter(|at| noun - at <= 4);
    let random = words.iter().any(|w| ["random", "randomly"].contains(w));
    let article = match article {
        Some(at) => at,
        None if random => noun.saturating_sub(1),
        None => return None,
    };
    let says_like: Vec<&str> = words[article + 1..noun]
        .iter()
        .filter(|w| !["random", "new", "nice", "good"].contains(w))
        .copied()
        .collect();
    let plays = words.iter().any(|w| PLAYS.contains(w));
    let rest = words[..article].iter().chain(&words[noun + 1..]);
    let clear = rest
        .clone()
        .all(|w| PLAYS.contains(w) || AROUND.contains(w) || kind_of(w).is_some());
    // "Give me a song" is a wish too, and "I need a song" for what?
    let wish = plays || words.starts_with(&["give", "me"]) || words.starts_with(&["show", "me"]);
    let music = words[noun] == "music" && says_like.is_empty() && !random;
    if words.len() > 26 || !clear || !wish || music || words[0] == "how" || words[0] == "why" {
        return None;
    }
    Some(Any {
        kind: kind_of(words[noun]),
        episode: words[noun] == "episode",
        count: Some(1),
        like: says_like.join(" "),
        said: words[article + 1..=noun].join(" "),
        ..Any::default()
    })
}

fn shortly(text: &str) -> Option<Any> {
    let said = text.trim().trim_end_matches(['.', '!', '?', ' ']);
    let low = said.to_lowercase().replace('\u{2019}', "'");
    let mut words: Vec<&str> = low.split_whitespace().collect();
    while words
        .first()
        .is_some_and(|w| CHATTER.contains(w) || ["can", "could", "you", "just"].contains(w))
    {
        words.remove(0);
    }
    if words.last().is_some_and(|w| CHATTER.contains(w)) {
        words.pop();
    }
    const STARTS: &[&[&str]] = &[
        &["i", "want", "to", "watch"],
        &["i", "want", "to", "listen", "to"],
        &["i", "want", "to", "hear"],
        &["i", "wanna", "watch"],
        &["i", "wanna", "hear"],
        &["let's", "watch"],
        &["put", "on"],
        &["listen", "to"],
        &["watch"],
        &["shuffle"],
        &["play", "me"],
        &["play"],
    ];
    let start = STARTS.iter().find(|start| words.starts_with(start))?;
    let shuffles = words[0] == "shuffle";
    let rest = &words[start.len()..];
    let whole = rest.join(" ");
    let (what, of) = match rest.iter().position(|w| ["by", "from", "of"].contains(w)) {
        Some(at) => (&rest[..at], rest[at + 1..].join(" ")),
        None => (rest, String::new()),
    };
    let mut any = Any {
        said: whole,
        count: Some(1),
        ..Any::default()
    };
    // A plain "a song" is as open as "any song", and "the song" isn't.
    let (mut open, mut like) = (shuffles, Vec::new());
    for word in what {
        match *word {
            "random" | "any" | "something" | "anything" | "whatever" | "a" | "an" | "some"
            | "randomly" => open = true,
            "few" | "couple" | "bunch" => (any.count, open) = (Some(5), true),
            "everything" | "all" => (any.count, open) = (None, true),
            "two" | "2" => (any.count, open) = (Some(2), true),
            "three" | "3" => (any.count, open) = (Some(3), true),
            "four" | "4" => (any.count, open) = (Some(4), true),
            "five" | "5" => (any.count, open) = (Some(5), true),
            "ten" | "10" => (any.count, open) = (Some(10), true),
            "song" | "songs" | "track" | "tracks" | "tune" | "tunes" | "music" => {
                any.kind = Some(Kind::Audio);
            }
            "movie" | "movies" | "film" | "films" | "video" | "videos" | "show" | "shows" => {
                any.kind = Some(Kind::Video);
            }
            "episode" | "episodes" => (any.kind, any.episode) = (Some(Kind::Video), true),
            "my" | "me" | "one" | "the" | "library" | "collection" | "else" | "good" | "nice"
            | "different" => {}
            "quiet" | "calm" | "slow" | "fast" | "loud" | "happy" | "sad" | "old" | "new"
            | "funny" | "short" | "long" | "relaxing" | "upbeat" | "cheerful" | "scary"
            | "mellow" | "soft" | "gentle" | "energetic" | "romantic" | "chill" => like.push(*word),
            _ => return None,
        }
    }
    let of = match of.trim_start_matches("my ").trim_start_matches("the ") {
        "library" | "collection" | "music" | "computer" | "music library" | "music collection" => {
            String::new()
        }
        _ => of,
    };
    // "Play some music" is for the player, which goes on where it was.
    let music = any.said.ends_with("music") && like.is_empty() && of.is_empty();
    if !open || what.is_empty() && !shuffles || music && !shuffles {
        return None;
    }
    // Without a kind or a name it says nothing yet: "play a trick".
    let bare = any.kind.is_none() && of.is_empty() && like.is_empty();
    let alone = [
        "something",
        "anything",
        "whatever",
        "something random",
        "anything random",
    ];
    if bare && !shuffles && !alone.contains(&any.said.as_str()) {
        return None;
    }
    if shuffles {
        any.count = None;
        any.kind = any.kind.or(Some(Kind::Audio));
    }
    any.of = of;
    any.like = like.join(" ");
    Some(any)
}

/// "Another one", right after a suggestion.
fn wants_another(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    words.len() <= 7
        && has(&["another", "other", "else", "different", "next"])
        && words.iter().all(|w| {
            [
                "another",
                "other",
                "else",
                "different",
                "next",
                "one",
                "the",
                "a",
                "something",
                "play",
                "random",
                "song",
                "movie",
                "film",
                "show",
                "give",
                "me",
                "suggest",
                "recommend",
                "try",
                "not",
                "that",
                "what",
                "any",
                "ones",
            ]
            .contains(w)
        })
}

impl Assistant {
    pub(super) fn another_suggestion(&self, text: &str) -> Option<Wish> {
        let (wish, at) = self.suggested.last.as_ref()?;
        (self.asked_so_far - at <= 1 && wants_another(text)).then(|| wish.clone())
    }

    pub(super) fn another_of_any(&self, text: &str) -> Option<Any> {
        let (any, at) = self.suggested.any.as_ref()?;
        (self.asked_so_far - at <= 1 && wants_another(text)).then(|| any.clone())
    }

    /// Plays from what is there. Nothing when there is nothing of the kind, or
    /// when something is really called what they said.
    pub(super) fn play_any(
        &mut self,
        session: &mut Session,
        any: Any,
        progress: OnProgress,
    ) -> Option<Reply> {
        progress(Progress::Doing(t!("playing.looking_whats_there").into()));
        let (all, _) = self.media();
        let words = |text: &str| plain(text);
        let called = words(&any.said);
        if all
            .iter()
            .any(|i| words(&i.title) == called || words(&i.of) == called)
        {
            return None;
        }
        let of: Vec<String> = words(&any.of).into_iter().filter(|w| w != "the").collect();
        let theirs = |i: &Item| {
            let names = [&i.by, &i.of, &i.also, &i.title].map(|name| words(name));
            of.is_empty()
                || names
                    .iter()
                    .any(|name| of.iter().all(|word| name.contains(word)))
        };
        let mut there: Vec<Item> = all.into_iter().filter(|i| !i.empty_marker).collect();
        // Of no kind, it's music when there is some.
        let kind = any
            .kind
            .unwrap_or(match there.iter().any(|i| i.kind == Kind::Audio) {
                true => Kind::Audio,
                false => Kind::Video,
            });
        there.retain(|i| i.kind == kind && theirs(i) && (!any.episode || i.number.is_some()));
        if there.is_empty() {
            let what = match kind {
                Kind::Audio => t!("suggest.music"),
                Kind::Video => t!("suggest.films"),
            };
            return Some(Reply::sorry(match any.of.is_empty() {
                true => t!("suggest.none_here", what = what),
                false => t!("suggest.none_of_theirs_here", what = what, of = any.of),
            }));
        }
        let fresh = there
            .iter()
            .any(|i| !self.suggested.items.contains(&i.path));
        match fresh {
            true => there.retain(|i| !self.suggested.items.contains(&i.path)),
            false => {
                // Not the last one twice in a row.
                let last = self.suggested.items.pop();
                self.suggested.items.clear();
                if there.len() > 1 {
                    there.retain(|i| Some(&i.path) != last.as_ref());
                }
            }
        }
        there.shuffle(&mut rand::thread_rng());
        let count = any.count.unwrap_or(AT_ONCE).min(AT_ONCE);
        if !any.like.is_empty() && count == 1 {
            there.truncate(LIST);
            let wish = Wish {
                kind,
                like: any.said.clone(),
                new: false,
            };
            if let Some(best) = self.one_that_fits(&wish, &there, progress) {
                there.swap(0, best);
            }
        }
        there.truncate(count);
        self.suggested
            .items
            .extend(there.iter().map(|i| i.path.clone()));
        self.suggested.any = Some((any, self.asked_so_far));
        self.suggested.last = None;
        Some(self.start_playing(session, there, &Play::default()))
    }

    pub(super) fn suggest(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("playing.looking_whats_there").into()));
        let (all, _) = self.media();
        let mut there: Vec<Item> = all
            .into_iter()
            .filter(|i| i.kind == wish.kind && !i.empty_marker)
            .collect();
        self.suggested.last = Some((wish.clone(), self.asked_so_far));
        self.suggested.any = None;
        // Files that only have numbers stand for their album or their show.
        let mut seen = std::collections::BTreeSet::new();
        there.retain(|i| !i.title.is_empty() || !i.of.is_empty() && seen.insert(i.group.clone()));
        let had = there.len();
        there.retain(|i| !self.suggested.items.contains(&i.path));
        let turn = self.suggested.items.len() + self.suggested.outside.len();
        let outside = wish.new || there.is_empty() || had < FEW && turn % 2 == 1;
        if outside {
            if let Some(reply) = self.one_from_outside(&wish, progress) {
                return reply;
            }
        }
        if there.is_empty() {
            // All of them had their turn.
            self.suggested.items.clear();
            return match had {
                0 if wish.kind == Kind::Audio => Reply::say(t!("suggest.no_music_here")),
                0 => Reply::say(t!("suggest.no_films_here")),
                _ => Reply::say(t!("suggest.that_was_all")),
            };
        }
        there.shuffle(&mut rand::thread_rng());
        there.truncate(LIST);
        let fits = match wish.like.is_empty() {
            true => None,
            false => self.one_that_fits(&wish, &there, progress),
        };
        let item = fits.unwrap_or(0);
        let item = there.swap_remove(item);
        self.suggested.items.push(item.path.clone());
        let what = in_a_sentence(&item);
        let says = match (wish.like.is_empty(), fits) {
            (true, _) => t!("suggest.you_have", what = what),
            (false, Some(_)) => t!("suggest.by_its_name", what = what),
            (false, None) => t!("suggest.cant_tell", what = what),
        };
        let play = match item.title.is_empty() && !item.of.is_empty() {
            true => format!("play {}", item.of),
            false => format!("play {}", item.path.display()),
        };
        session.pending = Some(Pending::Offered(play));
        Reply::ask(says, "yes").choice(t!("suggest.another"), "another one")
    }

    /// The model picks a number and writes no name.
    fn one_that_fits(&mut self, wish: &Wish, all: &[Item], progress: OnProgress) -> Option<usize> {
        progress(Progress::Doing(t!("suggest.choosing").into()));
        let list: Vec<String> = all
            .iter()
            .enumerate()
            .map(|(n, item)| format!("{}. {}", n + 1, in_a_sentence(item)))
            .collect();
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", crate::core::lang::text("suggest.pick_one")),
                LlmChatMessage::new("user", format!("{}\n\n{}", list.join("\n"), wish.like)),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": { "number": { "type": "integer", "minimum": 0, "maximum": all.len() } },
                "required": ["number"]
            })),
            max_tokens: Some(20),
            ..Question::with(Carries::StaysHere("the names of films and music"))
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let number = json_in(&answer.text)["number"].as_u64()?;
        let number = usize::try_from(number).ok()?;
        (1..=all.len()).contains(&number).then(|| number - 1)
    }

    /// A real one from the rest of the world. The model names it, and then has
    /// to name the same maker when it only gets the title.
    fn one_from_outside(&mut self, wish: &Wish, progress: OnProgress) -> Option<Reply> {
        progress(Progress::Doing(t!("suggest.thinking_of_one").into()));
        let song = wish.kind == Kind::Audio;
        for _ in 0..=TRIES {
            let ask = match song {
                true => t!("suggest.name_a_song", like = wish.like),
                false => t!("suggest.name_a_film", like = wish.like),
            };
            let named = self.brain.try_out(&ask)?;
            let line = named.lines().next().unwrap_or_default().replace('"', "");
            let Some((title, by)) = line.split_once(" | ") else {
                continue;
            };
            let (title, by) = (title.trim(), by.trim().trim_end_matches('.'));
            let fits = !title.is_empty() && !by.is_empty() && title.len() < 60 && by.len() < 60;
            if !fits || self.suggested.outside.iter().any(|t| t == title) {
                continue;
            }
            let check = match song {
                true => t!("suggest.who_recorded", title = title),
                false => t!("suggest.who_directed", title = title),
            };
            let maker = plain(by);
            let same = |said: &str| {
                let said = plain(said);
                maker.iter().all(|word| said.contains(word))
            };
            let sure = (0..TRIES).all(|_| self.brain.try_out(&check).is_some_and(|s| same(&s)));
            if !sure {
                continue;
            }
            self.suggested.outside.push(title.to_string());
            let says = t!("suggest.not_on_this_computer", title = title, by = by);
            return Some(
                Reply::say(says)
                    .choice(t!("suggest.another"), "another one")
                    .choice(
                        t!("playing.search_the_web"),
                        format!("search the web for {title} {by}"),
                    )
                    .for_anyone(),
            );
        }
        None
    }
}

/// "“The Lost Kite” by the Brass Otters, from Harbor Songs"
pub(super) fn in_a_sentence(item: &Item) -> String {
    if item.kind == Kind::Video {
        return in_full(item);
    }
    let mut says = match item.title.is_empty() {
        true => t!("suggest.the_album", name = item.of),
        false => format!("\"{}\"", item.title),
    };
    if !item.by.is_empty() {
        says += &t!("suggest.by", name = item.by);
    }
    if !item.title.is_empty() && !item.of.is_empty() {
        says += &t!("suggest.from", name = item.of);
    }
    says
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_way_to_say_any_song() {
        for (text, kind, like) in [
            (
                "Could you kindly pick a cheerful song and play it for me?",
                Kind::Audio,
                "cheerful",
            ),
            (
                "I would like to watch an old film right away",
                Kind::Video,
                "old",
            ),
            (
                "would you choose some random episode and start it",
                Kind::Video,
                "",
            ),
            ("give me a song", Kind::Audio, ""),
        ] {
            let any = any_of(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((any.kind, any.like.as_str()), (Some(kind), like), "{text}");
        }
        for no in [
            "write a song about the harbor",
            "find a video of my sister",
            "start a song from the queue",
            "is there a movie about tides",
            "convert a video to mp4",
            "how do i play a song",
            "delete a song",
            "rename a movie",
        ] {
            assert_eq!(any_of(no), None, "{no}");
        }
    }

    #[test]
    fn a_description_is_no_name() {
        let open = |text: &str| any_of(text).map(|a| (a.kind, a.of, a.count, a.like));
        let (song, film) = (Some(Kind::Audio), Some(Kind::Video));
        for (text, wanted) in [
            ("play a random song", (song, "", Some(1), "")),
            ("play some random film", (film, "", Some(1), "")),
            (
                "play any episode of harbor lights",
                (film, "harbor lights", Some(1), ""),
            ),
            (
                "play a few songs by the brass otters",
                (song, "the brass otters", Some(5), ""),
            ),
            ("play something quiet", (None, "", Some(1), "quiet")),
            ("play something", (None, "", Some(1), "")),
            ("can you play me a song please", (song, "", Some(1), "")),
            ("shuffle my music", (song, "", None, "")),
            ("i want to watch a movie", (film, "", Some(1), "")),
        ] {
            let (kind, of, count, like) = wanted;
            assert_eq!(
                open(text),
                Some((kind, of.into(), count, like.into())),
                "{text}"
            );
        }
        for name in [
            "play the song paper boats",
            "play a day in the harbor",
            "play some music",
            "play music",
            "play a trick",
            "play it",
            "play the next song",
            "watch out",
        ] {
            assert_eq!(open(name), None, "{name}");
        }
    }

    #[test]
    fn who_wants_something_to_play_is_heard() {
        let wish = |kind, like: bool, new| Some((kind, like, new));
        for (text, wanted) in [
            (
                "can you recommend a song to me?",
                wish(Kind::Audio, false, false),
            ),
            ("suggest some music", wish(Kind::Audio, false, false)),
            ("what should I listen to?", wish(Kind::Audio, false, false)),
            (
                "what's a good movie to watch tonight",
                wish(Kind::Video, false, false),
            ),
            ("surprise me with a film", wish(Kind::Video, false, false)),
            (
                "recommend something calm to listen to",
                wish(Kind::Audio, true, false),
            ),
            (
                "suggest a song i don't have",
                wish(Kind::Audio, false, true),
            ),
            ("recommend a restaurant", None),
            ("what movie is recommended by the critics", None),
            ("what song is this", None),
            ("play some music", None),
            ("show me my music", None),
            ("why did you recommend that song", None),
            ("i recommended a song to my sister", None),
        ] {
            let got = understand(text).map(|w| (w.kind, !w.like.is_empty(), w.new));
            assert_eq!(got, wanted, "{text}");
        }
        assert!(wants_another("no, the other one") && wants_another("something else"));
        assert!(!wants_another("open another window"));
    }
}
