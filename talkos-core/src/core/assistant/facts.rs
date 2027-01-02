// ============================================================================
// File: talkos-core/src/core/assistant/facts.rs
// Module: Facts (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns a remark into a fact with a subject, a kind and a value. The memory
// of what Paco knows about the user (learned.rs) builds on it.
//
//   - Why: "I live in Oslo" and "I moved to Bergen" sound alike to a search,
//     and only one of them is still true. Knowing that both are about the
//     same thing, the user's home, lets the newer one close the older one.
//   - Rules, no model: they are instant and predictable.
//   - Limit: a sentence that the rules don't know simply stays a note in the
//     user's own words.
// ============================================================================

use serde::{Deserialize, Serialize};

// ============================================================================
// Public API: Facts
// ============================================================================

/// One fact, such as "the sister's home is Rome".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    /// Who it is about, in lower case: "you", "sister", "ana".
    pub whose: String,
    /// "home", "work", "birthday", or whatever the user called it.
    pub kind: String,
    /// "Oslo", "May 4", as the user wrote it.
    pub value: String,
}

/// Whether something is so now, or was so once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tense {
    Now,
    /// It was so and no longer is.
    Over,
}

/// What a remark says: a fact, and how it stands to what was known before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub fact: Fact,
    pub tense: Tense,
    /// The last version was a mistake rather than something that changed.
    pub correction: bool,
}

impl Fact {
    /// Returns whether both facts answer the same question, like where the sister
    /// lives. Two such facts with different values can't both be true at once.
    pub fn same_question(&self, other: &Fact) -> bool {
        self.whose == other.whose && self.kind == other.kind
    }

    /// Whether only one of the two can be so. "My horse is called Juno" and "my
    /// horse is scared of umbrellas" are about the same thing and go together;
    /// two favorite colors, two names or two places don't.
    pub fn rules_out(&self, other: &Fact) -> bool {
        const ONE_OF_A_KIND: &[&str] = &["home", "work", "occupation", "name", "from"];
        const ONE_AT_A_TIME: &[&str] = &[
            "name", "nickname", "color", "colour", "size", "number", "phone", "email", "address",
            "age", "height", "weight", "goal", "title", "username",
        ];
        if !self.same_question(other) {
            return false;
        }
        let kind = self.kind.as_str();
        let last = kind.rsplit(' ').next().unwrap_or(kind);
        let plain = ONE_OF_A_KIND.contains(&kind)
            || self.is_fixed()
            || ["plan for ", "favorite ", "favourite "]
                .iter()
                .any(|start| kind.starts_with(start))
            || ONE_AT_A_TIME.contains(&last);
        let sort = sort_of(&self.value);
        plain || self.same_value(other) || sort != Sort::Other && sort == sort_of(&other.value)
    }

    pub fn same_value(&self, other: &Fact) -> bool {
        self.value.eq_ignore_ascii_case(&other.value)
    }

    /// Returns whether this never changes, so a new value corrects the old one.
    pub fn is_fixed(&self) -> bool {
        [
            "birthday",
            "birth date",
            "birthplace",
            "middle name",
            "maiden name",
        ]
        .contains(&self.kind.as_str())
    }

    /// Returns whether someone can have several of these, so a second name may be
    /// in addition to the first: a second dog.
    pub fn may_be_another(&self) -> bool {
        const SEVERAL: &[&str] = &[
            "dog",
            "cat",
            "pet",
            "kid",
            "child",
            "son",
            "daughter",
            "brother",
            "sister",
            "friend",
            "cousin",
            "aunt",
            "uncle",
            "nephew",
            "niece",
            "colleague",
            "neighbor",
            "neighbour",
        ];
        self.kind == "name" && SEVERAL.contains(&self.whose.as_str())
    }

    /// Returns whether this changes every few years without anyone telling.
    pub fn goes_stale(&self) -> bool {
        [
            "home",
            "work",
            "occupation",
            "phone",
            "phone number",
            "address",
            "boss",
        ]
        .contains(&self.kind.as_str())
    }

