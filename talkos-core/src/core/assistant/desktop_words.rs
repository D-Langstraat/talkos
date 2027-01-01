// ============================================================================
// File: talkos-core/src/core/assistant/desktop_words.rs
// Module: Desktop Words (sentence reader)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what someone wants with their desktops, in whatever words they have.
//
//   - How: a sentence is taken apart into which desktop, what to do with it,
//     where it goes and what it's called. Every word has to find its place
//     in that.
//   - Why so strict: when a word is left over, the sentence is about
//     something else, or about something more, and nothing here takes it.
//   - How it fits in: `understand` turns the sentence into a Deed, and the
//     file `desktops` next to this one carries that out. Nothing here looks
//     at the real desktops, so all of it can be tested with plain text.
// ============================================================================

// ============================================================================
// Public API: What Can Be Asked
// ============================================================================

/// Which desktop is meant, as it was said. Which one that is right now is
/// worked out in `desktops`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Which {
    /// The number that a desktop keeps, wherever it stands.
    Number(u32),
    Named(String),
    Here,
    Next,
    Previous,
    Other,
    First,
    Last,
    New,
    /// The one that TalkOS is on.
    Yours,
    /// "It", "that one": what was just talked about.
    That,
    /// "The desktop", and which one stays open.
    Unsaid,
}

/// The place between the other desktops where one goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Spot {
    Start,
    End,
    LeftOf(Which),
    RightOf(Which),
    Between(Which, Which),
}

/// The part of the screen that a window gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Half {
    Left,
    Right,
    Whole,
    /// The first on the left, and the second beside it.
    Split,
}

/// One understood wish about the desktops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Deed {
    List,
    WhatIsOn(Which),
    WhereIs(String),
    Make {
        spot: Spot,
        name: Option<String>,
        count: u32,
        /// They said whether they want to be there.
        go: Option<bool>,
    },
    Rename(Which, Option<String>),
    Close(Which),
    CloseTheEmpty,
    Move(Which, Spot),
    Swap(Which, Which),
    Go(Which),
    Open {
        what: Vec<String>,
        on: Which,
        half: Option<Half>,
        go: Option<bool>,
    },
    /// The dock on one of them only, and whether it should be gone there.
    Piece(&'static str, bool),
    /// "From now on take me there when you open something on another one."
    Follow(bool),
    /// "Keep an empty desktop ready."
    Spare(bool),
    /// What a desktop is for: "web" pages, "work", which is everything else, or
    /// "paco". `None` when the web should have none of its own.
    For(Option<Which>, &'static str),
}

// ============================================================================
// Internal Helpers: Words and Names
// ============================================================================

/// Words that hold a sentence together and add nothing to it.
const AROUND: &[&str] = &[
    "please", "can", "could", "would", "will", "you", "i", "i'd", "id", "i'm", "want", "wanna",
    "like", "need", "to", "me", "us", "for", "just", "now", "hey", "hi", "paco", "ok", "okay",
    "thanks", "thank", "also", "maybe", "a", "an", "the", "my", "of", "that", "is", "be", "go",
    "ahead", "and", "let's", "lets", "so", "then", "really", "quickly", "quick", "there", "here",
    "it", "should", "have", "on", "in", "at", "with", "we", "are", "do", "right", "virtual", "own",
    "one", "love", "if", "possible", "some", "gonna", "going", "over", "by", "space", "spaces",
    "ubuntu", "pc", "computer", "up", "ones", "kindly", "actually", "again", "oh", "no", "yo",
    "mind", "let", "nice", "clean", "just",
];

/// Returns whether `word`, in small letters, means a desktop.
pub(super) fn is_space(word: &str) -> bool {
    [
        "desktop",
        "desktops",
        "workspace",
        "workspaces",
        "desk",
        "desks",
    ]
    .contains(&word)
}

/// Reads the number of a desktop: "two", "2nd", "#2". Returns None for other
/// words and for numbers outside 1 to 36.
pub(super) fn number(word: &str) -> Option<u32> {
    let word = word.trim_end_matches("'s");
    const WORDS: &[&[&str]] = &[
        &["one", "first", "1st"],
        &["two", "second", "2nd"],
        &["three", "third", "3rd"],
        &["four", "fourth", "4th"],
        &["five", "fifth", "5th"],
        &["six", "sixth", "6th"],
    ];
    let spelled = WORDS.iter().position(|all| all.contains(&word));
    let spelled = spelled.map(|at| at as u32 + 1);
    let plain = word.trim_start_matches('#').parse().ok();
    spelled.or_else(|| plain.filter(|n| (1..=36).contains(n)))
}

/// One word, as it was typed and as it is compared.
#[derive(Debug, Clone)]
struct Word {
    low: String,
    typed: String,
}

/// A sentence as a list of words, so that parts of it can be taken out.
#[derive(Debug, Clone)]
struct Words(Vec<Word>);

impl Words {
    /// Splits `text` into words without the punctuation around them. "Desktop2"
    /// becomes two words.
    fn read(text: &str) -> Self {
        let mut all = Vec::new();
        for typed in text.split_whitespace() {
            let typed = typed.trim_matches(|c: char| ",.!?;:\"“”()".contains(c));
            let low = typed.to_lowercase().replace('\u{2019}', "'");
            // "Desktop2"
            let digit = low.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
            if is_space(low.get(..digit).unwrap_or_default()) {
                for part in [&low[..digit], &low[digit..]] {
                    all.push(Word {
                        low: part.to_string(),
                        typed: part.to_string(),
                    });
                }
            } else if !low.is_empty() {
                let typed = typed.to_string();
                all.push(Word { low, typed });
            }
        }
        Self(all)
    }

    /// Returns all words in small letters, for comparing.
    fn low(&self) -> Vec<&str> {
        self.0.iter().map(|w| w.low.as_str()).collect()
    }

    /// Returns the words from the place `from` on as a name, the way they were
    /// typed. None if they can't be a name.
    fn typed(&self, from: usize) -> Option<String> {
        a_name(self.0.get(from..)?.iter().map(|w| w.typed.as_str()))
    }

    /// Removes the word at the place `from` and all after it.
    fn cut(&mut self, from: usize) {
        self.0.truncate(from);
    }

    /// Returns a copy without the words from `from` up to `to`. The one at `to`
    /// itself stays.
    fn without(&self, from: usize, to: usize) -> Self {
        let mut rest = self.0.clone();
        rest.drain(from..to);
        Self(rest)
    }
}

/// Returns what a desktop can be called, made of `words`: a few words on one
/// line, with a capital at the front. None if they are too many or if they hold
/// one more wish. Polite words at the end are left out.
fn a_name<'a>(words: impl Iterator<Item = &'a str>) -> Option<String> {
    let words: Vec<&str> = words.map(|w| w.trim_matches('\'')).collect();
    let mut words = &words[..];
    while let [rest @ .., last] = words {
        match ["please", "thanks", "now", "instead"].contains(&last.to_lowercase().as_str()) {
            true => words = rest,
            false => break,
        }
    }
    // "Garden and open firefox" is a name and one more wish.
    const VERBS: &[&str] = &[
        "make", "open", "create", "go", "take", "switch", "move", "put", "close", "add", "start",
        "show", "launch",
    ];
    let more = words.windows(2).any(|pair| {
        let low = [pair[0].to_lowercase(), pair[1].to_lowercase()];
        ["and", "then"].contains(&low[0].as_str()) && VERBS.contains(&low[1].as_str())
    });
    if more {
        return None;
    }
    let name = words.join(" ");
    let fine = (1..=5).contains(&words.len()) && name.chars().count() <= 40;
    fine.then(|| {
        let mut chars = name.chars();
        let first = chars.next().unwrap_or_default();
        first.to_uppercase().chain(chars).collect()
    })
}

