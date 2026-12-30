// ============================================================================
// File: talkos-core/src/core/chat_name.rs
// Module: Chat Names
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds what a chat is called in the list, before a model or the user says
// it better.
//
//   - `guess` makes a name from something the user typed. It only looks at
//     the words and asks no model, so the name is there at once.
//   - `tidy` brings any name into shape, also one that a model made.
//   - Limit: the word lists are English. In other languages a greeting may
//     become the name of a chat.
// ============================================================================

use super::text::shorten;

/// The most characters a name has, with the ellipsis that a cut one gets.
const LONGEST: usize = 48;
/// The most words that `guess` takes over from the sentence.
const MOST_WORDS: usize = 8;

/// Whoever named a chat last. The user's own name for it always stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedBy {
    User,
    Model,
}

impl NamedBy {
    /// Returns the word that is stored in the database for this value.
    pub(super) fn as_str(self) -> &'static str {
        match self {
            NamedBy::User => "user",
            NamedBy::Model => "model",
        }
    }
}

/// Answers, buttons and hellos say nothing about what a chat is about.
///
/// If a message has no other words than these, no name is made from it.
const NO_TOPIC: &[&str] = &[
    "yes",
    "no",
    "always",
    "ok",
    "okay",
    "sure",
    "thanks",
    "thank",
    "you",
    "hi",
    "hello",
    "hey",
    "yo",
    "sup",
    "paco",
    "good",
    "morning",
    "evening",
    "afternoon",
    "there",
    "please",
    "again",
    "try",
    "undo",
    "it",
    "that",
    "stop",
    "cancel",
    "never",
    "mind",
    "help",
    "test",
    "testing",
    "cool",
    "nice",
    "great",
    "lol",
    "how",
    "are",
    "what's",
    "whats",
    "up",
    "more",
    "show",
    "new",
    "chat",
    "chats",
    "my",
    "private",
    "a",
    "the",
    "start",
    "local",
    "only",
    "do",
    "not",
    "now",
    "and",
    "so",
    "well",
    "um",
    "i",
    "am",
    "im",
    "i'm",
];

/// What people say before they say what they want. It is cut off the front,
/// also several times, so "hey can you help me plan" becomes "plan".
const LEAD_INS: &[&str] = &[
    "hey ",
    "hi ",
    "hello ",
    "ok ",
    "okay ",
    "so ",
    "well ",
    "um ",
    "uh ",
    "paco ",
    "paco, ",
    "please ",
    "can you ",
    "could you ",
    "would you ",
    "will you ",
    "can u ",
    "can i ask you to ",
    "i want you to ",
    "i want to ",
    "i'd like to ",
    "i would like to ",
    "i need you to ",
    "i need to ",
    "help me to ",
    "help me ",
    "let's ",
    "lets ",
    "now ",
    "just ",
    "and ",
    "then ",
];

/// Makes a name from one message of the user, or returns None when the
/// message says nothing about a topic.
///
/// `said` is the message as it was typed. Only its first line that is not
/// empty counts.
pub fn guess(said: &str) -> Option<String> {
    let line = said.lines().map(str::trim).find(|line| !line.is_empty())?;
    // Buttons that run something, and answers by number.
    if line.starts_with('$') || line.starts_with('(') {
        return None;
    }
    // The first sentence, unless that is only a hello.
    let mut sentences = line.split_inclusive(['.', '?', '!']).map(str::trim);
    let mut rest = sentences
        .find(|s| s.split(' ').count() >= 2)
        .unwrap_or(line);
    // One lead-in often follows another, so this goes on until none is left.
    // `get` returns None instead of a panic if the cut would split a letter
    // that takes several bytes.
    while let Some(lead) = LEAD_INS.iter().find(|lead| {
        rest.get(..lead.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(lead))
    }) {
        rest = rest[lead.len()..].trim_start_matches([',', ' ']);
    }
    // At least one word has to be about something: with letters in it, and not
    // on the list above.
    let tells = rest.split_whitespace().any(|word| {
        let word = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        word.chars().any(char::is_alphabetic) && !NO_TOPIC.contains(&word.as_str())
    });
    if !tells {
        return None;
    }
    let words: Vec<&str> = rest.split_whitespace().take(MOST_WORDS).collect();
    tidy(&words.join(" "))
}

/// Brings `name` into a form fit for a list: one line, not long, without
/// quotes and marks around it, and with a capital first. Returns None if
/// nothing is left.
pub fn tidy(name: &str) -> Option<String> {
    let name = name.lines().map(str::trim).find(|line| !line.is_empty())?;
    let name = name.trim_matches(|c: char| {
        c.is_whitespace() || ['"', '\'', '*', '`', '.', ',', ':', ';', '?', '!'].contains(&c)
    });
    let first = name.chars().next()?;
    // A capital can take more bytes than the small letter. So the first letter
    // is replaced and the rest is taken by its byte length.
    let name = format!("{}{}", first.to_uppercase(), &name[first.len_utf8()..]);
    Some(shorten(&name, LONGEST - 1))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the names for usual messages, and that hellos, answers and
    /// buttons give none.
    #[test]
    fn a_chat_is_called_after_what_it_is_about() {
        for (said, name) in [
            ("can you help me plan the garden?", Some("Plan the garden")),
            ("Hey Paco, open my tax folder", Some("Open my tax folder")),
            ("why is the sky blue", Some("Why is the sky blue")),
            ("hi. what's eating my disk", Some("What's eating my disk")),
            (
                "i want to write a letter to the landlord about the broken heating in the hall",
                Some("Write a letter to the landlord about the"),
            ),
            ("yes", None),
            ("2", None),
            ("hey", None),
            ("good morning paco", None),
            ("$ sudo dpkg --configure -a", None),
            ("(a key, typed into the hidden box)", None),
            ("show my chats", None),
            ("new chat", None),
            ("", None),
        ] {
            assert_eq!(guess(said).as_deref(), name, "{said}");
        }
    }

    /// Checks that a name loses its marks and other lines, and is cut when it
    /// is too long.
    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(
            tidy("\"garden plans.\"\nmore").as_deref(),
            Some("Garden plans")
        );
        assert_eq!(tidy("  \n "), None);
        assert!(tidy(&"long ".repeat(40)).unwrap().chars().count() <= LONGEST);
    }
}

// END OF FILE