    /// Returns other words that a question may use for this kind, for the search.
    pub fn also_called(&self) -> &'static str {
        match self.kind.as_str() {
            "home" => "live home city town house move",
            "work" => "work job company employer workplace",
            "occupation" => "work job occupation living profession",
            _ => "",
        }
    }

    /// Returns the fact as Paco says it to the user, like "You live in Oslo", or
    /// None when the user's own sentence reads better.
    pub fn in_words(&self, tense: Tense) -> Option<String> {
        let you = self.whose == "you";
        let now = tense == Tense::Now;
        let who = if you {
            "You".to_string()
        } else if RELATIONS
            .iter()
            .any(|r| self.whose.split(' ').any(|w| w == *r))
        {
            format!("Your {}", self.whose)
        } else {
            capitalized(&self.whose)
        };
        // The verb in the right form: "You live", "Ana lives", "Ana used to
        // live".
        let act = |verb: &str| match (now, you) {
            (true, true) => format!("{who} {verb}"),
            (true, false) => format!("{who} {verb}s"),
            (false, _) => format!("{who} used to {verb}"),
        };
        let value = &self.value;
        let at = if value.starts_with(|c: char| c.is_ascii_digit()) {
            "at"
        } else {
            "in"
        };
        Some(match self.kind.as_str() {
            "home" => format!("{} {at} {value}", act("live")),
            "work" => format!("{} at {value}", act("work")),
            "occupation" => format!("{} as {value}", act("work")),
            kind => {
                let verb = if now { "is" } else { "was" };
                if let Some(topic) = kind.strip_prefix("plan for ") {
                    format!("The plan for the {topic} {verb} {value}")
                } else if now {
                    // The user's own sentence reads better than one built here.
                    return None;
                } else if you {
                    format!("Your {kind} was {value}")
                } else {
                    format!("{who}'s {kind} was {value}")
                }
            }
        })
    }
}

/// What a value tells: what something is called, where or when it is, or how
/// much. All else can be true side by side.
#[derive(PartialEq, Eq)]
pub(super) enum Sort {
    Name,
    Place,
    Number,
    Other,
}

pub(super) fn sort_of(value: &str) -> Sort {
    const PLACES: &[&str] = &[
        "in", "on", "at", "under", "behind", "next", "beside", "near", "between", "above", "below",
        "inside", "outside",
    ];
    let low = value.to_lowercase();
    match low.split_whitespace().next().unwrap_or_default() {
        "called" | "named" => Sort::Name,
        first if PLACES.contains(&first) => Sort::Place,
        first if first.starts_with(|c: char| c.is_ascii_digit()) => Sort::Number,
        _ => Sort::Other,
    }
}

pub const RELATIONS: &[&str] = &[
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
    "child",
    "dog",
    "cat",
    "pet",
    "boss",
    "roommate",
    "friend",
    "grandma",
    "grandpa",
    "grandmother",
    "grandfather",
    "aunt",
    "uncle",
    "cousin",
    "nephew",
    "niece",
    "neighbor",
    "neighbour",
    "teacher",
    "doctor",
    "colleague",
];

// ============================================================================
// Public API: Reading a Remark
// ============================================================================

/// Reads what a remark says, or returns None when it isn't a plain statement of
/// fact.
pub fn read(text: &str) -> Option<Statement> {
    let text = text.trim().trim_end_matches(['.', '!']);
    if text.ends_with('?') || text.contains('\n') {
        return None;
    }
    // Only ASCII letters are made small. Each letter keeps its number of
    // bytes then, so a place in `lower` is the same place in `text`.
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    let mut correction = false;
    // Take off the words of a correction at the start, one after another: "no,
    // actually I live in Bergen".
    while let Some(marker) = [
        "no, ",
        "no ",
        "actually, ",
        "actually ",
        "i meant ",
        "sorry, ",
        "correction: ",
        "oh ",
        "well, ",
    ]
    .iter()
    .find(|m| lower[at..].starts_with(**m))
    {
        correction |= !["oh ", "well, "].contains(marker);
        at += marker.len();
    }
    let (text, lower) = (&text[at..], &lower[at..]);
    if not_meant(lower) {
        return None;
    }
    let (fact, tense) = plan(text, lower)
        .or_else(|| about_me(text, lower))
        .or_else(|| about_mine(text, lower))
        .or_else(|| about_someone(text, lower))?;
    (!fact.value.is_empty()).then_some(Statement {
        fact,
        tense,
        correction,
    })
}

