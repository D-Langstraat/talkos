//! When to ask, and what.
//!
//! A question is how he learns: asked once, with a guess in it and with
//! buttons, and the answer is kept with their own words, a no as well. Whether
//! to ask is decided in [`super::ambiguity`] and nowhere else. This is what it
//! has to know for that, and how the question is put.

use super::ambiguity::{self, Area, Case, Decision, Gap};
use super::brain::{Carries, Question, Task};
use super::engine::{is_about_the_computer, might_be_an_order, Assistant};
use super::everyday::{self, Everyday};
use super::front::is_small;
use super::intent::{FileChange, Intent};
use super::learned::Way;
use super::places;
use super::reading;
use super::reply::Reply;
use super::sense;
use super::slips;
use super::understand::exactly;
use crate::core::ai_router::LlmChatMessage;
use crate::core::desktop::apps::Found;
use crate::t;

/// As many are offered. More of them is a list to read.
const MOST: usize = 3;

/// What comes after one of these is a thing.
const THIS: &[&str] = &[
    "the", "my", "a", "an", "this", "that", "these", "those", "all", "every", "our", "your",
];

/// What the button for "not that" says for them.
pub(super) const NOT_THAT: &str = "not what I meant";

/// The words of a sentence, small and without what stands around them.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// A word that is in no list, where an order says what to do: "yeet the old
/// letter". What else is said doesn't name a deed either.
fn unknown_deed(text: &str, request: &str) -> Option<String> {
    if !slips::has_their_words() {
        return None;
    }
    // "Could you just" says nothing yet.
    let mut said = words(text).skip_while(|word| sense::is_filler(word) || is_small(word));
    let deed = said.next()?;
    let known = deed.chars().any(|c| !c.is_alphabetic())
        || deed.chars().count() < 3
        || slips::in_their_language(&deed)
        || slips::any_everyday_word(&deed)
        || slips::is_a_name(&deed)
        // A slip of the finger isn't a new word.
        || slips::likeliest(text).is_some_and(|text| !words(&text).any(|w| w == deed))
        || words(request).any(|word| word == deed);
    if known {
        return None;
    }
    let rest: Vec<String> = said.collect();
    let something = rest.iter().any(|word| !sense::is_filler(word));
    // "The screen" is what it's done to.
    let a_thing = rest
        .first()
        .is_some_and(|word| THIS.contains(&word.as_str()));
    (something && (a_thing || !might_be_an_order(&rest.join(" ")))).then_some(deed)
}

/// These say how an order is written down and name nothing.
const FORM: &[&str] = &[
    "am",
    "pm",
    "percent",
    "folder",
    "file",
    "app",
    "application",
    "program",
    "mode",
    "computer",
    "everything",
];

/// After one of these comes where, when or by what name, and not what to do
/// or what with.
const HOW_EXACTLY: &[&str] = &["in", "on", "at", "by", "called", "named", "for", "until"];

/// "It's too loud" says how things are, and leaves the rest to him.
pub(super) fn only_states(text: &str) -> bool {
    const HOW_IT_IS: &[&str] = &[
        "too",
        "it",
        "it's",
        "its",
        "i",
        "i'm",
        "im",
        "my",
        "the",
        "there",
        "this",
        "that",
        "that's",
        "thats",
        "something",
        "everything",
        "nothing",
        "somebody",
    ];
    const WISHES: &[&str] = &["want", "need", "would", "wish", "like"];
    let mut all = words(text);
    let first = all.next().unwrap_or_default();
    let wishes = all
        .next()
        .is_some_and(|word| WISHES.contains(&word.as_str()));
    HOW_IT_IS.contains(&first.as_str()) && !wishes
}

/// Words for something that was said a moment ago.
const SAID_BEFORE: &[&str] = &[
    "it", "that", "this", "those", "these", "them", "one", "ones", "first", "second", "third",
    "last", "other", "same", "both", "again", "too", "also", "more", "less", "back", "instead",
];