/// Returns which desktop is named at the beginning of `words`, and how many
/// words that takes. None if no desktop is named there.
///
/// `known` are the names that they gave to theirs.
fn which_at(words: &[&str], known: &[String]) -> Option<(Which, usize)> {
    let skip = usize::from(matches!(words.first(), Some(&("the" | "my" | "a" | "an"))));
    let rest = &words[skip..];
    let one = |w: Option<&&str>| w.is_some_and(|w| is_space(w) || ["one", "space"].contains(w));
    let space = |w: Option<&&str>| w.is_some_and(|w| is_space(w));
    // Their own names come first: "the school desktop", "school".
    for name in known {
        let low = name.to_lowercase();
        let own: Vec<&str> = low.split_whitespace().collect();
        let behind = space(rest.first()) && rest[1..].starts_with(&own);
        if rest.starts_with(&own) || behind {
            let both = behind || space(rest.get(own.len()));
            return Some((
                Which::Named(name.clone()),
                skip + own.len() + usize::from(both),
            ));
        }
    }
    // A slice pattern: each line shows how the words have to begin. The first
    // line that fits wins, so the longer forms stand before the shorter ones.
    let (which, len) = match rest {
        [a, "number", n, ..] if is_space(a) && number(n).is_some() => {
            (Which::Number(number(n)?), 3)
        }
        [a, n, ..] if is_space(a) && number(n).is_some() => (Which::Number(number(n)?), 2),
        ["this" | "current", ..] if one(rest.get(1)) => (Which::Here, 2),
        ["one" | "desktop", "i'm", "on", ..] => (Which::Here, 3),
        ["that" | "it" | "that's", ..] => (Which::That, 1 + usize::from(one(rest.get(1)))),
        ["next", ..] if one(rest.get(1)) => (Which::Next, 2),
        ["previous" | "before", ..] if one(rest.get(1)) => (Which::Previous, 2),
        ["other", ..] if one(rest.get(1)) => (Which::Other, 2),
        ["last", ..] if one(rest.get(1)) => (Which::Last, 2),
        ["first", ..] if one(rest.get(1)) => (Which::First, 2),
        ["new" | "another" | "empty" | "fresh" | "separate", ..] if one(rest.get(1)) => {
            (Which::New, 2)
        }
        ["your" | "paco's" | "talkos" | "talkos's", ..] if space(rest.get(1)) => (Which::Yours, 2),
        ["yours", ..] => (Which::Yours, 1),
        [n, ..] if number(n).is_some() && one(rest.get(1)) => (Which::Number(number(n)?), 2),
        [n, ..] if n.starts_with(|c: char| c.is_ascii_digit()) => (Which::Number(number(n)?), 1),
        [a, ..] if ["desktop", "workspace", "desk"].contains(a) => (Which::Unsaid, 1),
        _ => return None,
    };
    Some((which, skip + len))
}

/// Returns whether nothing is left that says something of its own.
fn nothing_left(words: &[&str]) -> bool {
    words.iter().all(|w| AROUND.contains(w))
}

/// Reads a wish of its own at the end: "... and take me there", "... but stay
/// here".
///
/// Returns whether they want to go there, and takes those words out. None if
/// nothing was said about it, and then `words` stay as they are.
fn whether_to_go(words: &mut Words) -> Option<bool> {
    let low = words.low();
    let links = ["and", "then", "but", "without"];
    // From the end to the beginning, so that the last "and" is tried first. The
    // words after it must all belong to such a wish.
    for at in (1..low.len()).rev() {
        if !links.contains(&low[at]) {
            continue;
        }
        let rest = &low[at..];
        let has = |any: &[&str]| rest.iter().any(|w| any.contains(w));
        let goes = has(&[
            "go",
            "switch",
            "take",
            "jump",
            "bring",
            "move",
            "going",
            "switching",
        ]) && has(&["there", "it", "me", "switching", "going"]);
        let stays = has(&["stay", "keep", "leave"]) && has(&["here", "me", "where"])
            || goes && has(&["don't", "dont", "not", "without", "no"]);
        const PART: &[&str] = &[
            "and",
            "then",
            "but",
            "without",
            "go",
            "switch",
            "take",
            "jump",
            "bring",
            "move",
            "going",
            "switching",
            "me",
            "us",
            "there",
            "it",
            "to",
            "over",
            "that",
            "one",
            "right",
            "straight",
            "away",
            "stay",
            "keep",
            "leave",
            "here",
            "where",
            "i",
            "am",
            "i'm",
            "on",
            "this",
            "don't",
            "dont",
            "not",
            "no",
            "please",
            "let",
            "do",
            "should",
            "you",
            "can",
        ];
        if rest.iter().all(|w| PART.contains(w)) && (goes || stays) {
            words.cut(at);
            return Some(!stays);
        }
    }
    None
}

/// Reads where a new or moved desktop goes, and takes the words of that out.
///
/// Returns None if no place is named. A side without a desktop beside it, like
/// "to the left", is meant from the one they look at.
fn spot_in(words: &mut Words, known: &[String]) -> Option<Spot> {
    // The braces end the use of `low` before `words` is changed below. Rust
    // doesn't allow a change while something still points into it.
    let found = {
        let low = words.low();
        low.iter().enumerate().find_map(|(at, word)| {
            let after = &low[at + 1..];
            // "Left of", "to the left side of", "right after"
            let mut skip = 0;
            while after
                .get(skip)
                .is_some_and(|w| ["side", "hand", "of", "from", "to"].contains(w))
            {
                skip += 1;
            }
            let of = which_at(&after[skip..], known).filter(|_| skip > 0);
            let of = of.or_else(|| match after.get(skip..) {
                Some(["here" | "mine", ..]) => Some((Which::Here, 1)),
                Some(["you", ..]) => Some((Which::Yours, 1)),
                _ => None,
            });
            let end = at + 1 + skip + of.as_ref().map_or(0, |(_, len)| *len);
            let of = of.map_or(Which::Here, |(which, _)| which);
            let straight = || which_at(after, known);
            let mut far = at > 0 && ["far", "very", "all"].contains(&low[at - 1]);
            far |= at > 1 && low[at - 1] == "the" && low[at - 2] == "all";
            Some(match *word {
                "left" | "leftmost" if far || *word == "leftmost" => (at, end, Spot::Start),
                "right" | "rightmost" if far || *word == "rightmost" => (at, end, Spot::End),
                "left" => (at, end, Spot::LeftOf(of)),
                // "Right after desktop 2" and "right now" are about no side.
                "right"
                    if !after.first().is_some_and(|w| {
                        ["after", "before", "now", "away", "next", "here", "beside"].contains(w)
                    }) =>
                {
                    (at, end, Spot::RightOf(of))
                }
                "beginning" | "start" | "front"
                    if low[..at]
                        .iter()
                        .rev()
                        .take(2)
                        .any(|w| ["at", "in", "to", "the"].contains(w)) =>
                {
                    match of {
                        Which::Here | Which::Unsaid => (at, end, Spot::Start),
                        of => (at, end, Spot::LeftOf(of)),
                    }
                }
                "end" | "back" => (at, at + 1 + skip.min(1), Spot::End),
                "before" => {
                    let (which, len) = straight()?;
                    (at, at + 1 + len, Spot::LeftOf(which))
                }
                "after" | "behind" | "beside" => {
                    let (which, len) = straight()?;
                    (at, at + 1 + len, Spot::RightOf(which))
                }
                "next" if after.first() == Some(&"to") => {
                    let (which, len) = which_at(&after[1..], known)?;
                    (at, at + 2 + len, Spot::RightOf(which))
                }
                "between" => {
                    // "Between desktops 1 and 2"
                    let plural = usize::from(after.first().is_some_and(|w| is_space(w)));
                    let (one, len) = which_at(after, known)
                        .filter(|(which, _)| *which != Which::Unsaid)
                        .or_else(|| {
                            let (which, len) = which_at(&after[plural..], known)?;
                            Some((which, len + plural))
                        })?;
                    let and = after.get(len).is_some_and(|w| ["and", "&"].contains(w));
                    let (two, more) = which_at(after.get(len + usize::from(and)..)?, known)?;
                    let end = at + 1 + len + usize::from(and) + more;
                    (at, end, Spot::Between(one, two))
                }
                _ => return None,
            })
        })
    };
    let (from, to, spot) = found?;
    let to = to.min(words.0.len());
    *words = words.without(from, to);
    // "All the way", "side"
    words.0.retain(|w| {
        ![
            "side",
            "far",
            "very",
            "way",
            "all",
            "hand",
            "left-hand",
            "right-hand",
        ]
        .contains(&w.low.as_str())
    });
    Some(spot)
}

