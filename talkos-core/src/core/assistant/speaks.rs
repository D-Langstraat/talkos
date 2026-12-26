//! "Speak Spanish": which language TalkOS says its own words in.
//!
//! It follows the system until someone says otherwise. A language without a
//! file yet is told as that, because half a sentence in another language helps
//! nobody.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::canon::resolver::CanonResolver;
use crate::core::characters::CharacterRegistry;
use crate::core::lang;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Speak(&'static Tongue),
    /// As the system is set.
    Follow,
    Which,
}

/// A language, by its short name, in English, and by itself.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Tongue(&'static str, &'static str, &'static str);

const TONGUES: &[Tongue] = &[
    Tongue("en", "English", "english"),
    Tongue("es", "Spanish", "español"),
    Tongue("fr", "French", "français"),
    Tongue("de", "German", "deutsch"),
    Tongue("pt", "Portuguese", "português"),
    Tongue("it", "Italian", "italiano"),
    Tongue("nl", "Dutch", "nederlands"),
    Tongue("pl", "Polish", "polski"),
    Tongue("sv", "Swedish", "svenska"),
    Tongue("da", "Danish", "dansk"),
    Tongue("no", "Norwegian", "norsk"),
    Tongue("fi", "Finnish", "suomi"),
    Tongue("cs", "Czech", "čeština"),
    Tongue("hu", "Hungarian", "magyar"),
    Tongue("ro", "Romanian", "română"),
    Tongue("el", "Greek", "ελληνικά"),
    Tongue("tr", "Turkish", "türkçe"),
    Tongue("uk", "Ukrainian", "українська"),
    Tongue("ru", "Russian", "русский"),
    Tongue("ar", "Arabic", "العربية"),
    Tongue("he", "Hebrew", "עברית"),
    Tongue("fa", "Persian", "فارسی"),
    Tongue("ur", "Urdu", "اردو"),
    Tongue("hi", "Hindi", "हिन्दी"),
    Tongue("bn", "Bengali", "বাংলা"),
    Tongue("sw", "Swahili", "kiswahili"),
    Tongue("am", "Amharic", "አማርኛ"),
    Tongue("yo", "Yoruba", "yorùbá"),
    Tongue("id", "Indonesian", "indonesia"),
    Tongue("tl", "Tagalog", "tagalog"),
    Tongue("vi", "Vietnamese", "tiếng"),
    Tongue("th", "Thai", "ไทย"),
    Tongue("zh", "Chinese", "中文"),
    Tongue("ja", "Japanese", "日本語"),
    Tongue("ko", "Korean", "한국어"),
];

/// The whole sentence has to be about this. "How do you say good morning in
/// Spanish" isn't.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.!?¿¡".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let around = [
        "can",
        "could",
        "would",
        "you",
        "your",
        "i",
        "want",
        "to",
        "please",
        "talk",
        "speak",
        "answer",
        "reply",
        "switch",
        "change",
        "set",
        "use",
        "me",
        "with",
        "in",
        "the",
        "language",
        "from",
        "now",
        "on",
        "only",
        "lets",
        "let's",
        "go",
        "be",
        "it",
        "always",
        "habla",
        "en",
        "por",
        "favor",
        "parle",
        "sprich",
        "do",
        "write",
        "back",
        "same",
        "as",
        "system",
        "my",
        "computer",
        "computer's",
        "system's",
        "again",
        "follow",
        "paco",
    ];
    let spoken = |word: &str| {
        TONGUES
            .iter()
            .find(|t| t.1.to_lowercase() == word || t.2 == word)
    };
    let named: Vec<&'static Tongue> = words.iter().filter_map(|w| spoken(w)).collect();
    let rest = words
        .iter()
        .all(|w| around.contains(w) || spoken(w).is_some());
    let speaks = has(&[
        "speak", "talk", "answer", "reply", "switch", "habla", "parle", "sprich", "write",
    ]);
    match named[..] {
        // "Change the language to Spanish" is about the whole computer, and
        // has a page. I follow that by myself.
        [one] if rest && (speaks || has(&["your"])) => Some(Wish::Speak(one)),
        [] if rest
            && speaks
            && has(&["system", "system's", "computer's"])
            && has(&["language"]) =>
        {
            Some(Wish::Follow)
        }
        [] if has(&["language", "languages"])
            && has(&["what", "which", "how", "many", "other"])
            && has(&["speak", "know", "understand", "talk"])
            && has(&["you"])
            && words.len() <= 9 =>
        {
            Some(Wish::Which)
        }
        _ => None,
    }
}

fn name_of(short: &str) -> &'static str {
    TONGUES
        .iter()
        .find(|t| t.0 == short)
        .map_or("English", |t| t.1)
}

impl Assistant {
    pub(super) fn speak_a_language(&mut self, wish: Wish) -> Reply {
        let wanted = match wish {
            Wish::Speak(tongue) => tongue,
            Wish::Follow => return self.keep_language(""),
            Wish::Which => {
                let all: Vec<&str> = lang::names().map(name_of).collect();
                return Reply::say(t!("speaks.these_so_far", languages = all.join(", ")));
            }
        };
        if !lang::names().any(|name| name == wanted.0) {
            return Reply::sorry(t!("speaks.not_yet", language = wanted.1));
        }
        self.keep_language(wanted.0)
    }

    fn keep_language(&mut self, short: &str) -> Reply {
        let before = std::mem::replace(&mut self.settings.language, short.to_string());
        if let Err(e) = self.settings.save() {
            self.settings.language = before;
            return Reply::sorry(t!("speaks.couldnt_keep_it", e = e));
        }
        lang::follow(short);
        // What he knows by heart is in that language too.
        self.canon = CanonResolver::new();
        self.characters = CharacterRegistry::new();
        Reply::say(t!("speaks.now", language = name_of(lang::spoken())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_asked_for_in_a_whole_sentence() {
        for (text, short) in [
            ("speak spanish", "es"),
            ("Can you speak French?", "fr"),
            ("answer me in German from now on", "de"),
            ("switch to english please", "en"),
            ("habla español", "es"),
            ("change your language to Swahili", "sw"),
        ] {
            assert!(
                matches!(understand(text), Some(Wish::Speak(t)) if t.0 == short),
                "{text}: {:?}",
                understand(text)
            );
        }
        for text in [
            "what languages do you speak?",
            "which language can you talk",
        ] {
            assert_eq!(understand(text), Some(Wish::Which), "{text}");
        }
        assert_eq!(
            understand("speak the system's language"),
            Some(Wish::Follow)
        );
        for text in [
            "how do you say good morning in spanish",
            "translate this to french",
            "speak out loud",
            "find my spanish homework",
            "spanish",
            "change the language to spanish",
            "what language is talkos written in",
            "play german music",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