pub(super) fn leans_on_the_last(text: &str) -> bool {
    let all: Vec<String> = words(text).collect();
    let goes_on = all
        .first()
        .is_some_and(|word| ["and", "then", "now", "but"].contains(&word.as_str()));
    goes_on || all.iter().any(|word| SAID_BEFORE.contains(&word.as_str()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Theirs,
    AGuess,
    /// "The" and "please" are nobody's.
    Nobodys,
}

/// "Fwoop the letter" was "delete the letter", so that is what "fwoop" stands
/// for in this sentence too. What they said around it has to be here as well:
/// "grandpa is on the phone" says nothing about "grandpa hung up".
fn says_it_their_way(text: &str, said: &str, meant: &str) -> bool {
    let known: Vec<String> = words(meant).collect();
    let now: Vec<String> = words(text).collect();
    let mut theirs = words(said)
        .filter(|word| !sense::is_filler(word) && !is_small(word) && !known.contains(word))
        .peekable();
    theirs.peek().is_some() && theirs.all(|word| now.contains(&word))
}

/// Every word of an order, and who it is from.
fn who_said(said: &str, request: &str) -> Vec<(String, Whose)> {
    let mended = slips::likeliest(said);
    let said: Vec<String> = words(said)
        .chain(mended.iter().flat_map(|said| words(said)))
        .collect();
    let near = |one: &String, word: &String| {
        let (long, short) = match one.len() > word.len() {
            true => (one.as_str(), word.as_str()),
            false => (word.as_str(), one.as_str()),
        };
        // "Downloads" and "download", "dark" and "darker".
        short.len() > 3 && long.starts_with(short) && long.len() - short.len() <= 2
    };
    words(request)
        .map(|word| {
            let whose =
                if sense::is_filler(&word) || is_small(&word) || FORM.contains(&word.as_str()) {
                    Whose::Nobodys
                } else if said.iter().any(|one| *one == word || near(one, &word)) {
                    Whose::Theirs
                } else {
                    Whose::AGuess
                };
            (word, whose)
        })
        .collect()
}

/// What of an order was filled in by a guess.
fn gap_in(said: &str, request: &str) -> Option<Gap> {
    let all = who_said(said, request);
    let first = all.iter().position(|(_, whose)| *whose == Whose::AGuess)?;
    let exact = |word: &String| HOW_EXACTLY.contains(&word.as_str());
    if !all[..first]
        .iter()
        .any(|(_, whose)| *whose == Whose::Theirs)
    {
        return Some(Gap::Deed);
    }
    // "Make a folder called taxes in Documents": only where is a guess.
    let detail = all[..first].iter().rposition(|(word, _)| exact(word));
    Some(match detail {
        Some(at) if at > 1 => Gap::Detail,
        _ => Gap::Thing,
    })
}

/// "Open my folder", said by him.
fn as_he_asks(request: &str) -> String {
    // "Don't let apps know where I am" is "not let apps know where you are".
    let request = match request.strip_prefix("don't ") {
        Some(rest) => format!("not {rest}"),
        None => request.to_string(),
    };
    let request = request
        .replace(" i am", " you are")
        .replace(" i'm", " you're");
    let words = request.split(' ').map(|word| match word {
        "my" => "your",
        "me" => "you",
        "I" | "i" => "you",
        other => other,
    });
    words.collect::<Vec<_>>().join(" ")
}

/// What an order is about, by what it does.
fn area_of(order: &str) -> Area {
    match exactly(order) {
        Some(Intent::Open(_) | Intent::Windows(_) | Intent::ToWindow(_) | Intent::Play(_)) => {
            Area::Programs
        }
        Some(Intent::Files(_)) => Area::Files,
        _ if matches!(
            everyday::understand(order),
            Some(Everyday::AddToList { .. } | Everyday::OffTheList { .. })
        ) =>
        {
            Area::Other
        }
        _ => Area::Settings,
    }
}

/// Nothing is there yet that it could spoil.
pub(super) fn makes_new(order: &str) -> bool {
    matches!(
        exactly(order),
        Some(Intent::Files(FileChange::MakeFolder { .. }))
    )
}

/// These ask by themselves each time, and say what will be gone.
pub(super) fn goes_for_good(order: &str) -> bool {
    let all_of = |intent: &Intent| match intent {
        Intent::Power(action) => action.needs_confirmation(),
        Intent::Forget(_) => true,
        _ => false,
    };
    places::understand(order) == Some(places::Wish::EmptyTheTrash)
        || match exactly(order) {
            Some(Intent::Several(all)) => all.iter().any(all_of),
            Some(one) => all_of(&one),
            None => false,
        }
}

impl Assistant {
    /// A word of theirs for what to do, that they never explained.
    pub(super) fn new_word_in(&self, text: &str, request: &str) -> Option<String> {
        let deed = unknown_deed(text, request)?;
        let explained = self
            .learned
            .said_like(&deed)
            .iter()
            .any(|(said, _, was)| *was && words(said).any(|word| word == deed));
        (!explained).then_some(deed)
    }

    /// What in the order is a guess: they named neither that thing nor that
    /// deed, here or right before. When the plain rules read the same in their
    /// sentence, it was named well enough.
    pub(super) fn left_open(&self, text: &str, before: &str, request: &str) -> Option<Gap> {
        let took = |said: &str| reading::of(said).map(|reading| reading.took);
        let deed = took(request);
        let as_one = |said: &str| deed.is_some() && took(said) == deed;
        // "Too loud" isn't an order yet, and making one of it is a guess.
        let named = !only_states(text) && as_one(text);
        match named && reading::unused(text, request, &as_one).is_empty() {
            true => None,
            // "Turn it off again" has its thing in the line before, and a word
            // of theirs says what it stood for the last time.
            false => gap_in(text, request).filter(|_| {
                let before = match leans_on_the_last(text) {
                    true => before,
                    false => "",
                };
                let theirs = self.learned.said_like(text).into_iter();
                let theirs = theirs.filter_map(|(said, meant, was)| {
                    (was && says_it_their_way(text, &said, &meant)).then_some(meant)
                });
                let theirs: Vec<String> = theirs.collect();
                gap_in(&[before, text, &theirs.join(" ")].join(" "), request).is_some()
            }),
        }
    }

    /// Whether he does it, says what he picked or asks: [`Case::decide`] on
    /// what is known here. Why is kept for whoever wants to know.
    pub(super) fn decide(&mut self, order: &str, gap: Option<Gap>, taught: bool) -> Decision {
        let area = area_of(order);
        let kind = gap.map(|gap| ambiguity::kind(gap, area));
        let answers = self.learned.questions();
        let answers = answers.iter().find(|one| Some(&one.kind) == kind.as_ref());
        let case = Case {
            for_good: goes_for_good(order),
            taught,
            gap,
            matters: area == Area::Files && !makes_new(order),
            // What went wrong once is asked about again, however often other
            // things of its kind went right.
            yeses: answers
                .map(|one| one.in_a_row)
                .filter(|_| !self.frustrations.went_wrong_with(order)),
        };
        let (decision, reason) = case.decide();
        self.guess_of = kind.filter(|_| decision != Decision::AlwaysAsk);
        self.decided = Some(reason);
        decision
    }

    /// A guess was right, or it wasn't: that counts for the next question of
    /// its kind.
    pub(super) fn the_guess_was(&mut self, right: bool) {
        let Some(kind) = self.guess_of.take().filter(|_| !self.is_private()) else {
            return;
        };
        if let Err(e) = self.learned.answered(&kind, right) {
            self.log("WARN", &format!("an answer wasn't counted: {e}"));
        }
    }

    /// "Open the browser" names a kind of program. Which one that is here is
    /// said in the question.
    pub(super) fn by_its_name(&self, text: &str, request: &str) -> Option<String> {
        let Some(Intent::Open(kind)) = exactly(request) else {
            return None;
        };
        let Found::One(app) = self.app_called(&kind) else {
            return None;
        };
        let named = words(&app.name).any(|word| words(text).any(|said| said == word));
        let mended = slips::likeliest(text);
        let mended = mended
            .is_some_and(|text| words(&app.name).any(|word| words(&text).any(|said| said == word)));
        (!named && !mended).then(|| format!("open {}", app.name))
    }

    /// "Do you want me to open Firefox?", with a way to say it differently. A
    /// yes keeps it, and so does a no.
    pub(super) fn ask_whether(&mut self, said: &str, whole: String) -> Reply {
        self.offered = Some((said.to_string(), whole.clone()));
        let asks = match might_be_an_order(&whole) {
            true => t!("asking.do_you_want", request = as_he_asks(&whole)),
            false => t!("meant.did_you_mean", request = whole),
        };
        Reply::did_you_mean(asks)
            .choice(t!("reply.yes"), whole)
            .choice(t!("reply.no"), "no")
            .choice(t!("asking.something_else"), NOT_THAT)
    }

    /// The same order with the name of the file that it is about, when only
    /// one has these words in its name.
    pub(super) fn with_the_file_in_it(&self, order: &str) -> Option<String> {
        let (deed, about) = match exactly(order)? {
            Intent::Open(about) => ("open", about),
            Intent::Files(FileChange::Trash {
                what, folder: None, ..
            }) => ("delete", what),
            _ => return None,
        };
        let says: Vec<String> = words(&about)
            .filter(|word| word.len() > 2 && !sense::is_filler(word) && !is_small(word))
            .filter(|word| !FORM.contains(&word.as_str()) && word != "about")
            .collect();
        // "Pdf" is what it ends in, and the rest is in its name.
        let mut fits: Option<Vec<std::path::PathBuf>> = None;
        for word in &says {
            let hits = self.files_with_words(word);
            let with: Vec<_> = hits.into_iter().map(|hit| hit.path).collect();
            fits = Some(match fits {
                None if with.is_empty() => continue,
                None => with,
                Some(all) if with.is_empty() => all,
                Some(all) => all.into_iter().filter(|one| with.contains(one)).collect(),
            });
        }
        match &fits?[..] {
            [one] if one.is_file() => {
                let name = one.file_name()?.to_string_lossy();
                Some([deed, &name].join(" "))
            }
            _ => None,
        }
    }

    /// Whether a sentence names something that work can be done on: a part of
    /// this computer, a program or a file.
    pub(super) fn gives_work(&self, text: &str) -> bool {
        const MADE_HERE: &[&str] = &[
            "project", "code", "script", "command", "server", "site", "website", "database",
            "picture", "pictures", "photo", "photos", "image", "images", "video", "videos",
            "music", "song", "songs", "text", "list", "note", "notes", "mail", "backup",
        ];
        let apps = (self.parts.apps)();
        let named = |word: &str| {
            let mut names = apps.iter().flat_map(|app| words(&app.name));
            word.len() > 3 && names.any(|name| name == word)
        };
        is_about_the_computer(text)
            || text
                .chars()
                .any(|c| c.is_ascii_digit() || matches!(c, '/' | '~' | '_'))
            // "Notes.txt", and not the end of a sentence.
            || text
                .split_whitespace()
                .any(|word| word.split_once('.').is_some_and(|(_, end)| !end.is_empty()))
            || words(text).any(|word| {
                MADE_HERE.contains(&word.as_str())
                    || named(&word)
                    || word.len() > 3 && !self.files_with_words(&word).is_empty()
            })
    }

    /// The same in other words, when the model that knows meanings is there.
    fn what_they_said_nearly(&self, text: &str) -> Vec<Way> {
        let model = self.parts.embedder.as_ref();
        let Some(model) = model.filter(|_| self.no_meaning.is_none()) else {
            return Vec::new();
        };
        if self.learned.how_many_ways() == 0 {
            return Vec::new();
        }
        let vector = model.embed(&[text.to_string()]).unwrap_or_default().pop();
        vector.map_or_else(Vec::new, |vector| self.learned.said_nearly(&vector, MOST))
    }

    /// What their words meant before, for the model that reads the next ones.
    pub(super) fn what_their_words_meant(&self, text: &str) -> String {
        let mut like = self.learned.said_like(text);
        if like.len() < MOST {
            let known = |said: &str| like.iter().any(|(one, _, _)| one == said);
            let near = self.what_they_said_nearly(text);
            let near: Vec<_> = near.into_iter().filter(|way| !known(&way.said)).collect();
            like.extend(near.into_iter().map(|way| (way.said, way.meant, way.works)));
        }
        let line = |(said, meant, was): &(String, String, bool)| match was {
            true => t!("asking.meant_before", said = said, meant = meant),
            false => t!("asking.didnt_mean", said = said, meant = meant),
        };
        like.iter().map(|one| line(one) + "\n").collect()
    }

    /// What else they may have wanted, each in words that do it.
    pub(super) fn what_else_it_may_be(&mut self, said: &str, not: &str) -> Vec<String> {
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", super::front::how_to_read()),
                LlmChatMessage::new("user", t!("asking.what_else", said = said, not = not)),
            ],
            max_tokens: Some(70),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let Ok(answer) = self.brain.ask_once(&question, false, &mut |_| {}) else {
            return Vec::new();
        };
        let mut all: Vec<String> = Vec::new();
        for line in answer.text.lines() {
            let line = line.trim_start_matches(|c: char| !c.is_alphabetic());
            let line = line.strip_prefix("do:").unwrap_or(line).trim();
            let again = line.eq_ignore_ascii_case(not)
                || all.iter().any(|one| one.eq_ignore_ascii_case(line))
                || self.learned.is_known_wrong(said, line);
            if again || line.is_empty() || !self.knows(line) || reading::of(line).is_none() {
                continue;
            }
            all.push(line.to_string());
            if all.len() == MOST {
                break;
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_word_for_the_deed_is_asked_about() {
        if !slips::has_their_words() {
            return;
        }
        for (said, request, new) in [
            ("snorfle the old recipes", "delete the old recipes", true),
            (
                "can you snorfle the old recipes",
                "delete the old recipes",
                true,
            ),
            // The name of something, a slip and a word around an order.
            ("open the snorfle folder", "open the snorfle folder", false),
            ("opne the calender", "open the calendar", false),
            ("snorfle the screen", "lock the screen", true),
            ("turn it down snorfle", "volume down", false),
            ("snorfle turn it down", "volume down", false),
            ("snorfle", "open the calendar", false),
            ("hide the old recipes", "delete the old recipes", false),
        ] {
            assert_eq!(unknown_deed(said, request).is_some(), new, "{said}");
        }
    }

    #[test]
    fn a_guess_uses_words_that_they_didnt() {
        for (said, request, guess) in [
            ("open firefox please", "open firefox", None),
            ("opne the calender", "open the calendar", None),
            ("it's so loud in here", "volume down", Some(Gap::Deed)),
            ("open the browser", "open Firefox", Some(Gap::Thing)),
            ("delete the old recipes", "delete the old recipes", None),
            (
                "bin the old recipes",
                "delete the old recipes",
                Some(Gap::Deed),
            ),
            (
                "make a folder called taxes",
                "make a folder called taxes in documents",
                Some(Gap::Detail),
            ),
        ] {
            assert_eq!(gap_in(said, request), guess, "{said}");
        }
        assert!(leans_on_the_last("turn it off") && leans_on_the_last("and off again"));
        assert!(!leans_on_the_last("the party is over") && !leans_on_the_last("its hot"));
        assert!(says_it_their_way(
            "snorfle b.txt",
            "snorfle a.txt",
            "delete a.txt"
        ));
        let grandpa = ("grandpa hung up", "grandpa is on the phone", "volume down");
        assert!(!says_it_their_way(grandpa.0, grandpa.1, grandpa.2));
        assert_eq!(as_he_asks("open my folder"), "open your folder");
    }
}
