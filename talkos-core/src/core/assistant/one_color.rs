//! One plain color for something that has a background: the desktop, or the
//! Smart Terminal itself.
//!
//! People have many names for these, so all of them are kept here, in one
//! place. "Background" and "screen" fit both. Then the one that was just
//! changed is meant, or the one that this person meant last time, and before
//! either is known, they are asked once.

use super::engine::Assistant;
use super::everyday::{code_of_color, COLORS};
use super::reply::Reply;
use crate::core::theme::Rgb;
use crate::core::undo::LOOK;
use crate::core::ways::How;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    Desktop,
    /// The Smart Terminal.
    Here,
    Either,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub of: Of,
    /// "dark blue"
    pub color: String,
    pub code: String,
    /// In their words, to know them again.
    pub said: String,
}

/// The longest first, so "the background of my desktop" is no background.
const NAMES: &[(Of, &[&str])] = &[
    (
        Of::Here,
        &[
            "smart terminal",
            "chat window",
            "this window",
            "your window",
            "your background",
            "your screen",
            "behind your words",
            "the chat",
            "yourself",
            "talkos",
            "paco's",
            "paco",
        ],
    ),
    (
        Of::Desktop,
        &[
            "desktop",
            "wallpaper",
            "home screen",
            "behind my icons",
            "behind the icons",
            "behind my files",
            "behind the files",
            "behind my windows",
            "behind the windows",
            "behind everything",
        ],
    ),
    (Of::Either, &["background", "backdrop", "screen"]),
];

