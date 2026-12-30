// ============================================================================
// File: talkos-core/src/core/lang.rs
// Module: Languages
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Holds what TalkOS says, in the language of the user.
//
//   - Every sentence has a key, and one file per language holds the words:
//     `lang/en/says.toml`. The files are built into the program.
//   - English is the first and the fallback, so a language can be added a
//     sentence at a time. It is the only one that is there now.
//   - A sentence stays whole, with `{slots}` for what changes, because other
//     languages put the words in another order.
//   - The rest of the code uses the macro `t!`, for example
//     t!("clock.gone") or t!("files.found", count = 3, folder = name).
//   - With a `count`, an entry can have one text for each kind of number.
// ============================================================================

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
/// The file with the English sentences.
pub(crate) const ENGLISH: &str = include_str!("../../lang/en/says.toml");

/// Which one is spoken now, as a place in [`LANGUAGES`].
static NOW: AtomicUsize = AtomicUsize::new(0);

/// What can stand under one key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Same(String),
    /// By kind of number: "none", "one", "few", "many", "other".
    ByCount(HashMap<String, String>),
    /// Several to choose from.
    List(Vec<String>),
}

// All sentences of one language, by their full key like "clock.gone".
type Texts = HashMap<String, Entry>;

// ============================================================================
// Initialization
// ============================================================================

/// Reads a language file into one flat list. A file that can not be read gives
/// an empty list and a line in the log.
fn read(file: &str) -> Texts {
    /// Goes through one table of the file and the tables in it. `under` is the
    /// key of the table, and what is found goes into `all`.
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
                // A table with the entry "other" is one sentence with a text
                // for each kind of number. Any other table is just a part of
                // the file.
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

/// Returns the sentences of all languages, in the order of `LANGUAGES`. They
/// are read at the first call.
fn languages() -> &'static Vec<Texts> {
    static ALL: OnceLock<Vec<Texts>> = OnceLock::new();
    ALL.get_or_init(|| LANGUAGES.iter().map(|l| read(l.says)).collect())
}

// ============================================================================
// Public API: Which Language
// ============================================================================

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

/// Speaks the language that the user chose, or the one of the system when
/// `chosen` is empty.
///
/// Returns false when there is no file for the chosen one. For a system
/// language that is not there, English is taken.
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

// ============================================================================
// Internal Helpers: Finding a Sentence
// ============================================================================

/// Which text a number takes. English and Spanish know one and more.
///
/// `count` is the number as text, and the result is the name of the entry.
fn kind(language: &str, count: &str) -> &'static str {
    match (language, count) {
        ("en" | "es", "1") => "one",
        _ => "other",
    }
}

/// Returns the text for a key, in the language now or else in English. With a
/// `count` it takes the text for that number. A key that is not there gives
/// "..." and a line in the log.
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

// ============================================================================
// Public API: Texts
// ============================================================================

/// A text that never changes. Use it through [`t!`](crate::t).
pub fn text(key: &str) -> &'static str {
    find(key, None)
}

/// Returns all sentences of the language now, with their slots unfilled. The
/// tests use it to check something for every sentence.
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

/// The text of one thing from a list in the code, by its English name there:
/// `named("holds", "memory.db")` is `holds.memory_db`.
pub fn named(part: &str, name: &str) -> &'static str {
    text(&key_of(part, name))
}

/// The same in English, for the language model.
pub fn named_in_english(part: &str, name: &str) -> &'static str {
    english(&key_of(part, name))
}

/// Makes the key for a name: small letters, no apostrophes, and "_" for
/// everything else that is no letter or digit.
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
///
/// Returns "" if the key is not there, or if it has more than one text.
pub fn english(key: &str) -> &'static str {
    match languages()[0].get(key) {
        Some(Entry::Same(text)) => text,
        _ => "",
    }
}

/// A text with its slots filled. Use it through [`t!`](crate::t).
///
/// `slots` holds the name and the value of each slot. The one called "count"
/// also decides which text is taken.
pub fn fill(key: &str, slots: &[(&str, String)]) -> String {
    let count = slots.iter().find(|(name, _)| *name == "count");
    put_in(find(key, count.map(|(_, n)| n.as_str())), slots)
}

/// Texts to choose from, like the greetings.
///
/// Returns the list under this key, in the language now or else in English. It
/// is empty if there is none.
pub fn list(key: &str) -> &'static [String] {
    let pick = |at: usize| match languages()[at].get(key)? {
        Entry::List(all) => Some(all.as_slice()),
        _ => None,
    };
    pick(NOW.load(Ordering::Relaxed))
        .or_else(|| pick(0))
        .unwrap_or_default()
}

// ============================================================================
// Public API: Facts
// ============================================================================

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
// `file` is a function and not a file: it picks one of the texts of a language,
// so both kinds of facts can share this code.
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

/// Returns what `make` gives, for the language that is spoken now. It only runs
/// the first time for each language, and after that `made` has it.
pub fn made_once<T: Clone>(made: &Made<T>, make: impl FnOnce() -> T) -> T {
    let now = NOW.load(Ordering::Relaxed);
    let mut made = made.lock().unwrap_or_else(|e| e.into_inner());
    made.entry(now).or_insert_with(make).clone()
}

/// Each slot once, from left to right, so what is put in is never read again.
///
/// A slot that nobody filled stays in the text as it is.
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
///
/// The first form takes a key alone and returns the fixed text. The second one
/// also takes values for the slots and returns a new `String`.
#[macro_export]
macro_rules! t {
    ($key:literal) => {
        $crate::core::lang::text($key)
    };
    ($key:literal, $($slot:ident = $value:expr),+ $(,)?) => {
        $crate::core::lang::fill($key, &[$((stringify!($slot), ($value).to_string())),+])
    };
}

// END OF FILE