/// The same for something they asked Paco to keep, where a name may have more
/// words: "Slow Harvey is from Cedar Falls". Looser than `read`, because here
/// it is known that the sentence is meant as a fact.
pub fn read_kept(text: &str) -> Option<Statement> {
    read(text).or_else(|| {
        let text = text.trim().trim_end_matches(['.', '!']);
        let lower = text.to_ascii_lowercase();
        let (at, verb) = [" is ", " are "]
            .iter()
            .filter_map(|verb| lower.find(verb).map(|at| (at, *verb)))
            .min()?;
        let (who, rest) = (&text[..at], text[at + verb.len()..].trim());
        let first = who.split(' ').next()?;
        let named = who.starts_with(char::is_uppercase) && who.split(' ').count() <= 6;
        if !named || ["My", "Our", "I", "It", "This", "That"].contains(&first) {
            return None;
        }
        let low_rest = rest.to_ascii_lowercase();
        let (whose, kind, value) = match who.split_once("'s ") {
            Some((whose, kind)) => (whose, kind.to_string(), rest),
            None if low_rest.starts_with("from ") => (who, "from".to_string(), &rest[5..]),
            None if ["a ", "an "].iter().any(|a| low_rest.starts_with(a)) => {
                (who, "what it is".to_string(), rest)
            }
            None => return None,
        };
        Some(Statement {
            fact: Fact {
                whose: whose.to_lowercase(),
                kind: kind.to_lowercase(),
                value: value.to_string(),
            },
            tense: Tense::Now,
            // Nobody comes from somewhere else than before.
            correction: true,
        })
    })
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns whether a sentence is a wish, a guess, a joke or a story, and so no
/// fact. `lower` is in lower case.
fn not_meant(lower: &str) -> bool {
    const SIGNS: &[&str] = &[
        "if",
        "wish",
        "might",
        "maybe",
        "perhaps",
        "would",
        "could",
        "should",
        "imagine",
        "pretend",
        "joking",
        "kidding",
        "joke",
        "lol",
        "haha",
        "jk",
        "suppose",
        "dream",
        "dreamed",
        "dreamt",
        "almost",
        "probably",
        "someday",
        "hypothetically",
        "character",
        "story",
        "movie",
        "novel",
        "game",
        "want",
        "hope",
        "wonder",
    ];
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| SIGNS.contains(&w))
        || lower.contains("let's say")
        || lower.contains("lets say")
}

/// Verbs that say where someone lives or works, with the kind of the fact and
/// whether it is still so. The first that fits is taken, so "quit my job at"
/// has to stand before "quit". An empty kind means that only the value is
/// known: "I left Acme" can be about a job or a home.
const ACTS: &[(&str, &str, Tense)] = &[
    ("used to live in ", "home", Tense::Over),
    ("used to live at ", "home", Tense::Over),
    ("used to work at ", "work", Tense::Over),
    ("used to work for ", "work", Tense::Over),
    ("used to work as ", "occupation", Tense::Over),
    ("no longer live in ", "home", Tense::Over),
    ("no longer lives in ", "home", Tense::Over),
    ("no longer work at ", "work", Tense::Over),
    ("no longer work for ", "work", Tense::Over),
    ("no longer works at ", "work", Tense::Over),
    ("don't live in ", "home", Tense::Over),
    ("doesn't live in ", "home", Tense::Over),
    ("don't work at ", "work", Tense::Over),
    ("don't work for ", "work", Tense::Over),
    ("doesn't work at ", "work", Tense::Over),
    ("stopped working at ", "work", Tense::Over),
    ("stopped working for ", "work", Tense::Over),
    ("quit my job at ", "work", Tense::Over),
    ("left my job at ", "work", Tense::Over),
    ("quit ", "", Tense::Over),
    ("left ", "", Tense::Over),
    ("live in ", "home", Tense::Now),
    ("lives in ", "home", Tense::Now),
    ("live at ", "home", Tense::Now),
    ("lives at ", "home", Tense::Now),
    ("moved to ", "home", Tense::Now),
    ("work at ", "work", Tense::Now),
    ("works at ", "work", Tense::Now),
    ("work for ", "work", Tense::Now),
    ("works for ", "work", Tense::Now),
    ("work as ", "occupation", Tense::Now),
    ("works as ", "occupation", Tense::Now),
    ("started working at ", "work", Tense::Now),
    ("started working for ", "work", Tense::Now),
    ("started a new job at ", "work", Tense::Now),
    ("got a new job at ", "work", Tense::Now),
    ("got a job at ", "work", Tense::Now),
    ("switched jobs to ", "work", Tense::Now),
];