/// Returns the name in "called school" or "and name it school", and takes it
/// out together with everything behind it. None if no name is given.
fn name_in(words: &mut Words) -> Option<String> {
    let found = {
        let low = words.low();
        (1..low.len()).find_map(|at| match (low[at], low.get(at + 1)) {
            ("called" | "named" | "titled" | "labeled" | "labelled", Some(_)) => Some((at, at + 1)),
            ("call" | "name" | "label", Some(&("it" | "that" | "this"))) => Some((at, at + 2)),
            ("name" | "title", Some(_))
                if low[at - 1] != "the" || at > 1 && low[at - 2] == "with" =>
            {
                Some((at, at + 1))
            }
            _ => None,
        })
    };
    let (from, start) = found?;
    let name = words.typed(start)?;
    words.cut(from);
    Some(name)
}

/// Returns the name for a desktop that is for something: "a desktop for school"
/// is called School. Takes those words out. None for "for me" and the like.
fn made_for(words: &mut Words) -> Option<String> {
    let at = words.low().iter().rposition(|w| *w == "for")?;
    let first = words.0.get(at + 1)?.low.clone();
    if [
        "me", "us", "now", "this", "that", "you", "later", "today", "it",
    ]
    .contains(&first.as_str())
    {
        return None;
    }
    let skip = usize::from(["my", "the", "a", "our"].contains(&first.as_str()));
    let name = words.typed(at + 1 + skip)?;
    words.cut(at);
    Some(name)
}

// ============================================================================
// Public API: Understanding
// ============================================================================

/// Reads what is wanted, when all of it is about desktops. `known` are the
/// names they gave to theirs. None if any word is about something else.
///
/// The order matters. What lasts and what is only asked goes first, so that a
/// question never makes, moves or closes a desktop.
pub(super) fn understand(text: &str, known: &[String]) -> Option<Deed> {
    let mut words = Words::read(text);
    if words.0.is_empty() || words.0.len() > 24 {
        return None;
    }
    let low = words.low();
    let named = |low: &[&str]| {
        (0..low.len()).any(|at| matches!(which_at(&low[at..], known), Some((Which::Named(_), _))))
    };
    let about = low.iter().any(|w| is_space(w)) || named(&low);
    if let Some(follow) = follows(&low).filter(|_| about || low.contains(&"open")) {
        return Some(Deed::Follow(follow));
    }
    if let Some(yes) = keeps_one_ready(&low) {
        return Some(Deed::Spare(yes));
    }
    if !about && !low.iter().any(|w| ["it", "that", "there"].contains(w)) {
        return None;
    }
    // "I want my apps on the first desktop" asks for no list of them.
    if !["show", "list", "see", "are", "is", "do"].contains(&low[0]) {
        if let Some((which, role)) = meant_for(&low, known) {
            return Some(Deed::For(which, role));
        }
    }
    let asks = asked(&low, known);
    // "Is there another desktop to the right?" makes none.
    const QUESTIONS: &[&str] = &[
        "is", "are", "was", "were", "do", "does", "did", "has", "how", "why", "when", "who",
        "what", "which",
    ];
    if asks.is_some() || QUESTIONS.contains(&low[0]) {
        return asks;
    }
    if let Some((piece, hides)) = a_piece(&low, known) {
        return Some(Deed::Piece(piece, hides));
    }
    let go = whether_to_go(&mut words);
    renamed(&words, known)
        .or_else(|| open_on(&words, known, go))
        .or_else(|| made(&words, known, go))
        .or_else(|| changed(&words, known))
        .or_else(|| goes(&words.low(), known))
}

// ============================================================================
// Internal Helpers: One Reader for Each Wish
// ============================================================================

/// Reads "hide the dock on desktop 1 but not on any other". Returns the piece
/// of the desktop, and whether it should be gone there. None if no single
/// desktop is named.
fn a_piece(low: &[&str], known: &[String]) -> Option<(&'static str, bool)> {
    const ALSO: &[&str] = &[
        "hide",
        "show",
        "auto",
        "autohide",
        "auto-hide",
        "remove",
        "take",
        "off",
        "but",
        "not",
        "any",
        "other",
        "others",
        "only",
        "every",
        "all",
        "except",
        "put",
        "keep",
        "leave",
        "no",
        "without",
        "visible",
        "hidden",
        "bar",
        "ubuntu's",
        "don't",
        "dont",
        "away",
        "get",
        "rid",
        "make",
        "turn",
        "bring",
        "back",
        "display",
        "see",
    ];
    let piece = low.iter().find_map(|w| {
        Some(match *w {
            "dock" | "taskbar" | "launcher" => "dock",
            "topbar" | "panel" => "top bar",
            "clock" | "time" => "clock",
            _ => return None,
        })
    });
    let piece = piece.or_else(|| {
        let two = |a: &str, b: &str| low.windows(2).any(|w| w[0] == a && w[1] == b);
        if two("task", "bar") {
            Some("dock")
        } else {
            two("top", "bar").then_some("top bar")
        }
    })?;
    // One of them has to be named, else it is about all.
    let one = (1..low.len()).find_map(|at| {
        let (which, len) = which_at(&low[at..], known)?;
        let on = ["on", "in", "from", "of", "at"].contains(&low[at - 1]);
        let fits = !matches!(which, Which::Unsaid | Which::That | Which::New);
        (on && fits).then_some((at, len))
    });
    let (at, len) = one?;
    let small = |w: &&str| {
        AROUND.contains(w)
            || ALSO.contains(w)
            || is_space(w)
            || number(w).is_some()
            || [
                "dock", "taskbar", "launcher", "topbar", "panel", "clock", "time", "task", "top",
            ]
            .contains(w)
    };
    if !low[..at].iter().chain(&low[at + len..]).all(small) {
        return None;
    }
    let hides = [
        "hide",
        "auto",
        "autohide",
        "auto-hide",
        "remove",
        "off",
        "no",
        "without",
        "hidden",
        "away",
        "rid",
        "don't",
        "dont",
    ];
    Some((piece, low[..at].iter().any(|w| hides.contains(w))))
}

/// Reads "keep an empty desktop ready" and "I don't want an extra empty desktop
/// at the end". Returns whether one should be kept. To close the ones that are
/// empty now is something else and gives None.
fn keeps_one_ready(low: &[&str]) -> Option<bool> {
    const NOT: &[&str] = &["don't", "dont", "never", "not", "no", "stop", "without"];
    const PART: &[&str] = &[
        "keep", "keeping", "ready", "empty", "spare", "extra", "always", "at", "end", "more",
        "last", "show", "showing", "have", "ubuntu's",
    ];
    let has = |any: &[&str]| low.iter().any(|w| any.contains(w));
    let one = has(&["desktop", "workspace"]) && has(&["empty", "spare"]);
    let lasting = has(&["keep", "keeping", "always", "never"]);
    let fits = |w: &&str| NOT.contains(w) || PART.contains(w) || AROUND.contains(w) || is_space(w);
    (one && lasting && low.iter().all(fits)).then(|| !has(NOT))
}

