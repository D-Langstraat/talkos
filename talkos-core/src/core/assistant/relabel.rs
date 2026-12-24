//! What someone can see, they can change by saying so: the words in the
//! window, like the hint in the box or the name of a button.
//!
//! A sentence that quotes something on the screen is about that thing. So this
//! comes before anything that only sounds alike, needs no model, and takes
//! quoted words exactly as they were typed. Words that say what a switch does,
//! or what a yes covers, stay true whatever someone would like to read there.

use super::engine::{Assistant, Session};
use super::reply::Reply;
use crate::core::text::is_typo_of;
use crate::core::theme::{fit_to_show, Shown, Theme, TRUE_WORDS, WORDS};
use crate::core::undo::LOOK;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// Other words for this piece. Empty takes it away, and `None` brings back
    /// the usual ones.
    Say(&'static Shown, Option<String>),
    /// It says what something really does.
    StaysTrue(&'static str),
    /// It's on the screen, in an answer or on a button under one.
    Elsewhere(String),
}

/// A part of the sentence: quoted, or plain.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Bit {
    text: String,
    quoted: bool,
}

/// The sentence with each quote in one piece.
fn bits(text: &str) -> Vec<Bit> {
    let letters: Vec<char> = text.trim().chars().collect();
    let closes = |open: char| match open {
        '"' => &['"'][..],
        '\'' => &['\''],
        '\u{201c}' => &['\u{201d}'],
        '\u{2018}' => &['\u{2019}'],
        _ => &[],
    };
    let edge = |at: Option<&char>| at.is_none_or(|c| !c.is_alphanumeric());
    let (mut all, mut plain, mut at) = (Vec::new(), String::new(), 0);
    while at < letters.len() {
        let open = letters[at];
        let ends = closes(open);
        let starts_here = !ends.is_empty() && edge(at.checked_sub(1).and_then(|b| letters.get(b)));
        // An apostrophe closes nothing: "it's".
        let end = (at + 1..letters.len())
            .filter(|_| starts_here)
            .find(|&i| ends.contains(&letters[i]) && i > at + 1 && edge(letters.get(i + 1)));
        match end {
            Some(end) => {
                all.push(Bit {
                    text: std::mem::take(&mut plain),
                    quoted: false,
                });
                all.push(Bit {
                    text: letters[at + 1..end].iter().collect(),
                    quoted: true,
                });
                at = end + 1;
            }
            None => {
                plain.push(open);
                at += 1;
            }
        }
    }
    all.push(Bit {
        text: plain,
        quoted: false,
    });
    all.retain(|bit| bit.quoted || !bit.text.trim().is_empty());
    all
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !(c.is_alphanumeric() || "'.".contains(c)))
        .map(|w| w.trim_matches(['.', '\'']).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

fn plain(text: &str) -> String {
    words(text).join(" ")
}

fn same(said: &str, shown: &str) -> bool {
    let (said, shown) = (plain(said), plain(shown));
    said == shown || shown.len() >= 8 && is_typo_of(&said, &shown)
}

/// The piece that shows these words now, or did as it was made.
fn showing(said: &str, look: &Theme) -> Option<&'static Shown> {
    let now = WORDS.iter().find(|w| same(said, look.word(w.usual)));
    now.or_else(|| WORDS.iter().find(|w| same(said, w.usual)))
}

/// What the plain words around a quote call it: "the typing hint".
fn called(said: &str) -> Option<&'static Shown> {
    let said = words(said);
    let fits = |name: &str| {
        let name: Vec<&str> = name.split(' ').collect();
        said.windows(name.len()).any(|w| w == name)
    };
    WORDS
        .iter()
        .find(|w| w.called.iter().any(|name| fits(name)))
}

