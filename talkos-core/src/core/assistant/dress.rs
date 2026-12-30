// ============================================================================
// File: talkos-core/src/core/assistant/dress.rs
// Module: Look of the Smart Terminal (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// How the Smart Terminal looks, by asking: a ready-made look, a size, a font
// or a single color, and always a way back to how it was.
//
//   - Only when it is meant: the rest of the computer has its own words for
//     these things ("dark mode", "bigger text"). So this only listens when
//     the Smart Terminal, Paco or a look is named.
//   - Where it is kept: the look is a theme file (core/theme.rs). This file
//     reads the wish, changes the theme and saves it.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::theme::{names, ready, Rgb, Theme, BIGGEST, SMALLEST};
use crate::core::undo::LOOK;
use crate::t;

/// What someone wants to have changed about the look.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    /// One of those that come with it.
    Ready(&'static str),
    /// So many times the size it is now.
    Bigger(f32),
    /// Exactly this size, where 1.0 is the usual one.
    Size(f32),
    /// One part in this color.
    Color(Part, Rgb),
    /// Around what they say, around what Paco says, or both.
    Bubbles(Whose, bool),
    Font(String),
    /// Whether dark mode and light mode take him along.
    Follows(bool),
    /// As it was made.
    Normal,
    /// Which looks there are.
    Which,
}

/// A part of the look that can have a color of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Background,
    Text,
    /// Around what the person says.
    Bubble,
    /// Around what Paco says.
    HisBubble,
    Accent,
}

/// Whose words are meant: those of the person, those of Paco, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    Theirs,
    Pacos,
    Both,
}

/// What a button says to have it follow dark and light mode, and to stop that.
pub(super) const FOLLOW: &str = "follow dark and light mode";
pub(super) const DONT_FOLLOW: &str = "don't follow dark and light mode";

/// What people call a look, in their own words.
const CALLED: &[(&str, &[&str])] = &[
    ("Day", &["day", "light", "bright", "white", "paper"]),
    ("Night", &["night", "dark", "usual"]),
    ("Contrast", &["contrast"]),
    (
        "Ember",
        &["ember", "fire", "lava", "red", "evil", "villain"],
    ),
    (
        "Pine",
        &["pine", "christmas", "xmas", "forest", "holiday", "festive"],
    ),
    ("Cake", &["cake", "birthday", "party", "candy", "pink"]),
];

