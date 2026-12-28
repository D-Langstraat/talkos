//! The time in the bar of the Smart Terminal: its color, or whether it is
//! there at all. It says nothing about modes, so the color is only a taste.
//!
//! The clock on the desktop is another one, in `pieces`. Only that one can be
//! hidden or moved as "the clock". This one is "the clock in the bar", unless
//! the other is gone already, and only this one has a color. Its hours, the
//! colon and the minutes can each have another one.

use super::again::CHATTER;
use super::engine::Assistant;
use super::everyday;
use super::mic_button::{brings_back, takes_away};
use super::reply::Reply;
use super::so_now;
use crate::core::theme::{Clock, Rgb, Theme, TimePart, TimeParts};
use crate::core::undo::LOOK;
use crate::t;

pub(super) const HIDE: &str = "hide the clock in the bar";
pub(super) const SHOW: &str = "show the clock in the bar";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    /// A color by its name: some shade of it that can be read.
    Named(String),
    Exactly(Rgb),
    Usual,
    Hide,
    Show,
    /// Some pieces of it, each with a color or as the rest is.
    Parts(Vec<(Vec<TimePart>, Shade)>),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shade {
    Named(String),
    Exactly(Rgb),
    Usual,
}

/// What may stand around it. With any other word it's about something else,
/// or about more than this.
const AROUND: &[&str] = &[
    "the", "my", "a", "to", "in", "on", "of", "from", "at", "make", "change", "set", "turn",
    "color", "colour", "want", "i", "it", "be", "should", "let", "have", "give", "me", "bar",
    "paint", "smart", "terminal", "text", "all", "use", "for", "get", "rid", "take", "off", "out",
    "away", "put", "don't", "dont", "stop", "showing", "again", "back", "there", "where", "was",
    "need", "up", "letters", "numbers", "its", "it's", "into", "as", "talkos", "by", "can",
    "could", "would", "you", "like", "i'd", "see", "is", "but", "bright", "really", "super",
    "nice", "go", "with", "one",
];
const USUAL: &[&str] = &["normal", "usual", "default", "original", "standard"];

/// What the pieces are called.
const PARTS: &[(TimePart, &[&str])] = &[
    (TimePart::Hours, &["hours", "hour"]),
    (TimePart::Minutes, &["minutes", "minute", "mins"]),
    (TimePart::Colon, &["colon", "dots"]),
    (TimePart::Half, &["am", "pm", "ampm"]),
];
/// What may stand around a piece, besides what may stand around the whole.
const AROUND_A_PART: &[&str] = &[
    "only", "just", "side", "part", "digits", "digit", "number", "clock", "time", "clock's",
    "time's", "between", "two", "them", "both", "too", "also", "instead", "stay", "keep", "or",
];
/// The pieces that weren't named.
const REST: &[&str] = &["rest", "others", "other", "else", "everything"];

/// "The hours blue and the minutes red". Each piece of the sentence names
/// what it's about and a color, or it takes the color of the one behind it.
fn of_the_pieces(text: &str) -> Option<Wish> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("am/pm", "ampm")
        .replace(',', " , ");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'#,".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 24 {
        return None;
    }
    let mut parts: Vec<(Vec<TimePart>, Option<Shade>)> = Vec::new();
    let mut named = Vec::new();
    let split = words.split(|w| ["and", ",", "but", "while"].contains(w));
    for piece in split {
        let is_part = |w: &str| PARTS.iter().find(|(_, names)| names.contains(&w));
        let mut these: Vec<TimePart> = Vec::new();
        for word in piece {
            if let Some((part, _)) = is_part(word) {
                these.push(*part);
            }
        }
        // "Make everything purple" says nothing of a clock.
        if named.is_empty() && piece.contains(&"everything") {
            return None;
        }
        if these.is_empty() && piece.iter().any(|w| REST.contains(w)) {
            these = TimePart::ALL
                .into_iter()
                .filter(|p| !named.contains(p))
                .collect();
        }
        these.dedup();
        let left: Vec<&str> = piece
            .iter()
            .filter(|w| is_part(w).is_none() && !REST.contains(w))
            .filter(|w| !AROUND.contains(w) && !AROUND_A_PART.contains(w) && !CHATTER.contains(w))
            .copied()
            .collect();
        let color = left.join(" ");
        let shade = match left[..] {
            [] => None,
            [code] if code.starts_with('#') => Some(Shade::Exactly(Rgb::read(code)?)),
            _ if left.iter().all(|w| USUAL.contains(w)) => Some(Shade::Usual),
            _ => {
                everyday::code_of_color(&color)?;
                Some(Shade::Named(color))
            }
        };
        if these.is_empty() && shade.is_none() {
            continue;
        }
        if these.is_empty() {
            return None;
        }
        named.extend(these.iter().copied());
        parts.push((these, shade));
    }
    // "The hours and the minutes red": both.
    let mut shade = None;
    let mut all = Vec::new();
    for (these, own) in parts.into_iter().rev() {
        shade = own.or(shade);
        all.push((these, shade.clone()?));
    }
    all.reverse();
    (!all.is_empty()).then_some(Wish::Parts(all))
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    if let Some(wish) = of_the_pieces(text) {
        return Some(wish);
    }
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'#".contains(c)))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let bar = has(&["bar"]) || low.contains("smart terminal");
    let the_time = low.contains("the time") || low.contains("my time");
    if words.len() > 16 || !(has(&["clock"]) || the_time) {
        return None;
    }
    let mut left: Vec<&str> = words
        .iter()
        .filter(|w| !AROUND.contains(w) && !CHATTER.contains(w))
        .filter(|w| !["clock", "time"].contains(w))
        .copied()
        .collect();
    let two = left.join(" ");
    let color = everyday::code_of_color(&two)
        .map(|_| Wish::Named(two.clone()))
        .or_else(|| match left[..] {
            [code] if code.starts_with('#') => Rgb::read(code).map(Wish::Exactly),
            _ => None,
        });
    if color.is_some() {
        return color;
    }
    if !left.is_empty() && left.iter().all(|w| USUAL.contains(w)) {
        return Some(Wish::Usual);
    }
    let gone = takes_away(&low, &words)
        || has(&["disappear", "vanish", "invisible"])
        || has(&["take"]) && has(&["off", "out", "away"]);
    let there = brings_back(&words) || has(&["put", "get", "have", "need"]) && has(&["back"]);
    left.retain(|w| !takes_away("", &[w]) && !brings_back(&[w]));
    left.retain(|w| !["disappear", "vanish", "invisible"].contains(w));
    match (left.is_empty() && bar, gone, there) {
        (true, true, _) => Some(Wish::Hide),
        (true, false, true) => Some(Wish::Show),
        _ => None,
    }
}

