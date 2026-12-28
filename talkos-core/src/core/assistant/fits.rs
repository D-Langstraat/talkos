//! Whether what was picked for a sentence says what the sentence says.
//!
//! A small model that hears "show the time in 24 hour format" may pick "show
//! the clock": the closest thing it knows, with the one word that mattered
//! left out. So before a pick is done, the words that decide are held against
//! it: numbers, colors, and those that belong to another thing I can do with
//! the same subject. When one is missing, the other thing is taken, or it is
//! said what can be done.

use std::collections::BTreeSet;

use super::abilities;
use super::claims;
use super::engine::{Assistant, OnProgress, Session};
use super::everyday::code_of_color;
use super::nearest;
use super::reply::Reply;
use super::sense;
use super::understand::exactly;
use crate::core::desktop::preferences;
use crate::t;

/// Something I can do, and all the words that people have for it.
struct Known {
    request: String,
    words: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Fit {
    Fits,
    /// This one has all of the words that decide.
    Rather(String),
    /// Each has one of them, and no single one has all.
    OneOf(Vec<String>),
    /// Nothing I can do has them. What there is on the same subject.
    Nothing(Vec<String>),
}

/// Words that are in every other request and tell none from another.
const COMMON: &[&str] = &[
    "make", "turn", "set", "put", "show", "change", "use", "switch", "open", "start", "want",
    "need", "like", "have", "give", "get", "let", "do", "go", "take", "see", "look", "my", "me",
    "you", "it", "that", "this", "on", "off", "in", "to", "at", "of", "for", "with", "and", "the",
    "a", "an", "is", "be", "now", "please", "can", "could", "would", "all", "some", "new",
    "format", "thing", "way", "bit", "more", "less", "up", "down", "back", "from", "into", "out",
    "there", "computer", "screen",
];

/// "Hours" and "hour" are one word here.
fn stem(word: &str) -> String {
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    match word.strip_suffix('s') {
        Some(one) if one.len() > 2 && !one.ends_with('s') => one.to_string(),
        _ => word,
    }
}

fn telling(text: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "-,/".contains(c)) {
        let word = stem(word);
        let says = !word.is_empty() && !COMMON.contains(&word.as_str());
        if says && !all.contains(&word) && !(sense::is_filler(&word) && !is_exact(&word)) {
            all.push(word);
        }
    }
    all
}

fn is_color(word: &str) -> bool {
    !["dark", "light"].contains(&word) && code_of_color(word).is_some()
}

/// A number or a color says exactly one thing.
fn is_exact(word: &str) -> bool {
    word.trim_end_matches('%').parse::<f64>().is_ok() || is_color(word)
}

fn known() -> Vec<Known> {
    let words_of = |all: &mut dyn Iterator<Item = &str>| -> BTreeSet<String> {
        all.flat_map(telling).collect()
    };
    let mut all: Vec<Known> = nearest::requests()
        .filter(|request| !request.contains(['{', '[']))
        .map(|request| Known {
            request: request.to_string(),
            words: words_of(&mut nearest::in_any_words(request)),
        })
        .collect();
    all.extend(abilities::requests().map(|request| Known {
        request: request.to_string(),
        words: words_of(&mut std::iter::once(request)),
    }));
    all.extend(
        preferences::every_way()
            .into_iter()
            .map(|(request, words)| Known {
                words: words_of(&mut words.iter().map(String::as_str)),
                request,
            }),
    );
    all
}

/// The request with the color they said in place of its own.
fn with_color(request: &str, color: &str) -> String {
    let words = request
        .split(' ')
        .map(|w| if is_color(w) { color } else { w });
    words.collect::<Vec<_>>().join(" ")
}

pub(super) fn fit(text: &str, request: &str) -> Fit {
    let all = known();
    let has: BTreeSet<String> = telling(request).into_iter().collect();
    match held_against(text, request, &all, has.clone()) {
        Fit::Fits => Fit::Fits,
        _ => {
            // Two requests that do the same share their words.
            let same = exactly(request);
            let mut has = has;
            for other in all.iter().filter(|_| same.is_some()) {
                if exactly(&other.request) == same {
                    has.extend(other.words.iter().cloned());
                }
            }
            held_against(text, request, &all, has)
        }
    }
}

/// Whether they said something that the request has no word for. It may be
/// talk around it, or the very thing they are after.
fn leaves_over(text: &str, request: &str) -> bool {
    let has = every_word_for(request);
    telling(text).iter().any(|word| !has.contains(word))
}