/// Reads "always take me there when you open something on another desktop".
/// Returns whether they want to go along from now on, or None if it is no such
/// rule.
fn follows(low: &[&str]) -> Option<bool> {
    let has = |any: &[&str]| low.iter().any(|w| any.contains(w));
    let lasting = has(&["always", "never", "from", "whenever", "when"]);
    let about = has(&["open", "opens", "opening", "make", "create"]);
    if !lasting || !about {
        return None;
    }
    let goes = has(&["take", "bring", "follow", "switch", "go", "jump"]);
    let not = has(&["don't", "dont", "never", "not", "stop"]);
    let stays = has(&["stay", "keep", "leave"]) && has(&["here", "where", "me"]);
    const PART: &[&str] = &[
        "always",
        "never",
        "from",
        "on",
        "now",
        "whenever",
        "when",
        "open",
        "opens",
        "opening",
        "make",
        "create",
        "take",
        "bring",
        "follow",
        "switch",
        "go",
        "jump",
        "don't",
        "dont",
        "not",
        "stop",
        "stay",
        "keep",
        "leave",
        "here",
        "where",
        "me",
        "there",
        "something",
        "anything",
        "things",
        "apps",
        "app",
        "another",
        "other",
        "desktop",
        "desktops",
        "workspace",
        "a",
        "an",
        "the",
        "you",
        "i",
        "i'm",
        "am",
        "to",
        "it",
        "along",
        "with",
        "please",
        "different",
        "new",
        "one",
        "that",
        "for",
        "in",
        "just",
        "elsewhere",
        "somewhere",
        "else",
    ];
    let all = low.iter().all(|w| PART.contains(w));
    ((goes || stays) && all).then_some(goes && !not || stays && not)
}

/// Reads a question about the desktops: "what desktops do I have?", "what's on
/// desktop 2?", "which desktop is firefox on?". None if it is no question that
/// can be answered here.
fn asked(low: &[&str], known: &[String]) -> Option<Deed> {
    const ASKS: &[&str] = &[
        "what",
        "what's",
        "whats",
        "which",
        "list",
        "show",
        "see",
        "tell",
        "give",
        "name",
        "names",
        "overview",
        "all",
        "each",
        "every",
        "called",
        "currently",
        "got",
        "about",
        "many",
        "display",
        "view",
        "them",
        "their",
        "of",
        "everything",
        "open",
        "running",
        "apps",
        "windows",
        "app",
        "window",
        "anything",
        "something",
        "things",
        "stuff",
        "present",
        "exist",
        "where",
    ];
    let first = low.iter().find(|w| {
        ![
            "please", "can", "could", "you", "hey", "paco", "ok", "okay", "would", "will", "me",
            "just", "on", "in", "and", "so",
        ]
        .contains(w)
    })?;
    let has = |any: &[&str]| low.iter().any(|w| any.contains(w));
    let plural = has(&["desktops", "workspaces", "desks"]) || has(&["each", "every"]);
    let asks = [
        "what", "what's", "whats", "which", "list", "show", "see", "tell", "give", "is", "are",
        "i", "where", "where's", "display", "view", "name",
    ]
    .contains(first)
        || low.len() <= 3;
    if !asks {
        return None;
    }
    let left = |words: &[&str]| words.iter().all(|w| AROUND.contains(w) || ASKS.contains(w));
    let rests = |w: &&str| !is_space(w);
    let rest: Vec<&str> = low.iter().copied().filter(rests).collect();
    let numbered = (0..low.len()).find_map(|at| {
        which_at(&low[at..], known)
            .filter(|(which, _)| !matches!(which, Which::Unsaid | Which::That | Which::New))
            .map(|(which, len)| (at, which, len))
    });
    // "How many" has an answer of its own.
    if plural && numbered.is_none() && left(&rest) && !has(&["many"]) {
        return Some(Deed::List);
    }
    // "Which desktop is firefox on", "where's firefox, on which desktop"
    let which = low.iter().position(|w| ["which", "what"].contains(w));
    if let Some(at) = which.filter(|at| low.get(at + 1).is_some_and(|w| is_space(w))) {
        let what: Vec<&str> = [&low[..at], &low[at + 2..]]
            .concat()
            .into_iter()
            .filter(|w| !AROUND.contains(w) && !ASKS.contains(w) && !["has", "did"].contains(w))
            .collect();
        let verb = low
            .get(at + 2)
            .is_some_and(|w| ["is", "has", "are", "did"].contains(w))
            || low.contains(&"where")
            || low.contains(&"where's");
        if verb && (1..=3).contains(&what.len()) {
            return Some(Deed::WhereIs(what.join(" ")));
        }
    }
    let (at, which, len) = numbered?;
    let rest = [&low[..at], &low[at + len..]].concat();
    let about_content = has(&[
        "what",
        "what's",
        "whats",
        "anything",
        "something",
        "apps",
        "windows",
        "everything",
        "stuff",
        "things",
    ]);
    (about_content && left(&rest) && has(&["on", "in"])).then_some(Deed::WhatIsOn(which))
}

/// Reads a wish to name a desktop, such as "rename desktop 3 to garden". If no
/// new name is given, the Deed holds None for it. Returns None if it is about
/// something else.
fn renamed(words: &Words, known: &[String]) -> Option<Deed> {
    let low = words.low();
    let verb = low.iter().position(|w| {
        [
            "rename", "call", "name", "label", "relabel", "title", "retitle", "called", "named",
        ]
        .contains(w)
    })?;
    // "Make a new one and call it school" is about making it.
    let news = ["new", "another", "extra", "create", "add"];
    if low[..verb].iter().any(|w| news.contains(w)) {
        return None;
    }
    let passive = ["called", "named"].contains(&low[verb]);
    // "Desktop 2 should be called school", "I want desktop 2 called school"
    let behind = |from: usize| -> Option<(Which, usize)> {
        (from..low.len()).find_map(|at| {
            which_at(&low[at..], known)
                .filter(|_| nothing_left(&low[from..at]))
                .map(|(which, len)| (which, at + len))
        })
    };
    if passive {
        let small: &[&str] = &["should", "be", "to", "is", "gets", "get"];
        let (which, end) = (0..verb).find_map(|at| {
            which_at(&low[at..verb], known)
                .filter(|(_, len)| low[at + len..verb].iter().all(|w| small.contains(w)))
                .filter(|_| nothing_left(&low[..at]))
                .map(|(which, len)| (which, at + len))
        })?;
        let wishes = low[..verb]
            .iter()
            .any(|w| ["want", "should", "like", "need"].contains(w));
        return (wishes && end <= verb)
            .then(|| words.typed(verb + 1))
            .flatten()
            .map(|name| Deed::Rename(which, Some(name)));
    }
    // "Change the name of desktop 2 to school", "give desktop 2 the name school"
    let turned = verb > 0 && low[verb] == "name";
    if turned
        && !low[..verb]
            .iter()
            .all(|w| AROUND.contains(w) || ["change", "set", "give", "edit", "make"].contains(w))
    {
        let (which, end) = (0..verb)
            .find_map(|at| which_at(&low[at..verb], known).map(|(which, len)| (which, at + len)))?;
        let gives = low[..verb]
            .iter()
            .any(|w| ["give", "set", "change"].contains(w));
        let rest = low[end..verb]
            .iter()
            .all(|w| ["the", "a", "'s"].contains(w));
        let to = low
            .get(verb + 1)
            .is_some_and(|w| ["to", "as", "into"].contains(w));
        return (gives && rest)
            .then(|| words.typed(verb + 1 + usize::from(to)))
            .flatten()
            .map(|name| Deed::Rename(which, Some(name)));
    }
    if !turned && !nothing_left(&low[..verb]) {
        return None;
    }
    let (which, end) = behind(verb + 1)?;
    // "Name this" alone could be about anything.
    let about = low.iter().any(|w| is_space(w)) || matches!(which, Which::Named(_) | Which::That);
    if !about {
        return None;
    }
    let mut from = end;
    while low
        .get(from)
        .is_some_and(|w| ["to", "as", "into", "be"].contains(w))
    {
        from += 1;
    }
    let polite = nothing_left(low.get(from..).unwrap_or_default()) && from == end;
    match words.typed(from).filter(|_| !polite) {
        Some(name) => Some(Deed::Rename(which, Some(name))),
        None => (low[verb] != "call").then_some(Deed::Rename(which, None)),
    }
}

