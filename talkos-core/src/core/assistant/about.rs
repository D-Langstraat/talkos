//! Questions about TalkOS and Paco.
//!
//! "How do you remember my chats?" has one right answer, and a language model
//! doesn't know it: it makes up something that sounds likely. The answers are
//! in the canon. A question that matches a fact exactly gets it from the
//! resolver. This is for all the others: it finds the facts a question is
//! about. When that is clearly one fact about how TalkOS works, that is the
//! answer, without a model. Otherwise the model answers, and the facts are all
//! it has to go by.

use crate::core::canon::character_canon::CharacterCanon;
use crate::core::canon::live::fill_in;
use crate::core::canon::resolver::{CanonResolver, Related};
use crate::core::settings::Settings;

/// Facts a model gets to see. More only slows it down.
pub(super) const FACTS: usize = 6;
/// Of the best one's score, so much makes another one worth telling.
const NEAR: f32 = 0.6;

/// Words that say nothing about the subject.
const PLAIN: &[&str] = &[
    "a",
    "about",
    "actually",
    "again",
    "all",
    "always",
    "am",
    "an",
    "and",
    "any",
    "anyone",
    "anything",
    "anywhere",
    "are",
    "at",
    "be",
    "been",
    "being",
    "between",
    "by",
    "can",
    "computer",
    "could",
    "data",
    "did",
    "do",
    "does",
    "doing",
    "each",
    "ever",
    "every",
    "everything",
    "exactly",
    "for",
    "from",
    "get",
    "gets",
    "go",
    "goes",
    "going",
    "happen",
    "happens",
    "has",
    "have",
    "here",
    "how",
    "i",
    "if",
    "in",
    "information",
    "into",
    "is",
    "it",
    "its",
    "just",
    "kind",
    "know",
    "long",
    "me",
    "much",
    "my",
    "need",
    "not",
    "of",
    "off",
    "on",
    "or",
    "other",
    "our",
    "out",
    "paco",
    "person",
    "place",
    "put",
    "really",
    "somebody",
    "someone",
    "something",
    "somewhere",
    "stay",
    "stuff",
    "talkos",
    "tell",
    "that",
    "the",
    "their",
    "them",
    "there",
    "these",
    "they",
    "thing",
    "things",
    "this",
    "those",
    "through",
    "to",
    "told",
    "u",
    "up",
    "use",
    "used",
    "uses",
    "using",
    "was",
    "way",
    "we",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "why",
    "will",
    "with",
    "without",
    "work",
    "works",
    "would",
    "write",
    "ya",
    "yes",
    "you",
    "your",
    "yours",
    "yourself",
    "without",
    "own",
    "now",
    "still",
    "so",
    "ok",
    "okay",
    "hey",
    "please",
    "explain",
];

/// "What version of talk os is this?" in whatever words. The number is known,
/// so nobody has to look it up.
pub fn asks_which_version(text: &str) -> bool {
    let low = text.to_lowercase().replace("talk os", "talkos");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    if !has(&["version", "versions", "build", "release"]) || words.len() > 12 {
        return false;
    }
    // Of something else, or not about which one this is.
    let other = &[
        "ubuntu", "linux", "kernel", "python", "gnome", "ollama", "new", "newer", "newest",
        "latest", "update", "folder", "file", "project", "a", "old", "older", "history",
    ];
    if has(other) {
        return false;
    }
    if has(&["talkos", "paco", "you", "your"]) {
        return has(&["version", "release"]) || !has(&["to", "for", "me", "can"]);
    }
    matches!(
        words.as_slice(),
        ["what" | "which", "version"]
            | [
                "what" | "which",
                "version" | "build" | "release",
                "is",
                "this"
            ]
            | ["version"]
            | ["what", "s" | "is", "the", "version"]
    )
}

/// What a question about TalkOS gets.
#[derive(Debug, Clone, PartialEq)]
pub enum About {
    /// This is the answer.
    Known(String),
    /// The model answers, with these facts from the canon to go by.
    WithCanon(String),
}

impl About {
    /// Whether that fact fits the question best.
    pub(super) fn is_first(&self, question: &str) -> bool {
        let (Self::Known(facts) | Self::WithCanon(facts)) = self;
        let first = facts.lines().next().unwrap_or_default();
        first.contains(&["] ", question, "?"].concat())
    }
}

