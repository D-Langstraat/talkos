//! How this one person says things.
//!
//! What was said and what it turned out to mean are kept, on this computer
//! only. The same words mean the same the next time, with no question to
//! anybody. Nothing learned here can skip a question.

/// The same words that matter, in any order and with any politeness.
pub(super) fn same(said: &str, text: &str) -> bool {
    let (a, b) = (telling_words(said), telling_words(text));
    !a.is_empty() && a == b
}

/// With one of these it says something else.
const TURNS: &[&str] = &[
    "no", "not", "never", "dont", "on", "off", "up", "down", "more", "less", "in", "out", "back",
];

/// What is left without the small words, the same however it's written.
pub(super) fn telling_words(text: &str) -> Vec<String> {
    let mut all: Vec<String> = split(text)
        .iter()
        .map(|word| plain(word).replace('\'', ""))
        .filter(|word| {
            TURNS.contains(&word.as_str())
                || !word.is_empty()
                    && !is_filler(word)
                    && ![
                        "my", "me", "this", "that", "them", "would", "ya", "of", "already", "yet",
                        "finally", "rn", "quick", "quickly", "asap",
                    ]
                    .contains(&word.as_str())
        })
        // "Runnin" is "running".
        .map(|word| match word.len() > 5 && word.ends_with("in") {
            true => word + "g",
            false => word,
        })
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Says nothing by itself: "the", "please". What was learned is kept without
/// these, so a word that is taken off here loses what was kept with it.
fn is_filler(word: &str) -> bool {
    word.is_empty() || FILLER.split(' ').any(|small| small == word)
}

const FILLER: &str = "a an the my your me i you it its that this these those is are am was and or but of to in for with at from as by can could would will please just now here there then some all bit paco hey hi hello thanks thank kindly right again also very really quite time do does did if because since when while we our us them they he she him her his good dear sir friend maybe perhaps today tonight way thing things stuff one any em got gotta gonna going been has had were able possible help yes well oh um uh only even still already longer anymore completely entire entirely whole instead mine ones eyes eye moment minute out into over across along around about quickly quick fast asap everywhere say each both nah nope preferences prefs file files take bring hit flip pull push couple few menu menus bunch last old yeah yep yup actually basically honestly literally absolutely totally total seriously truly simply greatly think guess feel believe hope wonder whatsoever coming getting anyway though although however ask asking mind second sec bro mate dude man lol omg pls plz thx ugh hmm umm uhh er erm know much wish used settings setting level connection own goes come came looks cheers love lovely ma'am darling yo fam pal buddy guys tell whatever wait sure try may must exactly specifically currently real kinda sorta gotcha having driving than especially other others' lot lots somewhere something anything somehow";

fn split(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

fn plain(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
        .replace('\u{2019}', "'")
}