/// Reads which part of the screen a window gets, and takes the words of that
/// out: "on the left half", "full screen". None if nothing was said about it.
fn half_in(words: &mut Words) -> Option<Half> {
    let found = {
        let low = words.low();
        (0..low.len()).find_map(|at| {
            let half = match low[at] {
                "left" => Half::Left,
                "right" => Half::Right,
                "maximized" | "maximised" | "fullscreen" => return Some((at, at + 1, Half::Whole)),
                "full"
                    if low
                        .get(at + 1)
                        .is_some_and(|w| ["screen", "size"].contains(w)) =>
                {
                    return Some((at, at + 2, Half::Whole))
                }
                _ => return None,
            };
            let mut from = at;
            while from > 0
                && ["on", "in", "to", "the", "at", "its", "using"].contains(&low[from - 1])
            {
                from -= 1;
            }
            let side = low
                .get(at + 1)
                .is_some_and(|w| ["half", "side"].contains(w));
            (from < at || side).then_some((from, at + 1 + usize::from(side), half))
        })
    };
    let (from, to, half) = found?;
    let of = words.0.get(to).is_some_and(|w| w.low == "of");
    let rest = words.without(from, to + usize::from(of));
    // "Open files on the left desktop" names a desktop.
    if words.0.get(to).is_some_and(|w| is_space(&w.low)) && !of {
        let numbered = words
            .0
            .get(to + 1)
            .is_some_and(|w| number(&w.low).is_some());
        if !numbered {
            return None;
        }
    }
    *words = rest;
    // "Of desktop 2" is on it.
    if of {
        words.0.insert(
            from,
            Word {
                low: "on".into(),
                typed: "on".into(),
            },
        );
    }
    Some(half)
}

/// Returns what it goes beside in "next to files", and takes those words out.
/// None if nothing like that was said.
fn beside_in(words: &mut Words, known: &[String]) -> Option<String> {
    let (from, to, name) = {
        let low = words.low();
        let (from, start) = (0..low.len()).find_map(|at| match (low[at], low.get(at + 1)) {
            ("next", Some(&"to")) => Some((at, at + 2)),
            ("beside" | "alongside", Some(_)) => Some((at, at + 1)),
            _ => None,
        })?;
        let ends = |at: &usize| {
            let leads = ["on", "in", "over", "at", "and", "please"].contains(&low[*at]);
            leads || which_at(&low[*at..], known).is_some_and(|(w, _)| w != Which::Unsaid)
        };
        let to = (start..low.len()).find(ends).unwrap_or(low.len());
        let name: Vec<&str> = low[start..to]
            .iter()
            .copied()
            .filter(|w| !["the", "my", "a", "app", "window"].contains(w))
            .collect();
        let fine = (1..=3).contains(&name.len()) && !name.iter().any(|w| is_space(w));
        fine.then(|| (from, to, name.join(" ")))?
    };
    *words = words.without(from, to);
    Some(name)
}

/// Returns whether "side by side" was said, and takes it out.
fn side_by_side(words: &mut Words) -> bool {
    let at = words
        .low()
        .windows(3)
        .position(|w| w == ["side", "by", "side"]);
    if let Some(at) = at {
        *words = words.without(at, at + 3);
    }
    at.is_some()
}

/// Reads a wish to open something on a desktop: "open firefox on desktop 2",
/// "on desktop 2 I want files and the calendar".
///
/// `go` is what they said about going there. Returns None if there is no
/// desktop, nothing to open, or more in the sentence than that.
fn open_on(words: &Words, known: &[String], go: Option<bool>) -> Option<Deed> {
    const OPENS: &[&str] = &[
        "open", "launch", "start", "run", "load", "show", "fire", "bring", "pull", "get", "put",
        "want", "need", "have", "give", "like", "use", "opened", "place", "play",
    ];
    let mut words = words.clone();
    let beside = beside_in(&mut words, known);
    let half = match beside.is_some() || side_by_side(&mut words) {
        true => Some(Half::Split),
        false => half_in(&mut words),
    };
    let low = words.low();
    let (at, on, len) = low.iter().enumerate().find_map(|(at, word)| {
        let after = &low[at + 1..];
        let leads = ["on", "in", "into", "onto", "at", "to", "over"].contains(word);
        let (which, len) = leads.then(|| which_at(after, known)).flatten()?;
        let fine = !matches!(which, Which::Unsaid | Which::That | Which::Here);
        fine.then_some((at, which, len + 1))
    })?;
    let (before, after) = (&low[..at], &low[at + len..]);
    let opens_it = |w: &&str| OPENS.contains(w);
    // What goes there: behind the verb, before or after the place.
    let (said, from) = match before.iter().position(opens_it) {
        Some(verb) if nothing_left(&before[..verb]) => (&before[verb + 1..], verb + 1),
        // "Go to desktop 2 and open firefox"
        _ if before
            .iter()
            .all(|w| AROUND.contains(w) || ["switch", "head", "jump"].contains(w)) =>
        {
            let verb = after.iter().position(opens_it)?;
            if !nothing_left(&after[..verb]) {
                return None;
            }
            (&after[verb + 1..], at + len + verb + 1)
        }
        _ => return None,
    };
    let is_before = from < at;
    if is_before && !nothing_left(after) {
        return None;
    }
    // "Bring up", "fire up"
    let said: Vec<&str> = said.iter().copied().skip_while(|w| *w == "up").collect();
    // "Move to desktop 2" is about them, "put this there" about a window.
    let not_a_thing = [
        "this",
        "that",
        "it",
        "window",
        "windows",
        "icon",
        "icons",
        "dock",
        "bar",
        "clock",
        "wallpaper",
        "background",
        "picture",
        "file",
        "files'",
        "desktop",
        "yourself",
        "you",
    ];
    if said.iter().any(|w| not_a_thing.contains(w) || is_space(w)) {
        return None;
    }
    let small = [
        "my", "the", "a", "an", "me", "up", "please", "open", "opened", "to", "there", "over",
        "just",
    ];
    let mut what: Vec<String> = said
        .split(|w| ["and", "&", "plus"].contains(w))
        .map(|one| {
            let one: Vec<&str> = one.iter().copied().filter(|w| !small.contains(w)).collect();
            one.join(" ")
        })
        .filter(|one| !one.is_empty())
        .collect();
    if what.is_empty() {
        return None;
    }
    what.extend(beside);
    let fine = (1..=4).contains(&what.len()) && what.iter().all(|one| one.split(' ').count() <= 4);
    fine.then_some(Deed::Open { what, on, half, go })
}

