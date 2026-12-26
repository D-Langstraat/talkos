//! They put the last answer right, in words of their own.
//!
//! "I meant the folder" is one way to say it, and hardly anybody's. People
//! laugh, scold, say the wish again in other words, or name what they wanted
//! at the end of a long sentence. What they want stands somewhere in there.
//! This finds the parts that may be it. Whether one of them is something to do
//! is seen the same way as for any request, and what nothing here can read is
//! for a model.

/// What a message right after an answer may put right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Righted {
    /// It says that the answer was wrong, or what was wanted before.
    pub says_so: bool,
    /// It begins with a no, and says nothing more about that.
    pub against: bool,
    /// What they may want, the likeliest first.
    pub wishes: Vec<String>,
}

/// After these stands what they had wanted.
const WANTED: &[&str] = &[
    "i wanted you to",
    "i wanted to be",
    "i wanted to",
    "i wanted",
    "i only wanted",
    "i just wanted",
    "i was after",
    "i'm after",
    "i was asking you to",
    "i was asking for",
    "i was asking to",
    "i was askin for",
    "i asked you to",
    "i asked for",
    "i asked to",
    "i'm asking you to",
    "i'm asking for",
    "i'm asking to",
    "i'm asking about",
    "i'm askin you to",
    "i'm askin for",
    "i'm askin",
    "im asking you to",
    "im asking for",
    "im asking",
    "i ask you for",
    "i ask for",
    "i was talking about",
    "i was talkin about",
    "i'm talking about",
    "i'm talkin about",
    "i'm talkin bout",
    "im talking about",
    "i was saying",
    "i said",
    "i meant to",
    "i meant",
    "i mean",
    "that means",
    "supposed to",
    "should have been",
];
/// What comes after these is what it wasn't.
const NOT_THIS: &[&str] = &[
    "that's not",
    "thats not",
    "that is not",
    "that isn't",
    "this is not",
    "this isn't",
    "it's not",
    "its not",
    "it isn't",
    "is not",
    "not",
];
/// Here something is wanted, which may just as well be new.
const WANTS: &[&str] = &[
    "i want you to",
    "i want to go to",
    "i want to be on",
    "i want to",
    "i want the",
    "i want",
    "i wanna",
    "i should like",
    "i'd like to",
    "i'd like",
    "i would like to",
    "i would like",
    "i need to",
    "i need",
    "tryna",
    "trying to",
    "fixin to",
];
/// And before these.
const WAS_WANTED: &[&str] = &[
    "is what i wanted",
    "is what i want",
    "is what i meant",
    "is what i mean",
    "is what i said",
    "is what i say",
    "is what i'm sayin",
    "is what i'm saying",
    "is what i was after",
    "is where i wanna be",
    "is where i want to be",
    "thats where i wanna be",
    "that's where i want to be",
    "thats what i want",
    "that's what i want",
    "that's all i was saying",
    "that's all i wanted",
    "that's all",
    "thats all",
    "i say",
    "i said",
];
/// Words of someone who isn't happy with the answer.
const WRONG: &[&str] = &[
    "that's wrong",
    "thats wrong",
    "you're wrong",
    "got it wrong",
    "wrong one",
    "wrong thing",
    "not what",
    "not it",
    "not that",
    "isn't it",
    "isn't that",
    "isn't what",
    "is not that",
    "is not it",
    "is not what",
    "not right",
    "not quite",
    "misunderstood",
    "misheard",
    "got me wrong",
    "try again",
    "very funny",
    "you silly",
    "silly",
    "goof",
    "how did you miss",
    "how u miss",
    "come on",
    "c'mon",
    "for heaven's sake",
    "for crying out loud",
    "bless your heart",
    "ur so lost",
    "killin me",
    "killing me",
];
/// A message that starts so goes against something.
const AGAINST: &[&str] = &[
    "no", "nah", "nope", "naw", "not", "wrong", "argh", "ugh", "jeez", "ay",
];
/// Around a wish, and no part of it.
const AROUND: &[&str] = &[
    "no",
    "nah",
    "nope",
    "naw",
    "not",
    "wrong",
    "argh",
    "ugh",
    "jeez",
    "ay",
    "oh",
    "omg",
    "lol",
    "lmao",
    "haha",
    "ok",
    "okay",
    "well",
    "so",
    "like",
    "just",
    "only",
    "please",
    "pls",
    "plz",
    "paco",
    "hey",
    "yo",
    "bro",
    "bruh",
    "dude",
    "man",
    "guy",
    "pal",
    "fam",
    "buddy",
    "sir",
    "maam",
    "dear",
    "darling",
    "darlin",
    "sugar",
    "hon",
    "honey",
    "sweetie",
    "love",
    "mate",
    "silly",
    "you",
    "u",
    "sorry",
    "actually",
    "seriously",
    "obviously",
    "now",
    "then",
    "again",
    "really",
    "goodness",
    "gracious",
    "shoot",
    "thanks",
    "shut",
    "simply",
    "the",
    "a",
    "an",
    "to",
    "and",
    "but",
    "thing",
    "computer",
    "stupid",
    "young",
    "wait",
    "hmm",
    "that's",
    "thats",
    "it's",
    "its",
    "is",
    "be",
    "kindly",
    "though",
    "already",
];

fn low(text: &str) -> String {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    low.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
}

/// "Nooooo" is a no.
fn is_against(word: &str) -> bool {
    let word = plain(word);
    let mut short = String::new();
    for c in word.chars() {
        if !short.ends_with(c) {
            short.push(c);
        }
    }
    AGAINST.contains(&word) || AGAINST.contains(&short.as_str())
}

