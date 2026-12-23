//! What a friend would remember.
//!
//! Lasting facts, such as a name, a birthday or how someone likes their
//! answers, are kept on this computer in words the user can read, correct and
//! delete. Facts are noticed in ordinary talk as well as after "remember that",
//! and noticing one is always said out loud. Recall needs no model.

use serde::{Deserialize, Serialize};

use crate::core::memory::MemoryCache;

const KEY: &str = "assistant.learned";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lesson {
    CallMe(String),
    /// Short answers when true, fuller ones when false.
    Brief(bool),
    /// "When I say music, open Spotify."
    Means {
        word: String,
        app: String,
    },
    /// Anything else, in the user's words: "my sister's name is Ana".
    Note(String),
}

/// A lesson and the day it was learned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    lesson: Lesson,
    since: String,
    /// What it replaced, so that forgetting reaches old versions too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    before: Vec<Lesson>,
}

/// How a fact may be kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Care {
    /// Keep it and say so.
    Keep,
    /// Health, money and the like: ask first.
    Ask,
    /// Passwords and card numbers are never kept.
    Never,
}

impl Lesson {
    /// How it reads back to the user.
    pub fn describe(&self) -> String {
        match self {
            Lesson::CallMe(name) => format!("You go by {name}."),
            Lesson::Brief(true) => "You like short answers.".to_string(),
            Lesson::Brief(false) => "You like fuller answers.".to_string(),
            Lesson::Means { word, app } => format!("When you say {word}, you mean {app}."),
            Lesson::Note(text) => sentence(&to_second_person(text)),
        }
    }

    /// What a note is about: "my sister's name" in "my sister's name is Ana".
    /// A new note about the same thing takes the old one's place.
    fn subject(text: &str) -> Option<String> {
        let lower = text.to_lowercase();
        ["is", "are", "was", "will be", "changed to", "moved to"]
            .iter()
            .filter_map(|verb| lower.find(&format!(" {verb} ")))
            .min()
            .map(|at| {
                lower[..at]
                    .trim_start_matches("my ")
                    .trim_start_matches("the ")
                    .to_string()
            })
    }

    fn replaced_by(&self, new: &Lesson) -> bool {
        match (self, new) {
            (Lesson::CallMe(_), Lesson::CallMe(_)) | (Lesson::Brief(_), Lesson::Brief(_)) => true,
            (Lesson::Means { word: a, .. }, Lesson::Means { word: b, .. }) => a == b,
            (Lesson::Note(a), Lesson::Note(b)) => {
                let subjects = (Self::subject(a), Self::subject(b));
                a.eq_ignore_ascii_case(b)
                    || matches!(subjects, (Some(a), Some(b)) if a == b)
                    // "I live in ..." and "I work at ..." have one answer too.
                    || ["i live in ", "i live at ", "i work at ", "i work for "]
                        .iter()
                        .any(|s| a.to_lowercase().starts_with(s) && b.to_lowercase().starts_with(s))
            }
            _ => false,
        }
    }

    pub fn care(&self) -> Care {
        let Lesson::Note(text) = self else {
            return Care::Keep;
        };
        let lower = format!(" {} ", text.to_lowercase());
        let any = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let long_number = text
            .split(|c: char| !c.is_ascii_digit() && c != ' ' && c != '-')
            .any(|run| run.chars().filter(char::is_ascii_digit).count() >= 12);
        if long_number
            || any(&[
                "password",
                "passcode",
                " pin ",
                " pin is",
                "card number",
                "security code",
                "cvv",
                "social security",
                " ssn",
                "api key",
                "private key",
                "recovery phrase",
                "secret key",
            ])
        {
            return Care::Never;
        }
        if any(&[
            "allerg",
            "diagnos",
            "medication",
            "medicine",
            "pills",
            "disease",
            "cancer",
            "therap",
            "depress",
            "anxiety",
            "pregnan",
            "doctor",
            "illness",
            "disab",
            "salary",
            " debt",
            " owe ",
            "bank balance",
            "savings",
            "mortgage",
            "religio",
            "arrest",
            "divorc",
        ]) {
            return Care::Ask;
        }
        Care::Keep
    }
}