/// Reads a wish for a new desktop, with its name, its place and how many. `go`
/// is what they said about going there. None if no new one is wanted.
fn made(words: &Words, known: &[String], go: Option<bool>) -> Option<Deed> {
    const MAKES: &[&str] = &[
        "make",
        "create",
        "add",
        "open",
        "start",
        "set",
        "get",
        "give",
        "insert",
        "put",
        "build",
        "spawn",
        "want",
        "need",
        "like",
        "have",
        "new",
        "another",
        "extra",
        "additional",
        "more",
        "fresh",
        "bring",
        "use",
        "place",
        "stick",
    ];
    const NEWS: &[&str] = &[
        "new",
        "another",
        "extra",
        "additional",
        "more",
        "fresh",
        "empty",
        "make",
        "create",
        "add",
        "insert",
        "build",
        "spawn",
        "separate",
    ];
    let mut words = words.clone();
    let mut name = name_in(&mut words);
    if name.is_none() {
        name = made_for(&mut words);
    }
    let spot = spot_in(&mut words, known);
    let low = words.low();
    // "Can I get a desktop between these two" has no "new" in it.
    let a_space = low
        .windows(2)
        .any(|pair| ["a", "an"].contains(&pair[0]) && is_space(pair[1]));
    let gets = low
        .iter()
        .any(|w| ["get", "want", "need", "give", "have", "put"].contains(w));
    if !low.iter().any(|w| NEWS.contains(w)) && !(a_space && gets) {
        return None;
    }
    // "Two new desktops", and never "desktop 2", which is there already. "A new
    // one after desktop 2" is a desktop too.
    let one = || {
        let new = |pair: &[&str]| NEWS.contains(&pair[0]) && pair[1] == "one";
        low.windows(2)
            .position(new)
            .map(|at| at + 1)
            .filter(|_| spot.is_some())
    };
    let space = low.iter().position(|w| is_space(w)).or_else(one)?;
    if low.get(space + 1).is_some_and(|w| number(w).is_some()) {
        return None;
    }
    let count = low[..space]
        .iter()
        .find_map(|w| number(w).filter(|_| *w != "one"));
    let plural = low[space].ends_with('s');
    // "A second desktop" is one more, and "two" is only that with a plural.
    let count = match (count, plural) {
        (Some(n), true) => n.min(5),
        _ => 1,
    };
    let left = low.iter().all(|w| {
        AROUND.contains(w)
            || MAKES.contains(w)
            || NEWS.contains(w)
            || is_space(w)
            || number(w).is_some()
    });
    left.then_some(Deed::Make {
        spot: spot.unwrap_or(Spot::End),
        name,
        count,
        go,
    })
}

/// Reads a wish to close, swap or move desktops. None if it is about something
/// else.
fn changed(words: &Words, known: &[String]) -> Option<Deed> {
    const CLOSES: &[&str] = &[
        "close", "remove", "delete", "kill", "drop", "ditch", "rid", "lose", "shut", "trash",
        "destroy", "scrap",
    ];
    const MOVES: &[&str] = &[
        "move", "put", "shift", "place", "reorder", "slide", "bring", "push",
    ];
    let low = words.low();
    let verb = |any: &[&str]| low.iter().position(|w| any.contains(w));
    if let Some(at) =
        verb(CLOSES).filter(|at| low[..*at].iter().all(|w| AROUND.contains(w) || *w == "get"))
    {
        let rest = &low[at + 1..];
        let has = |any: &[&str]| rest.iter().any(|w| any.contains(w));
        let empty = has(&["empty", "unused"]) && has(&["desktops", "workspaces", "desks", "ones"]);
        let around = |w: &&str| {
            AROUND.contains(w)
                || is_space(w)
                || ["empty", "unused", "all", "any", "down"].contains(w)
        };
        if empty && rest.iter().all(around) {
            return Some(Deed::CloseTheEmpty);
        }
        let (from, which, len) = (0..rest.len())
            .find_map(|at| which_at(&rest[at..], known).map(|(which, len)| (at, which, len)))?;
        let fine = rest[..from]
            .iter()
            .chain(&rest[from + len..])
            .all(|w| AROUND.contains(w) || ["down", "again"].contains(w));
        let about =
            low.iter().any(|w| is_space(w)) || matches!(which, Which::Named(_) | Which::That);
        return (fine && about && which != Which::New).then_some(Deed::Close(which));
    }
    // "I'm done with desktop 3, close it"
    if let Some(at) = verb(CLOSES).filter(|at| {
        let rest = &low[at + 1..];
        rest.iter().any(|w| ["it", "that"].contains(w)) && nothing_left(rest)
    }) {
        const REASON: &[&str] = &[
            "don't", "dont", "anymore", "longer", "more", "not", "done", "finished", "using",
            "use", "get", "through",
        ];
        let found = (0..at).find_map(|from| {
            which_at(&low[from..at], known)
                .filter(|(which, _)| !matches!(which, Which::That | Which::Unsaid | Which::New))
                .map(|(which, len)| (from, which, len))
        });
        if let Some((from, which, len)) = found {
            let mut rest = low[..from].iter().chain(&low[from + len..at]);
            if rest.all(|w| AROUND.contains(w) || REASON.contains(w)) {
                return Some(Deed::Close(which));
            }
        }
    }
    if verb(&["swap", "switch", "trade", "exchange", "flip"]).is_some() {
        let mut found = Vec::new();
        let mut at = 0;
        while at < low.len() {
            match which_at(&low[at..], known) {
                Some((Which::Unsaid, len)) if found.is_empty() => at += len,
                Some((which, len)) => {
                    found.push(which);
                    at += len;
                }
                None if AROUND.contains(&low[at])
                    || [
                        "swap", "switch", "trade", "exchange", "flip", "places", "around", "&",
                    ]
                    .contains(&low[at]) =>
                {
                    at += 1
                }
                None => return None,
            }
        }
        // "Switch from desktop 1 to 2" is about them.
        let together = low.contains(&"and") || low.contains(&"with") || low.contains(&"places");
        if let ([one, two], true) = (&found[..], together) {
            return Some(Deed::Swap(one.clone(), two.clone()));
        }
    }
    let at = verb(MOVES).filter(|at| nothing_left(&low[..*at]))?;
    // "Move desktop 3 to the left" and never "move to desktop 3".
    let (which, len) = which_at(&low[at + 1..], known)?;
    if which == Which::New || which == Which::That && !low.iter().any(|w| is_space(w)) {
        return None;
    }
    let mut rest = Words(words.0[at + 1 + len..].to_vec());
    let spot = spot_in(&mut rest, known);
    let spot = spot.or_else(|| {
        let first = rest.low().contains(&"first");
        let last = rest.low().contains(&"last");
        rest.0
            .retain(|w| !["first", "last"].contains(&w.low.as_str()));
        match (first, last) {
            (true, _) => Some(Spot::Start),
            (_, true) => Some(Spot::End),
            _ => None,
        }
    })?;
    // Beside where it is now, and not beside the one they look at.
    let spot = match spot {
        Spot::LeftOf(Which::Here) => Spot::LeftOf(which.clone()),
        Spot::RightOf(Which::Here) => Spot::RightOf(which.clone()),
        spot => spot,
    };
    nothing_left(&rest.low()).then_some(Deed::Move(which, spot))
}

/// Reads a wish to go to a desktop that they named, or to the one of TalkOS.
/// The ones with a number are known elsewhere, so those give None.
fn goes(low: &[&str], known: &[String]) -> Option<Deed> {
    const GOES: &[&str] = &[
        "go", "switch", "take", "jump", "show", "head", "bring", "open", "move", "change", "back",
        "get", "see", "return", "hop", "visit",
    ];
    let goes = low.iter().any(|w| GOES.contains(w));
    let (at, which, len) = (0..low.len()).find_map(|at| {
        which_at(&low[at..], known)
            .filter(|(which, _)| matches!(which, Which::Named(_) | Which::Yours))
            .map(|(which, len)| (at, which, len))
    })?;
    let rest = [&low[..at], &low[at + len..]].concat();
    let left = rest.iter().all(|w| AROUND.contains(w) || GOES.contains(w));
    (left && (goes || low.iter().any(|w| is_space(w)))).then_some(Deed::Go(which))
}