/// Between what it says and what it should say.
const TURNS: &[&str] = &[
    "to say",
    "to read",
    "should say",
    "should read",
    "to",
    "into",
    "with",
    "say",
    "says",
    "read",
    "as",
];
const VERBS: &[&str] = &[
    "change", "rename", "replace", "make", "turn", "set", "call", "let", "have", "swap", "switch",
    "edit", "label", "want", "instead", "relabel", "should", "when",
];
const AWAY: &[&str] = &["hide", "remove", "drop", "lose", "delete"];
const BACK: &[&str] = &["back", "restore", "show", "reset", "unhide"];
/// These are about files, names, chats and the like, and not about the window.
const OTHER: &[&str] = &[
    "file",
    "files",
    "folder",
    "folders",
    "document",
    "wallpaper",
    "clock",
    "dock",
    "my",
    "this",
    "wifi",
    "called",
    "named",
    "search",
    "find",
];

/// `shown` is what else can be seen: the last answer and the buttons under it.
pub(super) fn understand(text: &str, look: &Theme, shown: &[String]) -> Option<Wish> {
    if text.len() > 240 || text.contains('\n') {
        return None;
    }
    let bits = bits(text);
    let around: String = bits
        .iter()
        .filter(|b| !b.quoted)
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let around_words = words(&around);
    let has = |any: &[&str]| around_words.iter().any(|w| any.contains(&w.as_str()));
    let quotes: Vec<&str> = bits
        .iter()
        .filter(|b| b.quoted)
        .map(|b| b.text.as_str())
        .collect();
    let first = around_words.first().map_or("", String::as_str);
    if let Some((piece, new)) = without_quotes(text, look).filter(|_| quotes.is_empty()) {
        return Some(Wish::Say(piece, Some(new)));
    }
    if ["how", "what", "why", "who", "where"].contains(&first) || has(OTHER) {
        return None;
    }
    // Something with a dot in it is a file.
    if around_words.iter().any(|w| w.contains('.')) {
        return None;
    }
    let away = has(AWAY) || around.to_lowercase().contains("get rid of");
    let back = !away && has(BACK) && !has(&["say", "says"]);
    if away || back {
        let piece = match quotes[..] {
            [one] => showing(one, look),
            [] => called(&around),
            _ => None,
        }?;
        return match away {
            true => piece.can_go.then(|| Wish::Say(piece, Some(String::new()))),
            false => Some(Wish::Say(piece, None)),
        };
    }
    if !has(VERBS) {
        return None;
    }
    let (old, new) = match quotes[..] {
        [one, two] => match around.to_lowercase() {
            // "Say this instead of that"
            low if low.contains("instead of") && !first.starts_with("instead") => (two, one),
            _ => (one, two),
        },
        // One quote is what it should say, or what it says now.
        [one] => {
            let at = bits.iter().position(|b| b.quoted)?;
            let before = bits[..at]
                .iter()
                .map(|b| b.text.as_str())
                .collect::<String>();
            let after = bits[at + 1..]
                .iter()
                .map(|b| b.text.as_str())
                .collect::<String>();
            if let Some(piece) = called(&before).or_else(|| ends_in_a_piece(&before, look)) {
                return Some(Wish::Say(piece, Some(fit_to_show(one)?)));
            }
            let (_, new) = split_at_turn(after.trim())?;
            return known(one, &new, look, shown);
        }
        [] => {
            let (old, new) = split_at_turn(around.trim())?;
            // Without quotes only a piece with a name of its own is sure.
            let piece = called(&old)?;
            return Some(Wish::Say(piece, Some(fit_to_show(&new)?)));
        }
        _ => return None,
    };
    known(old, new, look, shown)
}

fn known(old: &str, new: &str, look: &Theme, shown: &[String]) -> Option<Wish> {
    if let Some(piece) = showing(old, look) {
        return Some(Wish::Say(piece, Some(fit_to_show(new)?)));
    }
    if let Some(stays) = TRUE_WORDS.iter().find(|w| same(old, w)) {
        return Some(Wish::StaysTrue(stays));
    }
    let old = plain(old);
    let there = shown.iter().any(|s| {
        let s = plain(s);
        s == old || old.contains(' ') && s.contains(&old)
    });
    there.then_some(Wish::Elsewhere(old))
}