/// Reads what someone does: "live in Oslo now" gives home, Oslo and now.
/// `text` and `lower` are the same words, as written and in lower case.
fn act(text: &str, lower: &str) -> Option<(String, String, Tense)> {
    let mut at = 0;
    while let Some(small) = [
        "just ",
        "now ",
        "have ",
        "has ",
        "'ve ",
        "currently ",
        "still ",
        "recently ",
        "finally ",
    ]
    .iter()
    .find(|w| lower[at..].starts_with(**w))
    {
        at += small.len();
    }
    let (verb, kind, tense) = ACTS
        .iter()
        .find(|(verb, ..)| lower[at..].starts_with(verb))?;
    let value = value(&text[at + verb.len()..]);
    let first = value.split(' ').next()?.to_ascii_lowercase();
    // "moved to the window seat", "work at home", "live in peace"
    let vague = [
        "the", "my", "this", "that", "it", "home", "peace", "fear", "here", "there", "a", "an",
        "early", "night",
    ];
    let fine = *kind == "occupation" || !vague.contains(&first.as_str());
    fine.then(|| (kind.to_string(), value, *tense))
}

/// Returns the value alone, without what is said after it: "Oslo since May"
/// gives "Oslo". It ends at the first of these words or signs.
fn value(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let end = [
        " now",
        " anymore",
        " any more",
        " these days",
        " since ",
        " because ",
        " last ",
        " this ",
        " next ",
        " and ",
        " but ",
        " so ",
        " until ",
        " with my ",
        " with a ",
        " in january",
        " as of ",
        " instead",
        ",",
        ";",
        " (",
        " today",
        " yesterday",
        " for years",
        " for the last",
    ]
    .iter()
    .filter_map(|stop| lower.find(stop))
    .min()
    .unwrap_or(text.len());
    text[..end].trim().trim_end_matches(['.', '!']).to_string()
}

/// Reads a remark about the user: "I live in Oslo".
fn about_me(text: &str, lower: &str) -> Option<(Fact, Tense)> {
    let start = ["i ", "i've ", "we "]
        .iter()
        .find(|s| lower.starts_with(**s))?
        .len();
    let (kind, value, tense) = act(&text[start..], &lower[start..])?;
    Some((
        Fact {
            whose: "you".into(),
            kind,
            value,
        },
        tense,
    ))
}