/// Reads what a desktop is for from now on, and not one thing once: "open web
/// pages on desktop 3", "use desktop 1 for my apps", "make desktop 2 yours".
///
/// Returns the desktop and what it is for: "web", "work" or "paco". No desktop
/// means that the web should have none of its own. None if it is no such rule.
fn meant_for(low: &[&str], known: &[String]) -> Option<(Option<Which>, &'static str)> {
    const WEB: &[&str] = &[
        "web", "browser", "browsers", "browsing", "internet", "pages", "webpages", "websites",
        "sites", "links",
    ];
    const WORK: &[&str] = &[
        "apps",
        "programs",
        "windows",
        "files",
        "pictures",
        "everything",
    ];
    const HIS: &[&str] = &["yours", "yourself", "paco", "talkos", "paco's"];
    const VERBS: &[&str] = &[
        "use",
        "open",
        "opens",
        "put",
        "keep",
        "make",
        "set",
        "show",
        "goes",
        "belong",
        "belongs",
        "reserve",
        "always",
        "from",
        "should",
        "get",
        "gets",
        "into",
        "as",
        "new",
        "any",
        "all",
        "else",
        "other",
        "separate",
        "extra",
        "don't",
        "dont",
        "not",
        "without",
        "dedicated",
        "live",
        "stay",
        "sit",
        "want",
        "page",
        "for",
    ];
    let has = |any: &[&str]| low.iter().any(|w| any.contains(w));
    let role = match (has(WEB), has(WORK), has(HIS)) {
        (true, false, false) => "web",
        // "Web pages with everything else": the web has none of its own.
        (true, true, false) if has(&["with", "same"]) => "",
        (false, true, false) => "work",
        (false, false, true) => "paco",
        _ => return None,
    };
    let known_word = |w: &&str| {
        [AROUND, WEB, WORK, HIS, VERBS, &["with", "same"]]
            .iter()
            .any(|all| all.contains(w))
    };
    let fits = |w: &&str| known_word(w) || is_space(w) || ["give", "its", "their"].contains(w);
    let no = low.first() == Some(&"no") || has(&["don't", "dont", "without", "not"]);
    if role.is_empty() || no && role == "web" {
        return low.iter().all(&fits).then_some((None, "web"));
    }
    // "Give the web its own desktop" is one more of them, for good.
    let one_more = has(&["own", "separate", "dedicated", "extra"])
        && has(&[
            "give", "gets", "get", "should", "want", "use", "keep", "put", "always",
        ]);
    if role == "web" && one_more && !has(&["open"]) && low.iter().all(fits) {
        return Some((Some(Which::New), "web"));
    }
    // A name like "Web" is the thing here as often as the place, so what
    // stands behind "on" counts first.
    let places = (0..low.len()).filter_map(|at| {
        let (which, len) = which_at(&low[at..], known)?;
        let there = !matches!(
            which,
            Which::That | Which::Unsaid | Which::Yours | Which::New
        );
        let named = matches!(which, Which::Named(_));
        let behind = at > 0 && ["on", "to", "in", "onto"].contains(&low[at - 1]);
        let article = at > 1 && ["on", "to", "in"].contains(&low[at - 2]);
        (there && (!named || behind || article || len > 1)).then_some((at, which, len))
    });
    let (at, which, len) = places.min_by_key(|(_, which, _)| matches!(which, Which::Named(_)))?;
    let rest = [&low[..at], &low[at + len..]].concat();
    let has_left = |any: &[&str]| rest.iter().any(|w| any.contains(w));
    let lasting = has_left(&[
        "always", "should", "for", "belong", "belongs", "keep", "use", "from", "reserve", "goes",
        "live", "stay", "yours",
    ]);
    let many = has_left(&[
        "pages", "webpages", "websites", "sites", "links", "apps", "programs",
    ]);
    (rest.iter().all(known_word) && (lasting || many)).then_some((Some(which), role))
}

// ============================================================================
// Public API: What It Refers To
// ============================================================================

/// Returns whether the wish is about "it" or "that one", as in "call it
/// school". That makes sense only right after a desktop was talked about.
pub(super) fn leans_on_the_last(deed: &Deed) -> bool {
    match deed {
        Deed::Rename(which, _) | Deed::Close(which) | Deed::Move(which, _) => *which == Which::That,
        _ => false,
    }
}

/// Finds a desktop that is named by what it is for: "my usual desktop", "the
/// browser's desktop".
///
/// Returns one of "work" and "web", and the places in `text`, in bytes, where
/// those words begin and end. The caller puts the number of the desktop there.
pub(super) fn what_it_is_for(text: &str) -> Option<(&'static str, usize, usize)> {
    const WORK: &[&str] = &[
        "normal", "usual", "regular", "ordinary", "standard", "main", "work", "ubuntu",
    ];
    const WEB: &[&str] = &["web", "browser", "browser's", "internet", "browsing"];
    let low = text.to_lowercase().replace('\u{2019}', "'");
    // The places are measured in the small letters and used in the text as it
    // was typed. That only works when both are equally long.
    if low.len() != text.len() {
        return None;
    }
    let mut words = Vec::new();
    for part in low.split_whitespace() {
        // Each part is a piece of `low`, so the difference of the two addresses
        // is the place where it begins.
        let from = part.as_ptr() as usize - low.as_ptr() as usize;
        let word = part.trim_matches(|c: char| !c.is_alphanumeric());
        let from = from + part.find(word).unwrap_or(0);
        words.push((word, from, from + word.len()));
    }
    let is = |at: usize, any: &[&str]| words.get(at).is_some_and(|(w, _, _)| any.contains(w));
    for (at, &(word, _, to)) in words.iter().enumerate() {
        if !is_space(word) || word.ends_with('s') || at == 0 {
            continue;
        }
        let role = match () {
            () if is(at - 1, WORK) => "work",
            () if is(at - 1, WEB) => "web",
            // "Swap the web and my desktop".
            () if is(at - 1, &["my"]) && is(0, &["swap", "exchange", "trade"]) => "work",
            // "Go back to my desktop". A new one or another one is no such.
            () if at > 1
                && is(at - 1, &["my", "the"])
                && is(at - 2, &["to"])
                && is(
                    0,
                    &[
                        "go", "back", "switch", "return", "take", "bring", "jump", "get",
                    ],
                )
                && at + 1 == words.len() =>
            {
                "work"
            }
            () => continue,
        };
        let article = at > 1 && is(at - 2, &["my", "the"]);
        let (_, from, _) = words[at - 1 - usize::from(article)];
        return Some((role, from, to));
    }
    None
}

