//! The time in the bar of the Smart Terminal: its color, or whether it is
//! there at all. It says nothing about modes, so the color is only a taste.
//!
//! The clock on the desktop is another one, in `pieces`. Only that one can be
//! hidden or moved as "the clock". This one is "the clock in the bar", unless
//! the other is gone already, and only this one has a color.

use super::again::CHATTER;
use super::engine::Assistant;
use super::everyday;
use super::mic_button::{brings_back, takes_away};
use super::reply::Reply;
use crate::core::theme::{Clock, Rgb, Theme};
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

pub(super) fn understand(text: &str) -> Option<Wish> {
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
            Wish::Named(name) => {
                let code = everyday::code_of_color(&name).and_then(Rgb::read);
                look.clock = code.map_or(Clock::Usual, |c| Clock::Color(readable(c, under)));
                t!("clock.is_that_color", color = name)
            }
            Wish::Exactly(color) => {
                look.clock = Clock::Color(color);
                t!("clock.has_that_color").to_string()
            }
            Wish::Usual => {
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
        let hard = matches!(look.clock, Clock::Color(color) if color.contrast(under) < 3.0);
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