/// The same color, as light or as dark as it takes to be read on `under`.
/// Black and white have no other shade.
fn readable(color: Rgb, under: Rgb) -> Rgb {
    let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
    if color == black || color == white {
        return color;
    }
    let away = match under.contrast(white) >= under.contrast(black) {
        true => white,
        false => black,
    };
    (0..=6)
        .map(|step| color.mix(away, f64::from(step) * 0.1))
        .find(|shade| shade.contrast(under) >= 4.5)
        .unwrap_or(color)
}

/// "The minutes are red now."
fn what_a_part_is_now(these: &[TimePart], shade: &Shade) -> String {
    let names: Vec<String> = these
        .iter()
        .map(|part| match part {
            TimePart::Hours => t!("clock.hours"),
            TimePart::Colon => t!("clock.colon"),
            TimePart::Minutes => t!("clock.minutes"),
            TimePart::Half => t!("clock.half"),
        })
        .map(str::to_string)
        .collect();
    let mut what = so_now::listed(&names);
    if let Some(first) = what.get(..1).map(str::to_uppercase) {
        what.replace_range(..1, &first);
    }
    // One colon, and else more than one.
    let one = matches!(these, [TimePart::Colon | TimePart::Half]);
    match (shade, one) {
        (Shade::Named(color), true) => t!("clock.part_is", what = what, color = color),
        (Shade::Named(color), false) => t!("clock.parts_are", what = what, color = color),
        (Shade::Exactly(_), true) => t!("clock.part_has_that", what = what),
        (Shade::Exactly(_), false) => t!("clock.parts_have_that", what = what),
        (Shade::Usual, true) => t!("clock.part_is_usual", what = what),
        (Shade::Usual, false) => t!("clock.parts_are_usual", what = what),
    }
}