/// Reads a sentence without anything that was said or named before. None if it
/// needs that, or if it isn't about desktops.
pub(super) fn on_its_own(text: &str) -> Option<Deed> {
    understand(text, &[]).filter(|deed| !leans_on_the_last(deed))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `text` as someone would mean it who has a desktop School and a
    /// desktop Web.
    fn read(text: &str) -> Option<Deed> {
        understand(text, &["School".to_string(), "Web".to_string()])
    }

    /// Returns the wish for one new desktop at `spot`, as short test data.
    fn make(spot: Spot, name: Option<&str>) -> Option<Deed> {
        Some(Deed::Make {
            spot,
            name: name.map(str::to_string),
            count: 1,
            go: None,
        })
    }

    /// What a desktop is for is told apart from a wish for this one time.
    #[test]
    fn what_a_desktop_is_for() {
        for (said, meant) in [
            (
                "open web pages on desktop 3",
                Some((Some(Which::Number(3)), "web")),
            ),
            (
                "use desktop 1 for the internet",
                Some((Some(Which::Number(1)), "web")),
            ),
            (
                "the browser should always open on desktop 2",
                Some((Some(Which::Number(2)), "web")),
            ),
            (
                "i want my apps on the first desktop",
                Some((Some(Which::First), "work")),
            ),
            (
                "put new windows on school from now on",
                Some((Some(Which::Named("School".into())), "work")),
            ),
            (
                "make desktop 2 yours",
                Some((Some(Which::Number(2)), "paco")),
            ),
            (
                "i don't want a separate desktop for web pages",
                Some((None, "web")),
            ),
            (
                "give the browser its own desktop",
                Some((Some(Which::New), "web")),
            ),
            ("don't give the web its own desktop", Some((None, "web"))),
            (
                "i want my browser on the same desktop as my files",
                Some((None, "web")),
            ),
            (
                "web pages should get a separate desktop",
                Some((Some(Which::New), "web")),
            ),
            (
                "open web pages on the same desktop as everything else",
                Some((None, "web")),
            ),
            // One thing once, or something else.
            ("open firefox on desktop 2", None),
            ("go to desktop 3", None),
            ("go to your desktop", None),
            ("open the web desktop", None),
            ("close desktop 2", None),
            ("make a new desktop for homework", None),
            ("show my apps on desktop 2", None),
            ("are my apps on desktop 2", None),
        ] {
            let found = match read(said) {
                Some(Deed::For(which, role)) => Some((which, role)),
                _ => None,
            };
            assert_eq!(found, meant, "{said}");
        }
    }

    /// A new desktop gets the place, the name and the number that were said.
    #[test]
    fn a_new_one_goes_where_they_say() {
        use Which::*;
        for (said, spot, name) in [
            ("create a new desktop to the left", Spot::LeftOf(Here), None),
            ("make another desktop", Spot::End, None),
            (
                "i want one more workspace on the right",
                Spot::RightOf(Here),
                None,
            ),
            (
                "add a desktop between desktop 1 and 2",
                Spot::Between(Number(1), Number(2)),
                None,
            ),
            (
                "put a new desktop before desktop 1 please",
                Spot::LeftOf(Number(1)),
                None,
            ),
            ("make a desktop for school", Spot::End, Some("School")),
            (
                "could you make a new desktop on the left side and call it Taxes 2026",
                Spot::LeftOf(Here),
                Some("Taxes 2026"),
            ),
            ("new desktop called music", Spot::End, Some("Music")),
            ("add a workspace at the very end", Spot::End, None),
            (
                "insert a desktop to the left of the web desktop",
                Spot::LeftOf(Named("Web".into())),
                None,
            ),
        ] {
            assert_eq!(read(said), make(spot, name), "{said}");
        }
        let go = read("make a new desktop and take me there");
        assert!(
            matches!(go, Some(Deed::Make { go: Some(true), .. })),
            "{go:?}"
        );
        let two = read("give me two more desktops");
        assert!(matches!(two, Some(Deed::Make { count: 2, .. })), "{two:?}");
    }

    /// Listing, naming, closing, moving and the other wishes are each
    /// understood.
    #[test]
    fn what_is_done_with_one() {
        use Which::*;
        let named = |n: &str| Some(n.to_string());
        for (said, deed) in [
            ("list the desktops", Deed::List),
            ("what desktops do i have?", Deed::List),
            ("show me all my desktops", Deed::List),
            ("what's on each desktop", Deed::List),
            ("what's on desktop 2", Deed::WhatIsOn(Number(2))),
            (
                "which desktop is firefox on",
                Deed::WhereIs("firefox".into()),
            ),
            (
                "rename desktop 3 to garden",
                Deed::Rename(Number(3), named("Garden")),
            ),
            ("rename this desktop", Deed::Rename(Here, None)),
            (
                "call this desktop work stuff",
                Deed::Rename(Here, named("Work stuff")),
            ),
            ("call it garden", Deed::Rename(That, named("Garden"))),
            (
                "change the name of desktop 2 to garden",
                Deed::Rename(Number(2), named("Garden")),
            ),
            (
                "desktop 2 should be called garden",
                Deed::Rename(Number(2), named("Garden")),
            ),
            ("close desktop 3", Deed::Close(Number(3))),
            (
                "get rid of the school desktop",
                Deed::Close(Named("School".into())),
            ),
            ("delete this workspace", Deed::Close(Here)),
            ("close the empty desktops", Deed::CloseTheEmpty),
            ("keep an empty desktop ready", Deed::Spare(true)),
            ("don't keep an empty desktop ready", Deed::Spare(false)),
            (
                "swap desktop 1 and desktop 2",
                Deed::Swap(Number(1), Number(2)),
            ),
            (
                "move desktop 3 to the left of desktop 1",
                Deed::Move(Number(3), Spot::LeftOf(Number(1))),
            ),
            (
                "move this desktop to the left",
                Deed::Move(Here, Spot::LeftOf(Here)),
            ),
            ("hide the dock on desktop 1", Deed::Piece("dock", true)),
            (
                "can you auto hide dock on desktop 1, but not on any other desktop?",
                Deed::Piece("dock", true),
            ),
            (
                "show the clock only on the second desktop",
                Deed::Piece("clock", false),
            ),
            ("go to school", Deed::Go(Named("School".into()))),
            ("take me to the web desktop", Deed::Go(Named("Web".into()))),
            (
                "always take me there when you open something on another desktop",
                Deed::Follow(true),
            ),
            (
                "don't switch when you open something on another desktop from now on",
                Deed::Follow(false),
            ),
        ] {
            assert_eq!(read(said), Some(deed), "{said}");
        }
    }

    /// What opens, where, and on which half of the screen is read from the
    /// sentence.
    #[test]
    fn something_opens_on_one() {
        let open = |what: &[&str], on: Which, half: Option<Half>| {
            Some(Deed::Open {
                what: what.iter().map(|w| w.to_string()).collect(),
                on,
                half,
                go: None,
            })
        };
        use Which::*;
        for (said, want) in [
            (
                "open firefox on desktop 2",
                open(&["firefox"], Number(2), None),
            ),
            (
                "launch the text editor on the other desktop",
                open(&["text editor"], Other, None),
            ),
            (
                "open files and firefox on desktop 3",
                open(&["files", "firefox"], Number(3), None),
            ),
            (
                "open firefox on the left half of desktop 2",
                open(&["firefox"], Number(2), Some(Half::Left)),
            ),
            (
                "open firefox full screen on desktop 2",
                open(&["firefox"], Number(2), Some(Half::Whole)),
            ),
            (
                "open firefox next to files on desktop 2",
                open(&["firefox", "files"], Number(2), Some(Half::Split)),
            ),
            (
                "open firefox on desktop 2 beside the text editor",
                open(&["firefox", "text editor"], Number(2), Some(Half::Split)),
            ),
            (
                "open files and firefox side by side on desktop 2",
                open(&["files", "firefox"], Number(2), Some(Half::Split)),
            ),
            (
                "on desktop 2 open the calculator",
                open(&["calculator"], Number(2), None),
            ),
            (
                "i want firefox on a new desktop",
                open(&["firefox"], New, None),
            ),
            (
                "open my downloads on the school desktop",
                open(&["downloads"], Named("School".into()), None),
            ),
            (
                "open files on the left half of desktop school",
                open(&["files"], Named("School".into()), Some(Half::Left)),
            ),
            (
                "open the calculator on the right half of school",
                open(&["calculator"], Named("School".into()), Some(Half::Right)),
            ),
        ] {
            assert_eq!(read(said), want, "{said}");
        }
    }

    /// Sentences that only mention a desktop are left for others to answer.
    #[test]
    fn the_rest_is_about_something_else() {
        for said in [
            "include the time on the top left of desktop",
            "make a new folder on the desktop",
            "clean up my desktop",
            "how many desktops are there",
            "go to desktop 2",
            "hide the dock",
            "is there another desktop to the right of this one?",
            "how do i make a new desktop",
            "put a picture of a boat on the desktop",
            "change the desktop background",
            "close all the windows on desktop 2",
            "add firefox to the desktop",
            "create a shortcut on my desktop called notes",
            "move firefox to desktop 2",
            "what is a desktop",
            "delete the file on my desktop",
            "rename the photo on my desktop to boat",
            "make the desktop darker",
            "remove the icons from the desktop",
        ] {
            assert_eq!(read(said), None, "{said}");
        }
    }
}

// END OF FILE