/// Words around it that change nothing about what is meant.
const AROUND: &[&str] = &[
    "a",
    "all",
    "an",
    "and",
    "area",
    "as",
    "be",
    "bright",
    "but",
    "calm",
    "can",
    "change",
    "color",
    "colored",
    "colors",
    "colour",
    "coloured",
    "completely",
    "computer",
    "could",
    "deep",
    "do",
    "entire",
    "everything",
    "for",
    "fully",
    "give",
    "go",
    "have",
    "hey",
    "i",
    "i'd",
    "id",
    "in",
    "instead",
    "into",
    "is",
    "it",
    "its",
    "just",
    "let",
    "let's",
    "like",
    "love",
    "make",
    "me",
    "my",
    "nice",
    "no",
    "not",
    "now",
    "of",
    "on",
    "one",
    "only",
    "our",
    "paint",
    "photo",
    "picture",
    "image",
    "plain",
    "please",
    "prefer",
    "pure",
    "really",
    "put",
    "set",
    "should",
    "simple",
    "single",
    "solid",
    "some",
    "swap",
    "switch",
    "that",
    "the",
    "there",
    "this",
    "to",
    "totally",
    "turn",
    "ubuntu",
    "use",
    "want",
    "whole",
    "with",
    "would",
    "you",
    "your",
];
/// Someone who tells or asks something has no wish.
const TELLS: &[&str] = &[
    "what", "what's", "why", "which", "how", "when", "where", "who", "is", "are", "was", "did",
    "does", "do", "if",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'#".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 16 || words.first().is_some_and(|w| TELLS.contains(w)) {
        return None;
    }
    let mut left = format!(" {} ", words.join(" "));
    let mut take = |name: &str| {
        let with = format!(" {name} ");
        let there = left.contains(&with);
        while left.contains(&with) {
            left = left.replacen(&with, " ", 1);
        }
        there
    };
    let mut of = None;
    for (which, names) in NAMES {
        let named = names.iter().filter(|name| take(name)).count() > 0;
        match (named, of) {
            (false, _) => {}
            (true, None) => of = Some(*which),
            // "The background of my desktop"
            (true, Some(_)) if *which == Of::Either => {}
            // Both of them at once is more than this can do.
            (true, Some(_)) => return None,
        }
    }
    let of = of?;
    let mut colors: Vec<&str> = COLORS.iter().map(|(name, _)| *name).collect();
    colors.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let written = |w: &&str| {
        w.strip_prefix('#')
            .is_some_and(|c| c.len() == 6 && c.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let color = match words.iter().find(|w| written(w)) {
        Some(code) => {
            take(code);
            code.to_string()
        }
        None => colors.into_iter().find(|name| take(name))?.to_string(),
    };
    let rest: Vec<&str> = left.split_whitespace().collect();
    // "The desktop at work is blue" only tells something, and so does "the
    // desktop is blue".
    let tells = rest.contains(&"is") && !rest.contains(&"want");
    if tells || !rest.iter().all(|w| AROUND.contains(w)) {
        return None;
    }
    let code = code_of_color(&color).map_or_else(|| color.clone(), str::to_string);
    Some(Wish {
        of,
        color,
        code,
        said: words.join(" "),
    })
}

impl Assistant {
    pub(super) fn one_color(&mut self, wish: &Wish) -> Reply {
        let asked = std::mem::take(&mut self.asked_which_background);
        let of = match wish.of {
            Of::Either => self.the_one_just_colored().or_else(|| self.meant_before()),
            named => Some(named),
        };
        let Some(of) = of else {
            self.asked_which_background = Some(wish.said.clone());
            let color = &wish.color;
            return Reply::ask_back(t!("one_color.which"))
                .choice(
                    t!("one_color.the_desktop"),
                    format!("make the desktop {color}"),
                )
                .choice(
                    t!("one_color.the_smart_terminal"),
                    format!("make the smart terminal background {color}"),
                );
        };
        let mut reply = match (of, Rgb::read(&wish.code)) {
            (Of::Here, Some(color)) => self.dress(super::dress::Wish::Color(
                super::dress::Part::Background,
                color,
            )),
            _ => self.plain_background(&wish.color, &wish.code),
        };
        if let Some(said) = asked.filter(|_| reply.ok && wish.of != Of::Either) {
            // Kept with everything else that I know about how they talk, so
            // it can be seen and forgotten there.
            if let Err(e) = self
                .learned
                .pick_up(&said, &wish.said, How::Yes, &self.parts.memory)
            {
                self.log("WARN", &format!("their word isn't kept: {e}"));
                return reply;
            }
            // What is kept is said, with the way to the other one.
            reply.text.push(' ');
            reply.text.push_str(match of {
                Of::Here => t!("one_color.from_now_on_here"),
                _ => t!("one_color.from_now_on_desktop"),
            });
        }
        reply
    }

    /// "It" and "the background" are what was changed a moment ago.
    fn the_one_just_colored(&self) -> Option<Of> {
        let lately = chrono::Local::now() - chrono::Duration::minutes(10);
        let all = self.parts.undo.all();
        let last = all
            .iter()
            .rev()
            .find(|change| !change.undone && !change.own_code)
            .filter(|change| change.when > lately)?;
        if last.about == "background" {
            return Some(Of::Desktop);
        }
        last.undo
            .iter()
            .any(|step| step.starts_with(LOOK))
            .then_some(Of::Here)
    }

    fn meant_before(&self) -> Option<Of> {
        // An answer or a correction from any time, about any color.
        let pairs = self.learned.said_and_meant();
        pairs.iter().rev().find_map(|(said, meant)| {
            let unclear = understand(said).is_some_and(|w| w.of == Of::Either);
            let of = understand(meant).map(|w| w.of);
            of.filter(|of| unclear && *of != Of::Either)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_finds_what_it_is_for() {
        let (mut right, mut wrong, mut all) = (0, 0, 0);
        for line in include_str!("../../../tests/people/one_color_unseen.tsv").lines() {
            let mut cells = line.split('\t');
            let (Some(said), Some(of), Some(color)) = (cells.next(), cells.next(), cells.next())
            else {
                continue;
            };
            all += 1;
            let meant = match of {
                "desktop" => Some(Of::Desktop),
                "here" => Some(Of::Here),
                "which" => Some(Of::Either),
                _ => None,
            };
            let got = understand(said);
            let same = match (&got, meant) {
                (Some(got), Some(of)) => got.of == of && got.color == color,
                (got, meant) => got.is_none() && meant.is_none(),
            };
            right += usize::from(same);
            wrong += usize::from(!same && got.is_some());
        }
        println!("one color: {right} of {all}, {wrong} taken for something else");
        assert!(right >= 26 && wrong == 0, "{right} of {all}, {wrong} wrong");
    }
}