/// Whether a guess has nothing to say about most of what was said: "open the
/// Desktop folder" for a picture of a grass field that should go there. Such
/// a guess isn't worth a question.
pub(super) fn leaves_most(text: &str, request: &str) -> bool {
    let low = text.to_lowercase();
    // What it is for says nothing against it.
    let wish = [" so ", " because ", " since ", " cause "]
        .iter()
        .filter_map(|reason| low.find(reason))
        .min()
        .map_or(low.as_str(), |at| &low[..at]);
    let said = telling(wish);
    if said.len() < 4 {
        return false;
    }
    let has = every_word_for(request);
    let there = said.iter().filter(|word| has.contains(*word)).count();
    // With no word in common it was read in another way, like "the world wide
    // web" for a browser.
    if there == 0 || there * 3 >= said.len() {
        return false;
    }
    !matches!(fit(text, request), Fit::Rather(_) | Fit::OneOf(_))
}

/// "Why do some people have darker skin" and "turn on night light". Who asks
/// why, and names nothing that the guess is about, doesn't want it done.
pub(super) fn only_wonders(text: &str, request: &str) -> bool {
    let low = text.trim_start().to_lowercase();
    let wonders = ["why ", "why's ", "how come ", "what causes ", "what makes "];
    if !wonders.iter().any(|start| low.starts_with(start)) {
        return false;
    }
    // "Screen" tells little, but it does say what this is about.
    let words = |text: &str| -> BTreeSet<String> {
        let long = text.split_whitespace().map(stem);
        let long = long.filter(|word| word.chars().count() > 4);
        long.chain(telling(text)).collect()
    };
    words(text).is_disjoint(&words(request))
}

/// The words of a request, and of those that do the same.
fn every_word_for(request: &str) -> BTreeSet<String> {
    let mut has: BTreeSet<String> = telling(request).into_iter().collect();
    let same = exactly(request);
    for known in known() {
        if known.request.eq_ignore_ascii_case(request)
            || same.is_some() && exactly(&known.request) == same
        {
            has.extend(known.words);
        }
    }
    has
}

/// "Open the wallpaper settings"
fn is_a_page(request: &str) -> bool {
    request.starts_with("open ") && request.ends_with("settings")
}

fn held_against(text: &str, request: &str, all: &[Known], mut has: BTreeSet<String>) -> Fit {
    let said = telling(text);
    for known in all
        .iter()
        .filter(|k| k.request.eq_ignore_ascii_case(request))
    {
        has.extend(known.words.iter().cloned());
    }
    // What it is about, in the words of the pick: they may have said "the
    // time" for the clock.
    let mut subject: Vec<String> = telling(request);
    subject.extend(said.iter().filter(|w| has.contains(*w)).cloned());
    subject.retain(|w| !is_exact(w));
    let shares = |k: &&Known| subject.iter().any(|w| k.words.contains(w));
    let near: Vec<&Known> = all.iter().filter(shares).collect();
    // A request with a color in it takes any.
    let holds = |k: &Known, word: &String| {
        k.words.contains(word) || is_color(word) && k.words.iter().any(|w| is_color(w))
    };
    let decides: Vec<&String> = said
        .iter()
        .filter(|word| !has.contains(*word))
        .filter(|word| match is_exact(word) {
            // "5 minutes" beside something that has no number in it is talk.
            true => near.iter().any(|k| holds(k, word)),
            // Any other word only when one request has all that was said.
            false => near.iter().any(|k| said.iter().all(|w| holds(k, w))),
        })
        .collect();
    if decides.is_empty() {
        return Fit::Fits;
    }
    let colors: Vec<&String> = decides.iter().copied().filter(|w| is_color(w)).collect();
    let best = near
        .iter()
        .filter(|k| decides.iter().all(|word| holds(k, word)))
        .max_by_key(|k| {
            let same = said.iter().filter(|w| holds(k, w)).count();
            (same, std::cmp::Reverse(k.request.len()))
        });
    match (best, colors.as_slice()) {
        (Some(best), []) => Fit::Rather(best.request.clone()),
        (Some(best), [one]) => Fit::Rather(with_color(&best.request, one)),
        (Some(best), many) => Fit::OneOf(
            many.iter()
                .map(|one| with_color(&best.request, one))
                .collect(),
        ),
        (None, _) => {
            let mut there: Vec<(usize, &str)> = near
                .iter()
                .map(|k| {
                    (
                        said.iter().filter(|w| holds(k, w)).count(),
                        k.request.as_str(),
                    )
                })
                .collect();
            there.sort_by_key(|(same, _)| std::cmp::Reverse(*same));
            let mut offers: Vec<String> = Vec::new();
            for (_, request) in there {
                if offers.len() < 3 && !offers.iter().any(|o| o == request) {
                    offers.push(request.to_string());
                }
            }
            Fit::Nothing(offers)
        }
    }
}