/// "Change say what you want to ask me anything", "call the box ask me
/// anything": most people type no quotes. What stands on the screen, word for
/// word where the old words belong, tells just as much.
fn without_quotes(text: &str, look: &Theme) -> Option<(&'static Shown, String)> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_end_matches(" please").trim();
    let text = ["please ", "can you ", "could you "]
        .iter()
        .find_map(|polite| text.strip_prefix(polite))
        .unwrap_or(text);
    let (verb, rest) = text.split_once(' ')?;
    let verb = verb.to_lowercase();
    if ["call", "name", "label"].contains(&verb.as_str()) {
        let rest = rest.strip_prefix("the ")?;
        let low = rest.to_lowercase();
        let (piece, name) = WORDS
            .iter()
            .flat_map(|w| w.called.iter().map(move |name| (w, *name)))
            .filter(|(_, name)| low.starts_with(&format!("{name} ")))
            .max_by_key(|(_, name)| name.len())?;
        return Some((piece, fit_to_show(rest.get(name.len()..)?.trim())?));
    }
    if !["change", "rename", "replace", "make", "turn", "swap"].contains(&verb.as_str()) {
        return None;
    }
    [" to say ", " to read ", " to ", " into ", " with "]
        .iter()
        .flat_map(|turn| rest.match_indices(turn))
        .filter_map(|(at, turn)| {
            let piece = ends_in_a_piece(&rest[..at], look)?;
            // One word alone is as well about something else.
            let said = plain(&rest[..at]);
            let several =
                plain(look.word(piece.usual)).contains(' ') || plain(piece.usual).contains(' ');
            let only = [plain(look.word(piece.usual)), plain(piece.usual)]
                .iter()
                .any(|shown| {
                    let before = said.strip_suffix(shown.as_str()).unwrap_or("?").trim();
                    [
                        "",
                        "the",
                        "the words",
                        "the text",
                        "where it says",
                        "the hint",
                        "the button",
                    ]
                    .contains(&before)
                });
            (several && only).then_some((at, turn, piece))
        })
        .min_by_key(|(at, turn, _)| (*at, std::cmp::Reverse(turn.len())))
        .and_then(|(at, turn, piece)| Some((piece, fit_to_show(rest[at + turn.len()..].trim())?)))
}

/// "Change where it says Paco to": the words on the screen, without quotes.
fn ends_in_a_piece(before: &str, look: &Theme) -> Option<&'static Shown> {
    let mut said = words(before);
    while said.last().is_some_and(|w| {
        TURNS.iter().any(|t| t.split(' ').any(|t| t == w))
            || ["button", "label"].contains(&w.as_str())
    }) {
        said.pop();
    }
    (1..=said.len().min(6)).rev().find_map(|many| {
        let tail = said[said.len() - many..].join(" ");
        WORDS
            .iter()
            .find(|w| plain(look.word(w.usual)) == tail || plain(w.usual) == tail)
    })
}

/// "the hint to type here": what it's about, and the new words.
fn split_at_turn(text: &str) -> Option<(String, String)> {
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return None;
    }
    let mut turns: Vec<&&str> = TURNS.iter().collect();
    turns.sort_by_key(|t| std::cmp::Reverse(t.len()));
    let (at, end) = turns
        .iter()
        .filter_map(|turn| {
            let inside = low
                .find(&format!(" {turn} "))
                .map(|at| (at, at + turn.len() + 2));
            let start = low
                .starts_with(&format!("{turn} "))
                .then_some((0, turn.len() + 1));
            start.or(inside)
        })
        .min_by_key(|(at, end)| (*at, std::cmp::Reverse(*end)))?;
    let new = text[end..].trim().trim_end_matches(" please").trim();
    (!new.is_empty()).then(|| (text[..at].to_string(), new.to_string()))
}

impl Assistant {
    /// What else can be read in the window: the last answer and its buttons.
    pub(super) fn on_the_screen(&self, session: &Session) -> Vec<String> {
        let last = self.turns.iter().rev().find(|turn| turn.role != "user");
        let buttons = session.choices.iter().map(|choice| choice.label.clone());
        buttons.chain(last.map(|turn| turn.text.clone())).collect()
    }

