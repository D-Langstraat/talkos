//! What TalkOS says, in the language of the person.
//!
//! Every sentence has a key, and one file per language holds the words:
//! `lang/en.toml`. English is the first and the fallback, so a language can be
//! added a sentence at a time. A sentence stays whole, with `{slots}` for what
//! changes: other languages put the words in another order.
//!
//! ```ignore
//! t!("clock.gone")
//! t!("files.found", count = 3, folder = name)
//! ```
//!
//! With a `count`, an entry can have one text for each kind of number.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The languages there are, each with its file. English is the first.
const FILES: &[(&str, &str)] = &[("en", ENGLISH)];
pub(crate) const ENGLISH: &str = include_str!("../../lang/en.toml");

/// Which one is spoken now, as a place in [`FILES`].
static NOW: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Same(String),
    /// By kind of number: "one", "few", "many", "other".
    ByCount(HashMap<String, String>),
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
    ALL.get_or_init(|| FILES.iter().map(|(_, file)| read(file)).collect())
}

/// Speak this one from now on: "es", or "es_MX.UTF-8" as the system says it.
/// False when there is no file for it, and then nothing changes.
pub fn speak(language: &str) -> bool {
    let short = language.split(['_', '.', '-']).next().unwrap_or_default();
    let found = FILES.iter().position(|(name, _)| *name == short);
    if let Some(at) = found {
        NOW.store(at, Ordering::Relaxed);
    }
    found.is_some()
}

/// The language that is spoken now: "en".
pub fn spoken() -> &'static str {
    FILES[NOW.load(Ordering::Relaxed)].0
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
            let kind = kind(FILES[at].0, count.unwrap_or("0"));
            let text = kinds.get(kind).or_else(|| kinds.get("other"))?;
            Some(text.as_str())
        }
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

/// A text with its slots filled. Use it through [`t!`](crate::t).
pub fn fill(key: &str, slots: &[(&str, String)]) -> String {
    let count = slots.iter().find(|(name, _)| *name == "count");
    put_in(find(key, count.map(|(_, n)| n.as_str())), slots)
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