/// `None` when the question isn't about TalkOS or Paco.
pub fn read(
    question: &str,
    canon: &CanonResolver,
    character: &CharacterCanon,
    settings: &Settings,
) -> Option<About> {
    let low = question
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("talk os", "talkos");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["s", "re", "t", "ll", "ve", "d", "m"].contains(w))
        .collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    const QUESTIONS: &[&str] = &[
        "how", "what", "where", "who", "why", "when", "which", "is", "are", "do", "does", "can",
        "did", "will", "explain", "whats", "wheres", "so", "am", "tell",
    ];
    if !words.first().is_some_and(|w| QUESTIONS.contains(w)) && !low.trim_end().ends_with('?') {
        return None;
    }
    // "How do you delete a file" asks for a way to do it, not about Paco.
    if let Some(verb) = low.strip_prefix("how do you ") {
        const HIS: &[&str] = &[
            "decide", "feel", "forget", "handle", "keep", "know", "learn", "listen", "protect",
            "recall", "record", "remember", "store", "think", "track", "use", "work",
        ];
        if !HIS.contains(
            &verb
                .split(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or(""),
        ) {
            return None;
        }
    }
    let named = has(&["talkos", "paco"]) || low.contains("smart terminal");
    // "Is this chat private?", "who can see what I type?"
    let ours = [
        "this chat",
        "our chat",
        "my chat",
        "our conversation",
        "this conversation",
        "my conversation",
        "what i type",
        "what i say",
        "what i tell",
        "what i said",
        "my input",
        "is this private",
        "my messages",
    ]
    .iter()
    .any(|part| low.contains(part));
    // "How are chats stored?" can only be about the ones here.
    let ours = ours
        || has(&["chats", "conversations"])
            && has(&[
                "stored",
                "saved",
                "kept",
                "remembered",
                "searched",
                "deleted",
                "private",
                "encrypted",
            ])
            && !has(&[
                "whatsapp", "discord", "slack", "signal", "telegram", "chatgpt", "claude",
            ]);
    let to_paco = has(&["you", "your", "yourself", "u"]);
    if !named && !ours && !to_paco {
        return None;
    }
    let telling: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !PLAIN.contains(w))
        .collect();
    let related = canon.related(&telling, character);
    let is_known = |word: &&str| !canon.related(&[*word], character).is_empty();
    let unknown = telling.iter().filter(|w| !is_known(w)).count();
    // "Do you remember my sister's birthday" has words that are about
    // something else.
    if let Some(best) = related.first().filter(|_| unknown == 0) {
        // "How long" and "who" about something want more than a paragraph on
        // how it works. A fact answers them only when that is its question.
        let wants = [
            "how long",
            "how much",
            "how many",
            "how often",
            "how big",
            "how fast",
            "when",
            "who",
            "why",
        ]
        .into_iter()
        .find(|start| low.starts_with(&format!("{start} ")));
        let fits = wants.is_none_or(|start| best.question.starts_with(start));
        if best.how && best.covers == telling.len() && fits {
            let whole = in_a_line(best.system, best.question, best.answer, settings);
            return Some(About::Known(whole));
        }
    }
    let known = telling.len() - unknown;
    if !(named || ours || (unknown <= 1 && known > 0)) {
        return None;
    }
    // Beside one that fits, those that only share a word with the question are
    // about something else, and a small model mixes them into one answer.
    let least = related.first().map_or(0.0, |best| best.score * NEAR);
    let near = related.iter().filter(|fact| fact.score >= least);
    let mut facts: Vec<&Related> = near.take(FACTS).collect();
    let what_it_is: Vec<Related>;
    if facts.is_empty() {
        what_it_is = canon.related(&["talkos"], character);
        facts = what_it_is
            .iter()
            .filter(|fact| fact.question == "what is talkos")
            .collect();
    }
    // The system's own come first, because they win.
    facts.sort_by_key(|fact| !fact.system);
    let shown: Vec<String> = facts
        .iter()
        .map(|fact| in_a_line(fact.system, fact.question, fact.answer, settings))
        .collect();
    Some(About::WithCanon(shown.join("\n")))
}

fn in_a_line(system: bool, question: &str, answer: &str, settings: &Settings) -> String {
    let whose = if system { "system" } else { "you" };
    format!("[{whose}] {question}? {}", fill_in(answer, settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::canon::character_canon_paco::initialize_paco_canon;

    fn ask(question: &str) -> Option<About> {
        read(
            question,
            &CanonResolver::new(),
            &initialize_paco_canon(),
            &Settings::default(),
        )
    }

    #[test]
    fn one_that_fits_is_told_without_its_neighbors() {
        for question in [
            "can you search the web if i add a key?",
            "can u serch the web if i add a key",
        ] {
            let about = ask(question).unwrap();
            assert!(
                about.is_first("what is a web search key"),
                "{question}: {about:?}"
            );
            let (About::Known(facts) | About::WithCanon(facts)) = about;
            assert!(!facts.contains("voice"), "{question}: {facts}");
        }
    }

    fn known(question: &str) -> String {
        match ask(question) {
            Some(About::Known(text)) => text,
            other => panic!("{question}: {other:?}"),
        }
    }

    #[test]
    fn the_version_can_be_asked_for_in_many_ways() {
        for text in [
            "what version of talk os is this?",
            "what version is this",
            "which version of TalkOS do I have",
            "talkos version",
            "what version are you",
            "what's the version",
            "which release of talkos is installed?",
            "version",
        ] {
            assert!(asks_which_version(text), "{text}");
        }
        for text in [
            "what version of ubuntu is this",
            "is there a newer version of talkos",
            "can you build a version of my resume for me",
            "what is a version",
        ] {
            assert!(!asks_which_version(text), "{text}");
        }
    }

    #[test]
    fn questions_about_talkos_get_what_is_true() {
        for question in [
            "how do you remember my chat input?",
            "how do you store our conversations?",
            "where are my chats saved",
            "are you recording this conversation?",
        ] {
            assert!(known(question).contains("memory.db"), "{question}");
        }
        for question in [
            "does talkos spy on me?",
            "does talkos sell anything to companies",
        ] {
            let text = known(question);
            assert!(
                text.contains("stays on this computer"),
                "{question}: {text}"
            );
        }
        assert!(known("which language model do you use?").contains("qwen3.5:4b"));
    }

    #[test]
    fn a_model_gets_both_canons() {
        for (question, fact) in [
            ("does talkos work on fedora?", "[system]"),
            ("do you enjoy eating tacos with people?", "[you]"),
        ] {
            let Some(About::WithCanon(facts)) = ask(question) else {
                panic!("{question}: {:?}", ask(question));
            };
            assert!(facts.contains(fact), "{question}: {facts}");
        }
    }

    #[test]
    fn other_questions_are_left_alone() {
        for question in [
            "how do you make bread",
            "how do you delete a file?",
            "how do you save a document",
            "how much disk space is left?",
            "when did i install this os?",
            "tell me a story",
        ] {
            assert_eq!(ask(question), None, "{question}");
        }
    }
}
