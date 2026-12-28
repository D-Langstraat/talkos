//! What TalkOS says, in the language of the person.
//!
//! Every sentence has a key, and one file per language holds the words:
//! `lang/en/says.toml`. English is the first and the fallback, so a language can
//! be added a sentence at a time. A sentence stays whole, with `{slots}` for what
//! changes: other languages put the words in another order.
//!
//! ```ignore
//! t!("clock.gone")
//! t!("files.found", count = 3, folder = name)
//! ```
//!
//! With a `count`, an entry can have one text for each kind of number.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// A language and its files.
struct Language {
    name: &'static str,
    /// What TalkOS says.
    says: &'static str,
    /// How people say what TalkOS can do.
    hears: &'static str,
    /// What the system is and does, as questions and answers.
    system: &'static str,
    /// What Paco answers about himself.
    paco: &'static str,
}

/// The languages there are. English is the first.
const LANGUAGES: &[Language] = &[Language {
    name: "en",
    says: ENGLISH,
    hears: include_str!("../../lang/en/hears.toml"),
    system: include_str!("../../lang/en/system.toml"),
    paco: include_str!("../../lang/en/paco.toml"),
}];
pub(crate) const ENGLISH: &str = include_str!("../../lang/en/says.toml");

/// Which one is spoken now, as a place in [`LANGUAGES`].
static NOW: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Same(String),
    /// By kind of number: "none", "one", "few", "many", "other".
    ByCount(HashMap<String, String>),
    /// Several to choose from.
    List(Vec<String>),
}

type Texts = HashMap<String, Entry>;

fn read(file: &str) -> Texts {
    fn walk(under: &str, table: &toml::Table, all: &mut Texts) {
        for (name, value) in table {
            let key = match under {
                "" => name.clone(),
                under => format!("{under}.{name}"),
            };
            match value {
                toml::Value::String(text) => {
                    all.insert(key, Entry::Same(text.clone()));
                }
                toml::Value::Table(inner) if inner.contains_key("other") => {
                    let kinds = inner
                        .iter()
                        .filter_map(|(kind, text)| Some((kind.clone(), text.as_str()?.to_string())))
                        .collect();
                    all.insert(key, Entry::ByCount(kinds));
                }
                toml::Value::Table(inner) => walk(&key, inner, all),
                toml::Value::Array(list) => {
                    let list = list.iter().filter_map(|t| Some(t.as_str()?.to_string()));
                    all.insert(key, Entry::List(list.collect()));
                }
                _ => {}
            }
        }
    }
    let mut all = Texts::new();
    match file.parse::<toml::Table>() {
        Ok(table) => walk("", &table, &mut all),
        Err(e) => log::error!("a language file can't be read: {e}"),
    }
    all
}

fn languages() -> &'static Vec<Texts> {
    static ALL: OnceLock<Vec<Texts>> = OnceLock::new();
    ALL.get_or_init(|| LANGUAGES.iter().map(|l| read(l.says)).collect())
}

/// Speak this one from now on: "es", or "es_MX.UTF-8" as the system says it.
/// False when there is no file for it, and then nothing changes.
pub fn speak(language: &str) -> bool {
    let short = language.split(['_', '.', '-']).next().unwrap_or_default();
    let found = LANGUAGES.iter().position(|l| l.name == short);
    if let Some(at) = found {
        NOW.store(at, Ordering::Relaxed);
    }
    found.is_some()
}

/// What the person chose, or as the system is set when that is empty.
pub fn follow(chosen: &str) -> bool {
    if !chosen.is_empty() {
        return speak(chosen);
    }
    let system = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    speak(&system.unwrap_or_default()) || speak("en")
}

/// The ones that can be spoken.
pub fn names() -> impl Iterator<Item = &'static str> {
    LANGUAGES.iter().map(|language| language.name)
}

/// The language that is spoken now: "en".
pub fn spoken() -> &'static str {
    LANGUAGES[NOW.load(Ordering::Relaxed)].name
}

/// Which text a number takes. English and Spanish know one and more.
fn kind(language: &str, count: &str) -> &'static str {
    match (language, count) {
        ("en" | "es", "1") => "one",
        _ => "other",
    }
}

fn find(key: &str, count: Option<&str>) -> &'static str {
    let pick = |at: usize| match languages()[at].get(key)? {
        Entry::Same(text) => Some(text.as_str()),
        Entry::ByCount(kinds) => {
            let count = count.unwrap_or("0");
            let none = kinds.get("none").filter(|_| count == "0");
            let text = none
                .or_else(|| kinds.get(kind(LANGUAGES[at].name, count)))
                .or_else(|| kinds.get("other"))?;
            Some(text.as_str())
        }
        Entry::List(_) => None,
    };
    match pick(NOW.load(Ordering::Relaxed)).or_else(|| pick(0)) {
        Some(text) => text,
        None => {
            debug_assert!(false, "no text for {key}");
            log::error!("no text for {key}");
            "..."
        }
    }
}

/// A text that never changes. Use it through [`t!`](crate::t).
pub fn text(key: &str) -> &'static str {
    find(key, None)
}