/// The colors that can be named, as red, green and blue.
const COLORS: &[(&str, Rgb)] = &[
    ("black", Rgb(0, 0, 0)),
    ("white", Rgb(255, 255, 255)),
    ("grey", Rgb(110, 118, 129)),
    ("gray", Rgb(110, 118, 129)),
    ("red", Rgb(200, 40, 45)),
    ("orange", Rgb(230, 126, 34)),
    ("yellow", Rgb(241, 206, 60)),
    ("green", Rgb(38, 140, 80)),
    ("teal", Rgb(20, 130, 125)),
    ("blue", Rgb(40, 100, 200)),
    ("navy", Rgb(16, 28, 66)),
    ("purple", Rgb(120, 70, 190)),
    ("pink", Rgb(236, 120, 170)),
    ("brown", Rgb(110, 70, 45)),
    ("gold", Rgb(212, 165, 40)),
    ("cream", Rgb(250, 244, 226)),
];

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a wish about the look, or returns None when it is about something
/// else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'#%.-".contains(c)))
        .map(|w| w.trim_matches(['.', '-', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // `here` means that the Smart Terminal or something in it was named. Many
    // words below only count with it.
    let here = low.contains("smart terminal")
        || low.contains("this window")
        || has(&["talkos", "paco", "paco's", "bubble", "bubbles", "debubble"]);
    // "Don't follow dark mode", "stay as you are when it gets dark".
    let modes =
        low.contains("dark mode") || low.contains("light mode") || low.contains("dark and light");
    if modes && words.len() <= 14 && has(&["follow", "follows", "following"]) && !low.ends_with('?')
    {
        let not = has(&[
            "don't", "dont", "not", "stop", "never", "without", "quit", "no",
        ]);
        return Some(Wish::Follows(!not));
    }
    let look = has(&[
        "look", "looks", "theme", "themes", "skin", "colors", "colours",
    ]);
    let other = has(&[
        "file", "files", "folder", "photo", "desktop", "screen", "dock", "windows", "apps",
        "computer",
    ]);
    if words.len() > 14 || other || !(here || look) {
        return None;
    }
    if has(&["normal", "original", "default", "reset", "standard"]) {
        return Some(Wish::Normal);
    }
    // "What you say" is a thing with a bubble around it, and no question.
    let what = has(&["what"]) && !(low.contains("what you ") || low.contains("what i "));
    let asks = what || has(&["which", "list"]) || low.starts_with("how");
    if asks {
        return (look
            && has(&["which", "what", "list", "have"])
            && words.len() <= 9
            && has(&["themes", "looks", "colors", "colours", "theme"]))
        .then_some(Wish::Which);
    }
    // Whose bubble it is. The first arm wins, so "both" beats all other words.
    // With words for both people, "my bubble" decides, and else it is Paco's.
    let whose = match (
        has(&["my", "me", "mine", "myself", "i"]),
        has(&[
            "paco", "paco's", "your", "yours", "you", "his", "answers", "ai", "ai's",
        ]),
    ) {
        _ if has(&["both"]) => Whose::Both,
        (true, false) => Whose::Theirs,
        (false, true) => Whose::Pacos,
        // "My bubble", asked of him: "can you make my bubble green".
        (true, true) if low.contains("my bubble") || low.contains("around me") => Whose::Theirs,
        (true, true) => Whose::Pacos,
        (false, false) => Whose::Both,
    };
    let bubble = has(&["bubble", "bubbles", "debubble"]);
    let sizes = has(&["text", "letters", "font", "size", "writing", "everything"]);
    // "Make this window bigger" is about how much of the screen it takes.
    if here && sizes {
        let share = words
            .iter()
            .find_map(|w| w.strip_suffix('%')?.parse::<f32>().ok());
        if let Some(share) = share.filter(|s| (20.0..=500.0).contains(s)) {
            return Some(Wish::Size(share / 100.0));
        }
        if has(&["bigger", "larger", "big", "large", "increase", "grow"]) {
            return Some(Wish::Bigger(1.15));
        }
        if has(&["smaller", "small", "tiny", "decrease", "shrink"]) {
            return Some(Wish::Bigger(1.0 / 1.15));
        }
    }
    if let Some((_, name)) = low.split_once("font ").filter(|_| here) {
        let name = name
            .split(" in ")
            .next()
            .unwrap_or(name)
            .trim_start_matches("to ")
            .trim_end_matches(['.', '!'])
            .trim();
        let start = low.find(name)?;
        // As they wrote it: fonts have capitals.
        let name = text.get(start..start + name.len()).unwrap_or(name);
        return (!name.is_empty()).then(|| Wish::Font(name.to_string()));
    }
    let color = words.iter().find_map(|word| {
        let written = word.starts_with('#').then(|| Rgb::read(word)).flatten();
        written.or_else(|| {
            let mine = COLORS.iter().find(|(name, _)| name == word);
            mine.map(|(_, c)| *c)
                .or_else(|| super::everyday::code_of_color(word).and_then(Rgb::read))
        })
    });
    // "Dark green", "a light blue".
    let color = color.map(|color| match (has(&["dark"]), has(&["light"])) {
        (true, false) => color.mix(Rgb(0, 0, 0), 0.45),
        (false, true) => color.mix(Rgb(255, 255, 255), 0.5),
        _ => color,
    });
    // The first part that is named is taken, so "the text in the bubble" is
    // about the bubble.
    let part = [
        (Part::Bubble, &["bubble", "bubbles"][..]),
        (Part::Background, &["background", "back"][..]),
        (
            Part::Accent,
            &["accent", "buttons", "button", "highlight"][..],
        ),
        (Part::Text, &["text", "letters", "writing"][..]),
    ]
    .iter()
    .find(|(_, called)| has(called))
    .map(|(part, _)| *part);
    let part = match part {
        Some(Part::Bubble) if whose == Whose::Pacos => Some(Part::HisBubble),
        part => part,
    };
    if bubble && color.is_none() {
        let off = has(&[
            "off", "no", "without", "remove", "hide", "debubble", "away", "gone", "rid", "lose",
            "don't", "dont", "not", "stop", "hate",
        ]);
        let on = has(&["on", "put", "add", "show", "back", "around", "give", "with"]);
        if off || on {
            return Some(Wish::Bubbles(whose, !off));
        }
    }
    if let (Some(part), Some(color)) = (part.filter(|_| here), color) {
        return Some(Wish::Color(part, color));
    }
    // "Dark theme" and "the white look" are for the whole computer.
    let of_all = |name: &&str| ["dark", "light", "bright", "white", "usual"].contains(name);
    CALLED
        .iter()
        .find(|(name, called)| {
            let called: Vec<&str> = called
                .iter()
                .filter(|c| here || !of_all(c))
                .copied()
                .collect();
            has(&called) && ready(name).is_some()
        })
        .map(|(name, _)| Wish::Ready(name))
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Changes the look as `wish` says, saves it and returns the answer with a
    /// way back. A font that isn't installed changes nothing.
    pub(super) fn dress(&mut self, wish: Wish) -> Reply {
        let before = Theme::load();
        let mut look = before.clone();
        let says = match wish {
            Wish::Which => {
                let mut reply =
                    Reply::say(t!("dress.this_is_you_can_pick_another", name = before.name));
                for name in names().into_iter().filter(|n| *n != before.name) {
                    reply = reply.choice(name, format!("use the {} look", name.to_lowercase()));
                }
                return reply.for_anyone();
            }
            Wish::Follows(on) => {
                look.follows = on;
                match on {
                    true => t!("dress.follows"),
                    false => t!("dress.follows_no_more"),
                }
                .to_string()
            }
            Wish::Normal => {
                look = Theme::default();
                t!("dress.it_looks_as_it_was_made").to_string()
            }
            Wish::Ready(name) => {
                look.name = name.to_string();
                look.colors = ready(name).unwrap_or(look.colors);
                t!("dress.this_is", name = name)
            }
            Wish::Bigger(times) => {
                look.size = (look.size * times).clamp(SMALLEST, BIGGEST);
                t!(
                    "dress.the_size_is_now",
                    size = format!("{:.0}", look.size * 100.0)
                )
            }
            Wish::Size(size) => {
                look.size = size.clamp(SMALLEST, BIGGEST);
                t!(
                    "dress.the_size_is_now",
                    size = format!("{:.0}", look.size * 100.0)
                )
            }
            Wish::Font(name) => {
                let there = self
                    .run_quietly(&format!(
                        "fc-list : family | grep -ixF -m1 {}",
                        crate::core::exec::plan::quote(&name)
                    ))
                    .success();
                if !there {
                    return Reply::sorry(t!("dress.theres_no_font_called_here", name = name));
                }
                look.font.clone_from(&name);
                t!("dress.the_font_is_now", name = name)
            }
            Wish::Bubbles(whose, on) => {
                // These two conditions are not opposites: with `Both`, both of
                // them hold.
                if whose != Whose::Pacos {
                    look.your_bubble = on;
                }
                if whose != Whose::Theirs {
                    look.his_bubble = on;
                }
                match (whose, on) {
                    (Whose::Theirs, true) => t!("dress.your_bubble_on"),
                    (Whose::Theirs, false) => t!("dress.your_bubble_off"),
                    (Whose::Pacos, true) => t!("dress.his_bubble_on"),
                    (Whose::Pacos, false) => t!("dress.his_bubble_off"),
                    (Whose::Both, true) => t!("dress.bubbles_on"),
                    (Whose::Both, false) => t!("dress.bubbles_off"),
                }
                .to_string()
            }
            Wish::Color(part, color) => {
                let all = &mut look.colors;
                let what = match part {
                    Part::Background => {
                        // What is on it goes along, or nothing stands out.
                        all.background = color;
                        let (white, black) = (Rgb(255, 255, 255), Rgb(0, 0, 0));
                        // 4.5 is the contrast that guidelines ask for so that
                        // text is easy to read.
                        if all.text.contrast(color) < 4.5 {
                            let light = white.contrast(color) > black.contrast(color);
                            all.text = if light { white } else { black };
                        }
                        all.panel = color.mix(all.text, 0.05);
                        all.line = color.mix(all.text, 0.2);
                        "background"
                    }
                    Part::Text => {
                        all.text = color;
                        "text"
                    }
                    Part::Bubble => {
                        all.bubble = color;
                        let (light, dark) = (Rgb(250, 250, 250), Rgb(20, 22, 26));
                        all.bubble_text = match light.contrast(color) >= dark.contrast(color) {
                            true => light,
                            false => dark,
                        };
                        "bubble with your words"
                    }
                    Part::HisBubble => {
                        all.answer = Some(color);
                        look.his_bubble = true;
                        "bubble with my words"
                    }
                    Part::Accent => {
                        all.accent = color;
                        "highlight"
                    }
                };
                look.name = "Mine".into();
                t!("dress.the_has_that_color_now", what = what)
            }
        };
        if look == before {
            return Reply::say(t!("dress.it_already_looks_like_that"));
        }
        // Only warn when this change made it hard to read, not when it was so
        // before.
        let warns = look
            .hard_to_read()
            .filter(|_| before.hard_to_read().is_none());
        if let Err(e) = look.save() {
            return Reply::sorry(t!("dress.i_couldnt_keep_that", e = e));
        }
        let back = before.way_back(&look);
        let mut says = says;
        let but = warns.map(|what| t!("dress.will_be_hard_to_read_ctrl", what = what));
        let but = but.unwrap_or_default();
        says += &but;
        self.remember_change(
            &says,
            "the look of the Smart Terminal".into(),
            Vec::new(),
            vec![format!("{LOOK}{back}")],
        )
        .in_a_word(t!("few_words.done"), &but)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves what each sentence is read as, and that the look of the rest of
    /// the computer is left alone.
    #[test]
    fn listens_only_when_it_is_meant() {
        for (text, wish) in [
            ("use the pine look", Some(Wish::Ready("Pine"))),
            ("make the smart terminal light", Some(Wish::Ready("Day"))),
            (
                "can you give talkos a christmas theme",
                Some(Wish::Ready("Pine")),
            ),
            ("high contrast colors please", Some(Wish::Ready("Contrast"))),
            ("make paco's text bigger", Some(Wish::Bigger(1.15))),
            ("smart terminal text size 130%", Some(Wish::Size(1.3))),
            ("back to the normal look", Some(Wish::Normal)),
            (FOLLOW, Some(Wish::Follows(true))),
            (DONT_FOLLOW, Some(Wish::Follows(false))),
            ("stop following light mode", Some(Wish::Follows(false))),
            ("turn on dark mode", None),
            ("which looks do you have?", Some(Wish::Which)),
            (
                "make my bubble green",
                Some(Wish::Color(Part::Bubble, Rgb(38, 140, 80))),
            ),
            (
                "make your bubble blue",
                Some(Wish::Color(Part::HisBubble, Rgb(40, 100, 200))),
            ),
            (
                "make your bubble dark blue",
                Some(Wish::Color(Part::HisBubble, Rgb(22, 55, 110))),
            ),
            (
                "I don't like the bubble around what you say",
                Some(Wish::Bubbles(Whose::Pacos, false)),
            ),
            (
                "take the bubble off paco",
                Some(Wish::Bubbles(Whose::Pacos, false)),
            ),
            (
                "I don't want a bubble around me, turn it off",
                Some(Wish::Bubbles(Whose::Theirs, false)),
            ),
            ("debubble the ai", Some(Wish::Bubbles(Whose::Pacos, false))),
            (
                "put the bubbles back",
                Some(Wish::Bubbles(Whose::Both, true)),
            ),
            (
                "smart terminal background #102030",
                Some(Wish::Color(Part::Background, Rgb(16, 32, 48))),
            ),
            (
                "use the font Ubuntu Mono in the smart terminal",
                Some(Wish::Font("Ubuntu Mono".into())),
            ),
            // About the rest of the computer, or about nothing of this.
            ("dark mode", None),
            ("switch to the dark theme", None),
            ("give me the white look back", None),
            ("make all windows dark colors", None),
            ("make the text bigger", None),
            ("change the background to black", None),
            ("look at my screen", None),
            ("how does it look outside", None),
            ("look for the red folder", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
    }
}

// END OF FILE