/// Whether a word only stands around what somebody wants.
pub(super) fn is_around(word: &str) -> bool {
    AROUND.contains(&word)
}

/// Where these words stand in the text, as whole words.
fn at(text: &str, words: &str) -> Option<usize> {
    let is_end = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '\'');
    let mut from = 0;
    let mut last = None;
    while let Some(found) = text[from..].find(words) {
        let start = from + found;
        let end = start + words.len();
        if is_end(text[..start].chars().next_back()) && is_end(text[end..].chars().next()) {
            last = Some(start);
        }
        from = end;
    }
    last
}

/// Without what stands around it.
fn bare(part: &str) -> String {
    let words: Vec<&str> = part.split(' ').filter(|w| !w.is_empty()).collect();
    let around = |w: &&&str| AROUND.contains(&plain(w)) || is_against(w);
    let start = words.iter().take_while(around).count();
    let end = words.iter().rev().take_while(around).count();
    match start + end < words.len() {
        true => words[start..words.len() - end]
            .join(" ")
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string(),
        false => String::new(),
    }
}

/// The wishes in it, or nothing when it only says that something was wrong.
pub(super) fn read(text: &str) -> Righted {
    let low = low(text);
    let first = low.split(' ').next().unwrap_or_default();
    let against = is_against(first)
        || low.starts_with("oh no")
        || low.starts_with("oh dear")
        || low.starts_with("omg no");
    // "What is wrong with that?" asks, and "I said it to her" tells.
    const ASKS: &[&str] = &[
        "what", "who", "why", "how", "when", "where", "which", "is", "are", "do", "does", "did",
        "can", "could", "would", "should",
    ];
    let asks = ASKS.contains(&plain(first));
    let wanted = WANTED.iter().any(|w| at(&low, w).is_some());
    let wrong = WRONG.iter().any(|w| at(&low, w).is_some());
    let was = before_was_wanted(&low).len() < low.len();
    let mut wishes: Vec<String> = Vec::new();
    let mut add = |part: &str| {
        let part = bare(part);
        let points = ["it", "this", "that", "them", "what", "not it"].contains(&part.as_str());
        if part.len() > 1 && !points && !wishes.contains(&part) {
            wishes.push(part);
        }
    };
    // The last thing they say they wanted, and the longest way of saying so.
    let mut frames: Vec<(usize, usize)> = WANTED
        .iter()
        .chain(WANTS)
        .filter_map(|w| at(&low, w).map(|start| (start, start + w.len())))
        .collect();
    frames.sort_by_key(|(start, end)| (std::cmp::Reverse(*start), std::cmp::Reverse(*end)));
    for (_, end) in frames.iter().take(3) {
        let rest = &low[*end..];
        let clause = rest.split([',', '.', '!', ';', '?']).next();
        // "Lock it, that's what I was after": then it stood before.
        for part in [rest, clause.unwrap_or_default()] {
            add(before_was_wanted(part));
        }
    }
    let before = before_was_wanted(&low);
    if before.len() < low.len() {
        let last = before
            .rsplit([',', '.', '!', ';'])
            .find(|part| !bare(part).is_empty());
        add(last.unwrap_or(before));
        add(before);
    }
    // "Seriously? The wallpaper", "nope, close all of them".
    let mut parts: Vec<&str> = low.split([',', '.', '!', ';', '?', '=', ':']).collect();
    parts.sort_by_key(|part| std::cmp::Reverse(part.split_whitespace().count()));
    for part in parts.into_iter().chain([low.as_str()]) {
        // "That's not the one with the boat" names what they didn't want.
        let named = part.trim();
        if !NOT_THIS.iter().any(|not| at(named, not) == Some(0)) {
            add(part);
        }
    }
    Righted {
        says_so: !asks && (wanted || wrong || was),
        against,
        wishes,
    }
}

/// What stands before "that's what I wanted".
fn before_was_wanted(text: &str) -> &str {
    // "Forget how I say things" goes on after it, and is something else.
    let ends = WAS_WANTED.iter().filter_map(|w| {
        let end = at(text, w)?;
        let after = &text[end + w.len()..];
        let over = after.trim_start().starts_with([',', '.', '!', ';', '?']);
        (over || bare(after).is_empty()).then_some(end)
    });
    // "I say" at the start only opens the sentence.
    let end = ends.filter(|end| !bare(&text[..*end]).is_empty()).min();
    end.map_or(text, |end| &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wish_stands_somewhere_in_it() {
        for (said, wish) in [
            (
                "silly you, I wanted you to open the garden photos",
                "open the garden photos",
            ),
            ("no no no, garden photos is what I want", "garden photos"),
            ("that's not it. garden photos!", "garden photos"),
            ("Nooooo I meant the garden photos lol", "garden photos"),
            (
                "come on, I'm asking you to turn the sound off",
                "turn the sound off",
            ),
        ] {
            let read = read(said);
            assert!(read.says_so || read.against, "{said}");
            assert_eq!(
                read.wishes.first().map(String::as_str),
                Some(wish),
                "{said}: {read:?}"
            );
        }
        assert!(read("that's not the garden photos").wishes.is_empty());
        for said in [
            "forget how I say things",
            "open the garden photos",
            "what time is it",
            "thanks, that's lovely",
        ] {
            assert!(!read(said).says_so, "{said}");
        }
    }
}