    pub(super) fn relabel(&mut self, wish: Wish) -> Reply {
        let (piece, new) = match wish {
            Wish::Say(piece, new) => (piece, new),
            Wish::StaysTrue(what) => {
                return Reply::sorry(format!(
                    "\"{what}\" says what really happens there, so I leave those words as they are."
                ))
            }
            Wish::Elsewhere(what) => {
                self.parts
                    .journal
                    .note("Someone wanted to change words that can't be changed yet");
                return Reply::sorry(format!(
                    "\"{what}\" is part of an answer, and I can't change those words yet. I noted that \
                     you'd like to."
                ));
            }
        };
        let before = Theme::load();
        let mut look = before.clone();
        match &new {
            Some(new) if new != piece.usual => {
                look.words.insert(piece.usual.to_string(), new.clone());
            }
            _ => {
                look.words.remove(piece.usual);
            }
        }
        if look == before {
            return Reply::say("It says that already.");
        }
        if let Err(e) = look.save() {
            return Reply::sorry(format!("I couldn't keep that: {e}."));
        }
        let says = match new.as_deref() {
            Some("") => format!("{} is gone.", piece.name),
            Some(new) => format!("{} says \"{new}\" now.", piece.name),
            None => format!("{} says \"{}\" again.", piece.name, piece.usual),
        };
        let back = toml::to_string(&before).unwrap_or_default();
        self.remember_change(
            &says,
            "the words in the window".into(),
            Vec::new(),
            vec![format!("{LOOK}{back}")],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(text: &str) -> Option<(String, String)> {
        let shown = ["I can start a new chat for you.".to_string()];
        Some(match understand(text, &Theme::default(), &shown)? {
            Wish::Say(piece, new) => (piece.usual.into(), new.unwrap_or("USUAL".into())),
            Wish::StaysTrue(_) => ("FIXED".into(), String::new()),
            Wish::Elsewhere(what) => ("ELSEWHERE".into(), what),
        })
    }

    #[test]
    fn what_is_seen_can_be_said_another_way() {
        for (text, piece, new) in [
            (
                "change 'say what you want' to \"start\"",
                "Say what you want",
                "start",
            ),
            (
                "change \"say what you want\" to start",
                "Say what you want",
                "start",
            ),
            ("rename 'Chats' to 'Talks'", "Chats", "Talks"),
            (
                "change say what you want to ask me anything",
                "Say what you want",
                "ask me anything",
            ),
            (
                "Rename where it says new chat to start my day",
                "New chat",
                "start my day",
            ),
            (
                "call the box ask me anything",
                "Say what you want",
                "ask me anything",
            ),
            (
                "make the hint say \"It's time\"",
                "Say what you want",
                "It's time",
            ),
            ("change paco to \"Rosie\"", "Paco", "Rosie"),
            ("hide the paco label", "Paco", ""),
            ("put 'copy' back", "copy", "USUAL"),
            ("change 'Never' to 'Maybe'", "FIXED", ""),
            (
                "change 'start a new chat' to 'go'",
                "ELSEWHERE",
                "start a new chat",
            ),
        ] {
            assert_eq!(u(text), Some((piece.into(), new.into())), "{text}");
        }
        for text in [
            "rename 'a.txt' to 'b.txt'",
            "change the volume to 30",
            "rename my folder to chats",
            "say \"hello\"",
            "change 'foo' to 'bar'",
            "copy that",
            "change chats to dark",
            "call the plumber back",
            "make a new chat to plan the trip",
            "it's what's shown",
        ] {
            assert_eq!(u(text), None, "{text}");
        }
    }

    /// Only the number, so that nobody writes code for these.
    #[test]
    fn others_can_too() {
        let all = include_str!("../../../tests/people/words_unseen.tsv");
        let right = all.lines().filter(|line| {
            let [said, piece, new] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            match piece {
                "NONE" => u(said).is_none(),
                "FIXED" => u(said).is_some_and(|(p, _)| p == "FIXED"),
                piece => u(said) == Some((piece.into(), new.into())),
            }
        });
        let (right, all) = (right.count(), all.lines().count());
        println!("{right} of {all}");
        assert!(right * 10 >= all * 8, "{right} of {all}");
    }
}