/// The text of one thing from a list in the code, by its English name there:
/// `named("holds", "memory.db")` is `holds.memory_db`.
#[cfg(test)]
pub(crate) fn every_sentence() -> Vec<String> {
    let texts = languages()[NOW.load(Ordering::Relaxed)].values();
    texts
        .flat_map(|entry| match entry {
            Entry::Same(text) => vec![text.clone()],
            Entry::ByCount(all) => all.values().cloned().collect(),
            Entry::List(all) => all.clone(),
        })
        .collect()
}

pub fn named(part: &str, name: &str) -> &'static str {
    text(&key_of(part, name))
}

/// The same in English, for the language model.
pub fn named_in_english(part: &str, name: &str) -> &'static str {
    english(&key_of(part, name))
}

fn key_of(part: &str, name: &str) -> String {
    let words = name.to_lowercase().replace('\'', "");
    let words = words.split(|c: char| !c.is_ascii_alphanumeric());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    format!("{part}.{}", words.join("_"))
}

/// How people who speak this language say a request that the code knows by its
/// English words. In English that is the request itself, so there it is empty.
pub fn other_ways(request: &str) -> &'static [String] {
    type Ways = HashMap<String, Vec<String>>;
    static ALL: OnceLock<Vec<Ways>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let read = |l: &Language| toml::from_str(l.hears).unwrap_or_default();
        LANGUAGES.iter().map(read).collect()
    });
    let ways = all[NOW.load(Ordering::Relaxed)].get(request);
    ways.map(Vec::as_slice).unwrap_or_default()
}

/// The English text, whatever is spoken.
pub fn english(key: &str) -> &'static str {
    match languages()[0].get(key) {
        Some(Entry::Same(text)) => text,
        _ => "",
    }
}

/// A text with its slots filled. Use it through [`t!`](crate::t).
pub fn fill(key: &str, slots: &[(&str, String)]) -> String {
    let count = slots.iter().find(|(name, _)| *name == "count");
    put_in(find(key, count.map(|(_, n)| n.as_str())), slots)
}

/// Texts to choose from, like the greetings.
pub fn list(key: &str) -> &'static [String] {
    let pick = |at: usize| match languages()[at].get(key)? {
        Entry::List(all) => Some(all.as_slice()),
        _ => None,
    };
    pick(NOW.load(Ordering::Relaxed))
        .or_else(|| pick(0))
        .unwrap_or_default()
}

/// A question with its fixed answer.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Fact {
    /// The question, and other ways to ask it.
    pub asks: Vec<String>,
    pub says: String,
    /// More words that questions about it use.
    #[serde(default)]
    pub words: String,
    /// For a fact about how TalkOS works: files, each with a text that has to
    /// be in it for the fact to be true.
    #[serde(default)]
    pub checks: Vec<(String, String)>,
}

/// The facts about the system, in the language that is spoken now.
pub fn about_the_system() -> Vec<Fact> {
    facts(|language| language.system)
}

/// The facts about Paco, in the language that is spoken now.
pub fn about_paco() -> Vec<Fact> {
    facts(|language| language.paco)
}

/// The English ones, each with the words of the language now where it has them.
/// The English questions keep working.
fn facts(file: fn(&Language) -> &'static str) -> Vec<Fact> {
    let read = |at: usize| -> BTreeMap<String, Fact> {
        toml::from_str(file(&LANGUAGES[at])).unwrap_or_else(|e| {
            debug_assert!(false, "{e}");
            log::error!("a file with facts can't be read: {e}");
            BTreeMap::new()
        })
    };
    let mut all = read(0);
    let now = NOW.load(Ordering::Relaxed);
    if now > 0 {
        for (name, theirs) in read(now) {
            if let Some(fact) = all.get_mut(&name) {
                fact.asks.extend(theirs.asks);
                fact.says = theirs.says;
                fact.words = format!("{} {}", fact.words, theirs.words);
            }
        }
    }
    all.into_values().collect()
}

/// What is made of the facts takes a while, so it is made once for a language.
pub type Made<T> = std::sync::Mutex<BTreeMap<usize, T>>;

pub fn made_once<T: Clone>(made: &Made<T>, make: impl FnOnce() -> T) -> T {
    let now = NOW.load(Ordering::Relaxed);
    let mut made = made.lock().unwrap_or_else(|e| e.into_inner());
    made.entry(now).or_insert_with(make).clone()
}

/// Each slot once, from left to right, so what is put in is never read again.
fn put_in(mut text: &str, slots: &[(&str, String)]) -> String {
    let mut all = String::with_capacity(text.len() + 32);
    while let Some(open) = text.find('{') {
        let Some(length) = text[open..].find('}') else {
            break;
        };
        let name = &text[open + 1..open + length];
        all.push_str(&text[..open]);
        match slots.iter().find(|(slot, _)| *slot == name) {
            Some((_, value)) => all.push_str(value),
            None => all.push_str(&text[open..=open + length]),
        }
        text = &text[open + length + 1..];
    }
    all.push_str(text);
    all
}

/// What TalkOS says, by its key in the language file.
#[macro_export]
macro_rules! t {
    ($key:literal) => {
        $crate::core::lang::text($key)
    };
    ($key:literal, $($slot:ident = $value:expr),+ $(,)?) => {
        $crate::core::lang::fill($key, &[$((stringify!($slot), ($value).to_string())),+])
    };
}