/// Reads a remark about something or someone of the user's: "my sister lives in
/// Rome", "my sister's birthday is May 4", "my flight is on Friday", "my dog is
/// called Rex".
fn about_mine(text: &str, lower: &str) -> Option<(Fact, Tense)> {
    let start = ["my ", "our "]
        .iter()
        .find(|s| lower.starts_with(**s))?
        .len();
    let (text, lower) = (&text[start..], &lower[start..]);
    // The last word counts, so "little sister" is a sister.
    let related = |who: &str| RELATIONS.contains(&who.rsplit(' ').next().unwrap_or(who));
    // One or two words, "sister" or "friend Bob", then what they do.
    for (at, _) in lower.match_indices(' ').take(2) {
        let who = &lower[..at];
        if related(who) || who.split(' ').next().is_some_and(related) {
            if let Some((kind, value, tense)) = act(&text[at + 1..], &lower[at + 1..]) {
                return (!kind.is_empty()).then(|| {
                    (
                        Fact {
                            whose: who.to_string(),
                            kind,
                            value,
                        },
                        tense,
                    )
                });
            }
        }
    }
    // The verb that comes first in the sentence divides it into what it is
    // about and what is said about it.
    let (at, verb) = [
        " is ",
        " are ",
        " was ",
        " has changed to ",
        " changed to ",
        " moved to ",
    ]
    .iter()
    .filter_map(|verb| lower.find(verb).map(|at| (at, *verb)))
    .min()?;
    let mut subject = &lower[..at];
    if subject.split(' ').count() > 5 {
        return None;
    }
    let mut tense = if verb == " was " {
        Tense::Over
    } else {
        Tense::Now
    };
    subject = subject.strip_prefix("new ").unwrap_or(subject);
    if let Some(rest) = subject.strip_prefix("old ") {
        subject = rest;
        tense = Tense::Over;
    }
    let mut said = &text[at + verb.len()..];
    for small in ["now ", "actually ", "still "] {
        if said.to_ascii_lowercase().starts_with(small) {
            said = &said[small.len()..];
        }
    }
    // "Sister's birthday" has an owner. A relation alone only counts with a
    // name: "my dog is called Rex", but not "my dog is hungry". All else
    // belongs to the user.
    let (whose, kind) = match subject.split_once("'s ") {
        Some((who, kind)) => (who.to_string(), kind.to_string()),
        None if related(subject) => {
            let low = said.to_ascii_lowercase();
            let named = ["called ", "named "]
                .iter()
                .find(|n| low.starts_with(**n))?;
            said = &said[named.len()..];
            (subject.to_string(), "name".to_string())
        }
        None => ("you".to_string(), subject.to_string()),
    };
    let kind = match kind.as_str() {
        "job" | "workplace" | "employer" | "company" => {
            said = said
                .strip_prefix("at ")
                .or_else(|| said.strip_prefix("with "))
                .unwrap_or(said);
            "work".to_string()
        }
        "bday" => "birthday".to_string(),
        "city" | "hometown now" => "home".to_string(),
        _ => kind,
    };
    let value = value(said);
    // A birthday that "was" last week is still that day.
    if kind == "birthday" {
        tense = Tense::Now;
    }
    Some((Fact { whose, kind, value }, tense))
}

/// Reads a remark about someone called by name: "Ana works at the bakery".
fn about_someone(text: &str, lower: &str) -> Option<(Fact, Tense)> {
    let (name, _) = text.split_once(' ')?;
    let is_name = name.starts_with(char::is_uppercase)
        && name.len() > 1
        && name.chars().all(char::is_alphabetic)
        && ![
            "He", "She", "They", "It", "We", "You", "Someone", "Everyone", "Nobody", "People",
            "Who", "Please",
        ]
        .contains(&name);
    if !is_name {
        return None;
    }
    let start = name.len() + 1;
    let (kind, value, tense) = act(&text[start..], &lower[start..])?;
    (!kind.is_empty()).then(|| {
        (
            Fact {
                whose: name.to_lowercase(),
                kind,
                value,
            },
            tense,
        )
    })
}