impl Assistant {
    pub(super) fn set_clock(&mut self, wish: Wish) -> Reply {
        let before = Theme::load();
        let mut look = before.clone();
        let under = look.colors.background;
        let word = match wish {
            Wish::Hide => t!("few_words.hidden"),
            Wish::Show => t!("few_words.back"),
            _ => t!("few_words.done"),
        };
        let mut says = match wish {
            Wish::Parts(parts) => {
                let mut says = Vec::new();
                for (these, shade) in parts {
                    let color = match &shade {
                        Shade::Named(name) => everyday::code_of_color(name)
                            .and_then(Rgb::read)
                            .map(|color| readable(color, under)),
                        Shade::Exactly(color) => Some(*color),
                        Shade::Usual => None,
                    };
                    for part in &these {
                        look.time_parts.put(*part, color);
                    }
                    says.push(what_a_part_is_now(&these, &shade));
                }
                if look.clock == Clock::Gone {
                    look.clock = Clock::Usual;
                }
                says.join(" ")
            }
            Wish::Named(name) => {
                look.time_parts = TimeParts::default();
                let code = everyday::code_of_color(&name).and_then(Rgb::read);
                look.clock = code.map_or(Clock::Usual, |c| Clock::Color(readable(c, under)));
                t!("clock.is_that_color", color = name)
            }
            Wish::Exactly(color) => {
                look.time_parts = TimeParts::default();
                look.clock = Clock::Color(color);
                t!("clock.has_that_color").to_string()
            }
            Wish::Usual => {
                look.time_parts = TimeParts::default();
                look.clock = Clock::Usual;
                t!("clock.is_as_it_was_made").to_string()
            }
            Wish::Hide => {
                look.clock = Clock::Gone;
                t!("clock.is_gone").to_string()
            }
            Wish::Show if before.clock != Clock::Gone => {
                return Reply::say(t!("clock.is_there_already"));
            }
            Wish::Show => {
                look.clock = Clock::Usual;
                t!("clock.is_back").to_string()
            }
        };
        if look == before {
            return Reply::say(t!("clock.already_like_that"));
        }
        if let Err(e) = look.save() {
            return Reply::sorry(t!("dress.i_couldnt_keep_that", e = e));
        }
        let whole = match look.clock {
            Clock::Color(color) => Some(color),
            _ => None,
        };
        let own = TimePart::ALL.map(|part| look.time_parts.of(part));
        let hard = [whole]
            .into_iter()
            .chain(own)
            .flatten()
            .any(|color| color.contrast(under) < 3.0);
        let but = if hard { t!("clock.hard_to_see") } else { "" };
        if hard {
            says += " ";
            says += but;
        }
        let back = before.way_back(&look);
        let reply = self.remember_change(
            &says,
            "the time in the bar".into(),
            Vec::new(),
            vec![format!("{LOOK}{back}")],
        );
        let reply = reply.in_a_word(word, but);
        match look.clock {
            Clock::Gone => reply.choice(t!("clock.show_it"), SHOW),
            _ => reply,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(color: &str) -> Option<Wish> {
        Some(Wish::Named(color.into()))
    }

    #[test]
    fn its_color_and_whether_it_is_there() {
        for (said, wish) in [
            ("make the clock green", named("green")),
            ("the clock should be black", named("black")),
            (
                "I want the time in the bar to be light blue",
                named("light blue"),
            ),
            ("clock color teal please", named("teal")),
            ("can you change the color of the clock to red", named("red")),
            (
                "make the clock #ff8800",
                Some(Wish::Exactly(Rgb(255, 136, 0))),
            ),
            ("make the clock the normal color again", Some(Wish::Usual)),
            (HIDE, Some(Wish::Hide)),
            (SHOW, Some(Wish::Show)),
            ("make the clock disappear from the bar", Some(Wish::Hide)),
            (
                "get rid of the clock in the smart terminal",
                Some(Wish::Hide),
            ),
            ("i don't want to see the clock on my bar", Some(Wish::Hide)),
            ("take the time off the bar", Some(Wish::Hide)),
            ("put the time back on the bar", Some(Wish::Show)),
            ("bring the clock back in the bar", Some(Wish::Show)),
            // About something else, or more than this.
            ("hide the clock", None),
            ("show the clock", None),
            ("hide the clock in the top bar", None),
            ("show me the time", None),
            ("what color is the clock", None),
            ("hide the corner clock", None),
            ("put the clock in the bottom left corner", None),
            ("show the seconds on the clock", None),
            ("use a 24 hour clock", None),
            ("make the clock red when the battery is low", None),
            ("make the clock and the dock green", None),
            ("open the clock", None),
            ("make the bubble green", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }

    #[test]
    fn its_pieces_have_a_color_each() {
        use TimePart::*;
        let of = |parts: &[(&[TimePart], &str)]| {
            let one = |(these, color): &(&[TimePart], &str)| {
                let shade = match *color {
                    "" => Shade::Usual,
                    color => Shade::Named(color.into()),
                };
                (these.to_vec(), shade)
            };
            Some(Wish::Parts(parts.iter().map(one).collect()))
        };
        for (said, wish) in [
            ("make the hours light blue", of(&[(&[Hours], "light blue")])),
            ("turn the minutes to red", of(&[(&[Minutes], "red")])),
            (
                "only the minute part in green please",
                of(&[(&[Minutes], "green")]),
            ),
            ("can the colon be orange", of(&[(&[Colon], "orange")])),
            (
                "make the hours teal and the minutes white",
                of(&[(&[Hours], "teal"), (&[Minutes], "white")]),
            ),
            (
                "hours and minutes yellow",
                of(&[(&[Hours], "yellow"), (&[Minutes], "yellow")]),
            ),
            (
                "the minutes of the clock pink, the rest gray",
                of(&[(&[Minutes], "pink"), (&[Hours, Colon, Half], "gray")]),
            ),
            ("set the minutes back to normal", of(&[(&[Minutes], "")])),
            ("remind me in 5 minutes", None),
            ("the red minutes", of(&[(&[Minutes], "red")])),
            ("make the hours longer", None),
            ("make everything purple", None),
            ("make the hour hand red", None),
            ("make the hours blue and open firefox", None),
            ("read the minutes of the meeting", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }

    #[test]
    fn a_named_color_is_a_shade_that_can_be_read() {
        let dark = Rgb(0x16, 0x1a, 0x21);
        for name in ["green", "red", "blue", "navy", "purple", "brown"] {
            let color = everyday::code_of_color(name).and_then(Rgb::read).unwrap();
            let shade = readable(color, dark);
            assert!(shade.contrast(dark) >= 4.5, "{name}: {shade:?}");
        }
        assert_eq!(readable(Rgb(0, 0, 0), dark), Rgb(0, 0, 0));
    }
}