/// Whether they want something the way it was before: "switch back to", "the
/// old way again", "normal again".
fn wants_it_back(text: &str) -> bool {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    // "Stretches for my back", "the back of the house".
    let owned = ["my", "your", "his", "her", "their", "our", "the", "a"];
    let is_a_thing = |i: usize| words[i] == "back" && i > 0 && owned.contains(&words[i - 1]);
    let words: Vec<&str> = (0..words.len())
        .filter(|&i| !is_a_thing(i))
        .map(|i| words[i])
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let returns = has(&[
        "back", "return", "revert", "restore", "again", "before", "previous",
    ]);
    let the_old = has(&[
        "normal", "regular", "usual", "old", "original", "default", "was", "used",
    ]);
    let not_one = [
        "back up",
        "backup",
        "play",
        "come back",
        "call back",
        "get back to me",
    ];
    let asks = low.trim_end().ends_with('?')
        || [
            "what", "why", "how", "when", "who", "where", "did", "is", "was", "tell",
        ]
        .contains(&words.first().copied().unwrap_or_default());
    words.len() <= 14
        && !asks
        && !not_one.iter().any(|other| low.contains(other))
        && (returns && (the_old || has(&["back", "revert", "restore", "return"]))
            || the_old && has(&["want", "make", "put", "go", "switch", "use", "give"]))
}

/// How many of the last changes "back" can be about.
const LAST_FEW: usize = 4;

impl Assistant {
    /// "Switch back to regular time" right after the clock was changed: that
    /// change is what they mean, before anything that only sounds like it.
    pub(super) fn back_to_before(&mut self, session: &mut Session, text: &str) -> Option<Reply> {
        if session.pending.is_some() || !wants_it_back(text) {
            return None;
        }
        // "Put both bubbles back" says itself what there should be, whatever
        // was changed last.
        if super::dress::is_about_bubbles(text) {
            return None;
        }
        let lately = chrono::Local::now() - chrono::Duration::minutes(30);
        let last: Vec<(String, String)> = self
            .parts
            .undo
            .all()
            .iter()
            .rev()
            .filter(|change| !change.undone && !change.own_code && change.when > lately)
            .take(LAST_FEW)
            .map(|change| (change.about.clone(), change.asked.clone()))
            .collect();
        const OF_GOING_BACK: &[&str] = &[
            "normal", "regular", "usual", "old", "original", "default", "wa", "was", "used",
            "return", "revert", "restore", "again", "before", "previou", "previous", "version",
        ];
        let said: Vec<String> = text
            .split(|c: char| !(c.is_alphanumeric() || c == '\''))
            .map(stem)
            .filter(|w| !w.is_empty() && !OF_GOING_BACK.contains(&w.as_str()))
            .collect();
        // The words for what each change was about: its own, and all that
        // people call that setting.
        let ways = preferences::every_way();
        let about = |(about, asked): &(String, String)| -> BTreeSet<String> {
            let mut words: BTreeSet<String> = [about.as_str(), asked.as_str()]
                .iter()
                .flat_map(|t| t.split_whitespace())
                .map(stem)
                .collect();
            let own = preferences::names_of(about);
            words.extend(own.iter().flat_map(|n| n.split_whitespace()).map(stem));
            for (request, names) in &ways {
                if request.eq_ignore_ascii_case(asked) {
                    words.extend(names.iter().flat_map(|n| n.split_whitespace()).map(stem));
                }
            }
            words.retain(|w| !COMMON.contains(&w.as_str()) && !w.is_empty());
            words
        };
        let subject: Vec<&String> = said
            .iter()
            .filter(|w| !COMMON.contains(&w.as_str()))
            .collect();
        if subject.is_empty() {
            return None;
        }
        let (what, _) = last.iter().find(|change| {
            let words = about(change);
            subject.iter().any(|w| words.contains(*w))
        })?;
        let what = what.clone();
        self.log("INFO", &format!("back to before: {what}"));
        Some(self.do_put_back(1, Some(&what)))
    }

    /// What to do in place of a guess that leaves out a word that decides:
    /// the other thing I can do, or a word about what I can.
    pub(super) fn better_than(
        &mut self,
        session: &mut Session,
        text: &str,
        guess: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let mut fit = fit(text, guess);
        // A page to look for it themselves is the last thing to offer, and no
        // answer to "make it look like my old computer".
        if fit == Fit::Fits && is_a_page(guess) && claims::wants_a_change(text) {
            fit = Fit::Nothing(self.instead_of_a_page(text, guess));
        }
        if fit != Fit::Fits {
            self.log("INFO", &format!("not \"{guess}\", it leaves words out"));
        }
        let request = match fit {
            Fit::Rather(request) => request,
            Fit::Fits => return self.ask_when_it_says_less(text, guess),
            _ => return self.instead_of_a_wrong_pick(fit),
        };
        if self.learned.is_known_wrong(text, &request) || !self.knows(&request) {
            return None;
        }
        if sense::writes(&request) {
            return Some(
                Reply::ask_back(t!("meant.did_you_mean", request = request))
                    .choice(t!("meant.yes_do_that"), request)
                    .choice(t!("reply.no"), "no"),
            );
        }
        let reply = self.as_mended(session, &request, progress);
        self.note_what_it_meant(text, &request, &reply);
        Some(reply)
    }