/// Reads a decision: "we decided on Lisbon for the trip" gives the kind "plan
/// for trip" with the value Lisbon.
fn plan(text: &str, lower: &str) -> Option<(Fact, Tense)> {
    let verbs = [
        "decided on ",
        "decided to go with ",
        "going with ",
        "go with ",
        "settled on ",
        "picked ",
        "chose ",
        "switched to ",
    ];
    let starts = ["we ", "we're ", "i ", "i'm ", "let's ", "we've ", "i've "];
    if !starts.iter().any(|s| lower.starts_with(s)) {
        return None;
    }
    let (at, verb) = verbs
        .iter()
        .filter_map(|v| lower.find(v).map(|at| (at, *v)))
        .min()?;
    // Only small words in between: "we have now decided on".
    if lower[..at].split_whitespace().count() > 3 {
        return None;
    }
    let rest = &text[at + verb.len()..];
    let (choice, topic) = rest.split_once(" for ")?;
    let topic = value(topic).to_lowercase();
    let topic = ["the ", "our ", "my "]
        .iter()
        .find_map(|a| topic.strip_prefix(a))
        .unwrap_or(&topic)
        .to_string();
    (topic.split(' ').count() <= 4).then(|| {
        (
            Fact {
                whose: "you".into(),
                kind: format!("plan for {topic}"),
                value: value(choice),
            },
            Tense::Now,
        )
    })
}

/// Returns the word with its first letter as a capital.
fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + letters.as_str())
        .unwrap_or_default()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a remark into its parts: whose, kind, value and tense.
    fn said(text: &str) -> Option<(String, String, String, Tense)> {
        read(text).map(|s| (s.fact.whose, s.fact.kind, s.fact.value, s.tense))
    }

    /// Proves that many ways to say a thing give the same kind of fact.
    #[test]
    fn different_words_for_the_same_fact() {
        let fact = |whose: &str, kind: &str, value: &str, tense| {
            Some((
                whose.to_string(),
                kind.to_string(),
                value.to_string(),
                tense,
            ))
        };
        use Tense::{Now, Over};
        for (text, expected) in [
            ("I live in Oslo", fact("you", "home", "Oslo", Now)),
            (
                "I just moved to Bergen last week!",
                fact("you", "home", "Bergen", Now),
            ),
            (
                "i've moved to new york",
                fact("you", "home", "new york", Now),
            ),
            ("I got a new job at Acme", fact("you", "work", "Acme", Now)),
            ("my new job is at Acme", fact("you", "work", "Acme", Now)),
            (
                "I don't work at Acme anymore",
                fact("you", "work", "Acme", Over),
            ),
            ("I used to live in Oslo", fact("you", "home", "Oslo", Over)),
            (
                "I work as a nurse",
                fact("you", "occupation", "a nurse", Now),
            ),
            (
                "my sister lives in Rome",
                fact("sister", "home", "Rome", Now),
            ),
            ("my friend Bob works at the library", None),
            (
                "my friend Bob works at Initech",
                fact("friend bob", "work", "Initech", Now),
            ),
            (
                "My sister's birthday is May 4",
                fact("sister", "birthday", "May 4", Now),
            ),
            ("my dog is called Rex", fact("dog", "name", "Rex", Now)),
            (
                "my flight is now on Sunday",
                fact("you", "flight", "on Sunday", Now),
            ),
            ("Ana works at Initech", fact("ana", "work", "Initech", Now)),
            (
                "we decided on Lisbon for the trip",
                fact("you", "plan for trip", "Lisbon", Now),
            ),
            (
                "let's go with Rome for the trip instead",
                fact("you", "plan for trip", "Rome", Now),
            ),
        ] {
            assert_eq!(said(text), expected, "{text}");
        }
    }

    /// Proves that wishes, jokes, stories and questions give no fact.
    #[test]
    fn wishes_jokes_and_questions_are_not_facts() {
        for text in [
            "if I worked at Acme I'd be rich",
            "I wish I lived in Oslo",
            "I might move to Rome",
            "I live in Narnia lol",
            "imagine I work at NASA",
            "do I live in Oslo?",
            "my character lives in Gondor",
            "I moved to the next chapter",
            "I want to live in Rome",
            "he said I live in Oslo",
            "I live in fear of Mondays",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    /// Proves that "no" and "actually" at the start mark a correction.
    #[test]
    fn a_correction_says_so() {
        assert!(read("no, my flight is on Sunday").unwrap().correction);
        assert!(read("actually I live in Bergen").unwrap().correction);
        assert!(!read("I live in Bergen").unwrap().correction);
    }
}

// END OF FILE