/// Spot a lasting fact in something said in passing.
pub fn notice(text: &str) -> Option<Lesson> {
    const LASTING: &[&str] = &[
        "name",
        "birthday",
        "anniversary",
        "sister",
        "brother",
        "mom",
        "mum",
        "mother",
        "dad",
        "father",
        "wife",
        "husband",
        "partner",
        "girlfriend",
        "boyfriend",
        "son",
        "daughter",
        "kid",
        "dog",
        "cat",
        "boss",
        "roommate",
        "favorite",
        "favourite",
        "hometown",
        "deadline",
        "appointment",
        "flight",
        "interview",
        "wedding",
        "exam",
        "address",
        "nickname",
        "grandma",
        "grandpa",
        "teacher",
    ];
    // States pass; facts last.
    const PASSING: &[&str] = &[
        "not", "too", "so", "very", "really", "slow", "broken", "tired", "late", "here", "coming",
        "on", "off", "full", "stuck", "mad", "angry", "home", "back", "gone", "calling", "asking",
        "being", "going", "ok", "okay", "fine", "awesome", "great", "crazy", "annoying", "funny",
        "a",
    ];
    let text = text.trim().trim_end_matches(['.', '!']);
    if text.ends_with('?') || text.contains('\n') {
        return None;
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.len() < 3 || words.len() > 16 {
        return None;
    }
    let note = || Some(Lesson::Note(text.to_string()));
    if let Some(rest) = lower.strip_prefix("my ") {
        let (subject, value) = [" is ", " are "]
            .iter()
            .filter_map(|verb| rest.split_once(verb))
            .min_by_key(|(subject, _)| subject.len())?;
        let subject_words: Vec<&str> = subject.split(|c: char| !c.is_alphanumeric()).collect();
        let lasting = subject_words
            .iter()
            .any(|w| LASTING.contains(w) || LASTING.contains(&w.trim_end_matches('s')));
        let first = value.split_whitespace().next()?;
        let named =
            value.starts_with("a ") || value.starts_with("called ") || value.starts_with("named ");
        return (lasting
            && subject.split_whitespace().count() <= 4
            && (named || !PASSING.contains(&first)))
        .then(note)?;
    }
    let starts = [
        "i live in ",
        "i live at ",
        "i work at ",
        "i work for ",
        "i work as ",
        "i'm from ",
        "i am from ",
        "i was born ",
        "i'm allergic to ",
        "i am allergic to ",
        "i'm a vegetarian",
        "i'm vegetarian",
        "i'm vegan",
        "i prefer ",
        "i'm learning ",
        "i have a sister",
        "i have a brother",
        "i have a dog",
        "i have a cat",
        "i have two ",
        "i have three ",
    ];
    starts.iter().any(|s| lower.starts_with(s)).then(note)?
}

#[derive(Debug, Clone, Default)]
pub struct Learned {
    kept: Vec<Kept>,
}

impl Learned {
    pub fn load(memory: &MemoryCache) -> Self {
        let kept = memory
            .get_value(KEY)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { kept }
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    fn lessons(&self) -> impl Iterator<Item = &Lesson> {
        self.kept.iter().map(|k| &k.lesson)
    }

    fn notes(&self) -> impl Iterator<Item = &str> {
        self.lessons().filter_map(|l| match l {
            Lesson::Note(text) => Some(text.as_str()),
            _ => None,
        })
    }

    /// Everything, one line each, with the day it was learned.
    pub fn list(&self) -> Vec<String> {
        self.kept
            .iter()
            .map(|k| format!("{}  ({})", k.lesson.describe(), k.since))
            .collect()
    }

    /// Keep a lesson. Returns the one it replaced, if any.
    pub fn add(&mut self, lesson: Lesson, memory: &MemoryCache) -> Result<Option<Lesson>, String> {
        let old = self
            .kept
            .iter()
            .position(|k| k.lesson.replaced_by(&lesson))
            .map(|i| self.kept.remove(i))
            .filter(|old| old.lesson != lesson);
        let replaced = old.as_ref().map(|old| old.lesson.clone());
        let mut before = old.as_ref().map_or_else(Vec::new, |old| old.before.clone());
        before.extend(replaced.clone());
        self.kept.push(Kept {
            lesson,
            since: chrono::Local::now().format("%b %-d, %Y").to_string(),
            before,
        });
        self.save(memory)?;
        Ok(replaced)
    }

    /// Forget what matches the words, or everything when there are none.
    /// Returns what was forgotten, with the versions it had replaced.
    pub fn forget(&mut self, words: &str, memory: &MemoryCache) -> Result<Vec<Lesson>, String> {
        let wanted = key_words(words);
        let matches = |kept: &Kept| {
            let extra = match &kept.lesson {
                Lesson::CallMe(_) => " name",
                Lesson::Brief(_) => " answers length",
                _ => "",
            };
            let text = kept.lesson.describe() + extra;
            fits(&wanted, &key_words(&text))
        };
        let (gone, stay): (Vec<Kept>, Vec<Kept>) = self.kept.drain(..).partition(matches);
        self.kept = stay;
        self.save(memory)?;
        Ok(gone
            .into_iter()
            .flat_map(|k| std::iter::once(k.lesson).chain(k.before))
            .collect())
    }

    fn save(&self, memory: &MemoryCache) -> Result<(), String> {
        let text = serde_json::to_string(&self.kept).map_err(|e| e.to_string())?;
        memory.set(KEY, &text).map_err(|e| e.to_string())
    }

    pub fn name(&self) -> Option<&str> {
        self.lessons().find_map(|l| match l {
            Lesson::CallMe(name) => Some(name.as_str()),
            _ => None,
        })
    }

    pub fn brief(&self) -> Option<bool> {
        self.lessons().find_map(|l| match l {
            Lesson::Brief(brief) => Some(*brief),
            _ => None,
        })
    }

    /// The application a word stands for, if the user has said.
    pub fn app_for(&self, said: &str) -> Option<&str> {
        self.lessons().find_map(|l| match l {
            Lesson::Means { word, app } if word.eq_ignore_ascii_case(said) => Some(app.as_str()),
            _ => None,
        })
    }

    /// Answer a question from what the user has told, word for word. Only for
    /// questions about the user's own life, so general ones go elsewhere.
    pub fn recall(&self, question: &str) -> Option<String> {
        let lower = question.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let first = words.first()?.trim_end_matches("'s");
        let asks = [
            "what", "whats", "when", "whens", "where", "wheres", "who", "whos", "which", "how",
            "do", "does", "tell", "remind",
        ]
        .contains(&first);
        let own = words
            .iter()
            .any(|w| ["my", "i", "me", "mine", "our"].contains(w));
        if !asks || !(own || first.starts_with("who")) {
            return None;
        }
        if own && (lower.contains("my name") || lower.contains("who am i")) {
            if let Some(name) = self.name() {
                return Some(format!("You're {name}."));
            }
        }
        let wanted = key_words(question);
        if wanted.is_empty() {
            return None;
        }
        self.notes()
            .filter(|note| fits(&wanted, &key_words(note)))
            // The note that says the least else is the closest one.
            .min_by_key(|note| key_words(note).len())
            .map(|note| sentence(&to_second_person(note)))
    }

    /// The few lines worth telling a model for this question.
    pub fn for_prompt(&self, question: &str) -> String {
        const ENOUGH: usize = 5;
        let wanted = key_words(question);
        let mut notes: Vec<(usize, &str)> = self
            .notes()
            .map(|note| {
                let words = key_words(note);
                let shared = wanted.iter().filter(|w| words.contains(w)).count();
                (shared, note)
            })
            .collect();
        // Newest first among equals.
        notes.reverse();
        notes.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
        let mut lines: Vec<String> = Vec::new();
        if let Some(name) = self.name() {
            lines.push(format!("- The user goes by {name}."));
        }
        lines.extend(
            notes
                .iter()
                .take(ENOUGH)
                .map(|(_, note)| format!("- The user said: {note}")),
        );
        lines.join("\n")
    }
}

/// Every wanted word has to be there; a longer list may say more.
fn fits(wanted: &[String], words: &[String]) -> bool {
    wanted.iter().all(|w| words.contains(w))
}

/// The words that carry meaning, in a form that ignores endings.
fn key_words(text: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "the", "a", "an", "my", "your", "our", "i", "you", "me", "we", "it", "is", "are", "was",
        "were", "be", "do", "does", "did", "of", "in", "on", "at", "to", "for", "and", "or",
        "what", "whats", "when", "whens", "where", "wheres", "who", "whos", "which", "how", "that",
        "this", "s", "m", "re", "tell", "remind", "about", "again", "know", "remember", "with",
        "from", "there", "again", "please", "go", "said", "am", "will", "have", "has", "had",
        "can", "by", "so", "as", "day", "date", "time", "say", "tells", "told", "put", "keep",
        "kept", "find", "get", "got", "ever", "think", "need",
    ];
    // Different words for the same question.
    const SAME: &[(&str, &str)] = &[
        ("called", "name"),
        ("named", "name"),
        ("names", "name"),
        ("born", "birthday"),
        ("bday", "birthday"),
        ("mum", "mom"),
        ("mother", "mom"),
        ("father", "dad"),
        ("favourite", "favorite"),
        ("job", "work"),
        ("spouse", "partner"),
        ("living", "live"),
    ];
    let mut words = Vec::new();
    for word in text.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() || SMALL.contains(&word) {
            continue;
        }
        let word = SAME
            .iter()
            .find(|(a, _)| *a == word)
            .map_or(word, |(_, b)| b);
        let stem = match word.strip_suffix('s') {
            Some(stem) if stem.len() >= 3 && !stem.ends_with('s') => stem,
            _ => word,
        };
        if !words.iter().any(|w| w == stem) {
            words.push(stem.to_string());
        }
    }
    words
}