    /// What I can do on the subject myself, and the page after that.
    fn instead_of_a_page(&mut self, text: &str, page: &str) -> Vec<String> {
        let said = telling(text);
        let mut own: Vec<(usize, String)> = known()
            .into_iter()
            .filter(|k| !is_a_page(&k.request))
            .map(|k| {
                let same = said.iter().filter(|w| k.words.contains(*w)).count();
                (same, k.request)
            })
            .filter(|(same, _)| *same > 0)
            .collect();
        own.sort_by_key(|(same, request)| (std::cmp::Reverse(*same), request.len()));
        let next = self.next_best.take().filter(|next| !is_a_page(next));
        let mut offers: Vec<String> = Vec::new();
        for request in next.into_iter().chain(own.into_iter().map(|(_, r)| r)) {
            if offers.len() < 2 && !offers.contains(&request) && self.knows(&request) {
                offers.push(request);
            }
        }
        offers.push(page.to_string());
        offers
    }

    /// "The clock should tick along with the seconds" says more than "show the
    /// clock" does. Which words matter is for the model to say, and when the
    /// two aren't the same, the person is asked first.
    fn ask_when_it_says_less(&mut self, text: &str, guess: &str) -> Option<Reply> {
        let first = guess.split_whitespace().next().unwrap_or_default();
        let only_opens = ["open", "find", "search", "play", "look", "where"].contains(&first);
        if only_opens || nearest::only_looks(guess) || !leaves_over(text, guess) {
            return None;
        }
        let ask = t!("fits.the_same", said = text, request = guess);
        let says = self.brain.in_short(&ask)?.trim().to_lowercase();
        if !says.starts_with("no") {
            return None;
        }
        self.log("INFO", &format!("asking first, \"{guess}\" says less"));
        self.offered = Some((text.to_string(), guess.to_string()));
        Some(
            Reply::ask_back(t!("engine.did_you_mean_2", request = guess))
                .choice(t!("engine.yes_do_that"), guess)
                .choice(t!("reply.no"), "no"),
        )
    }

    /// What to say in place of doing a pick that leaves out what decides.
    pub(super) fn instead_of_a_wrong_pick(&self, fit: Fit) -> Option<Reply> {
        let (text, offers) = match fit {
            Fit::OneOf(offers) => (t!("fits.only_one"), offers),
            Fit::Nothing(offers) => (t!("fits.not_that"), offers),
            _ => return None,
        };
        let reply = offers
            .into_iter()
            .fold(Reply::ask_back(text), |reply, one| {
                reply.choice(one.clone(), one)
            });
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_only_wonders_wants_nothing_changed() {
        assert!(only_wonders(
            "why do some people have darker skin",
            "turn on night light"
        ));
        assert!(!only_wonders(
            "why is the screen so dark",
            "make the screen brighter"
        ));
        assert!(!only_wonders("darken everything", "dark mode"));
    }

    #[test]
    fn the_word_that_decides_is_never_left_out() {
        for (said, picked, rather) in [
            ("have the clock count 24 hours", "show the clock", "24"),
            ("tell me the time with 24 hours", "show the clock", "24"),
            (
                "make the clock purple",
                "show the clock",
                "make the clock purple",
            ),
            ("put the dock on the left", "show the dock", "left"),
            (
                "i want the weekday on the clock",
                "show the clock",
                "weekday",
            ),
        ] {
            match fit(said, picked) {
                Fit::Rather(request) => assert!(request.contains(rather), "{said}: {request}"),
                other => panic!("{said}: {other:?}"),
            }
        }
        let both = fit("paint the clock blue and orange", "show the clock");
        let each = ["make the clock blue", "make the clock orange"];
        assert_eq!(both, Fit::OneOf(each.map(str::to_string).to_vec()));
    }

    #[test]
    fn a_good_pick_stays() {
        for (said, picked) in [
            ("where did the clock go, i want it", "show the clock"),
            ("my ears hurt, it's so loud", "make the volume quieter"),
            (
                "i can barely read these tiny letters",
                "make the text bigger",
            ),
            ("the lamp of this thing blinds me", "make the screen darker"),
            ("get that row of icons away", "hide the dock"),
            ("no more wireless", "turn wifi off"),
            ("lock up, i'm going for lunch at 12", "lock the screen"),
            ("take the clock away", "hide the clock"),
        ] {
            assert_eq!(fit(said, picked), Fit::Fits, "{said}");
        }
    }
}