/// "my sister is Ana" said back: "your sister is Ana".
fn to_second_person(text: &str) -> String {
    text.split(' ')
        .map(|word| match word.to_lowercase().as_str() {
            "my" => "your",
            "mine" => "yours",
            "i" => "you",
            "i'm" => "you're",
            "i've" => "you've",
            "i'll" => "you'll",
            "me" => "you",
            "am" => "are",
            "our" => "your",
            "we" => "you",
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sentence(text: &str) -> String {
    let mut letters = text.trim().chars();
    let first: String = letters
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let text = first + letters.as_str();
    if text.ends_with(['.', '!', '?']) {
        text
    } else {
        text + "."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> (tempfile::TempDir, MemoryCache) {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryCache::at(dir.path().join("m.db")).unwrap();
        (dir, memory)
    }

    fn note(text: &str) -> Lesson {
        Lesson::Note(text.to_string())
    }

    #[test]
    fn remembers_across_restarts_and_different_wording() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my sister's name is Ana"), &memory)
            .unwrap();
        learned
            .add(note("my sister's birthday is May 4"), &memory)
            .unwrap();
        learned.add(Lesson::CallMe("Sam".into()), &memory).unwrap();

        let again = Learned::load(&memory);
        let recall = |q: &str| again.recall(q);
        assert_eq!(
            recall("when is my sister's birthday?").unwrap(),
            "Your sister's birthday is May 4."
        );
        assert_eq!(
            recall("what is my sister called").unwrap(),
            "Your sister's name is Ana."
        );
        assert_eq!(recall("who is Ana?").unwrap(), "Your sister's name is Ana.");
        assert_eq!(recall("what's my name").unwrap(), "You're Sam.");
        assert_eq!(recall("when is my brother's birthday"), None);
        assert_eq!(recall("what is a birthday"), None);
    }

    #[test]
    fn a_correction_takes_the_old_facts_place() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my flight is on Friday"), &memory)
            .unwrap();
        let old = learned
            .add(note("my flight is on Sunday"), &memory)
            .unwrap();
        assert_eq!(old, Some(note("my flight is on Friday")));
        assert_eq!(learned.list().len(), 1);
        assert_eq!(
            learned.recall("when is my flight").unwrap(),
            "Your flight is on Sunday."
        );
        learned.add(note("I live in Oslo"), &memory).unwrap();
        learned.add(note("I live in Bergen"), &memory).unwrap();
        assert_eq!(
            learned.recall("where do I live").unwrap(),
            "You live in Bergen."
        );
    }

    #[test]
    fn forgetting_is_real() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned.add(note("my dog is called Rex"), &memory).unwrap();
        learned.add(Lesson::CallMe("Sam".into()), &memory).unwrap();
        assert_eq!(learned.forget("my dog", &memory).unwrap().len(), 1);
        assert_eq!(Learned::load(&memory).recall("what is my dog called"), None);
        learned.forget("", &memory).unwrap();
        assert!(Learned::load(&memory).is_empty());
    }

    #[test]
    fn notices_facts_but_not_passing_moods() {
        for text in [
            "my sister's name is Ana",
            "My birthday is June 9",
            "my dog is called Rex.",
            "I live in Oslo",
            "my favorite color is green",
        ] {
            assert!(notice(text).is_some(), "{text}");
        }
        for text in [
            "my sister is mad at me",
            "my computer is slow",
            "my dog is so funny",
            "is my birthday in June?",
            "I love this song",
            "my head hurts",
            "what is my name",
        ] {
            assert_eq!(notice(text), None, "{text}");
        }
    }

    #[test]
    fn sensitive_facts_are_asked_about_and_secrets_refused() {
        assert_eq!(note("I'm allergic to peanuts").care(), Care::Ask);
        assert_eq!(note("my email password is hunter2").care(), Care::Never);
        assert_eq!(note("my card is 4111 1111 1111 1111").care(), Care::Never);
        assert_eq!(note("my phone is 303 555 0100").care(), Care::Keep);
    }

    #[test]
    fn a_prompt_gets_only_the_few_facts_that_fit() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        for i in 0..20 {
            learned
                .add(note(&format!("fact number {i} here")), &memory)
                .unwrap();
        }
        learned.add(note("my dog is called Rex"), &memory).unwrap();
        for i in 20..40 {
            learned
                .add(note(&format!("fact number {i} here")), &memory)
                .unwrap();
        }
        let prompt = learned.for_prompt("what should I feed my dog");
        assert_eq!(prompt.lines().count(), 5);
        assert!(prompt.lines().next().unwrap().contains("Rex"));
    }
}
