// ============================================================================
// File: talkos-core/src/core/assistant/paco.rs
// Module: Paco (the folder for his own settings)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Talk less", "no that's too short": the AI names the setting and the new
// value, and this file sets it the way a press in his menu does.
//
//   - The menu is the list: each setting here is a row of the menu, found by
//     what its button says. So a look or a choice that is new there is here
//     too, and there is no second list that could get old.
//   - Two have no row: how much he says after a change, and his jokes. They
//     have a few fixed words each.
//   - A value that one can't have changes nothing, and the AI gets those that
//     it can have.
//   - Looked at: afterwards the menu is read again. Its row has to stand on the
//     new value.
//   - The way back is the button that stood there before.
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Takes, PACO};
use super::copying;
use super::dress;
use super::engine::{Assistant, Session};
use super::few_words;
use super::intent::Intent;
use super::menu::{self, Choice, Row};
use super::reply::Reply;
use super::temper;
use super::understand::exactly;
use super::with_tools::{Found, Ran};
use crate::core::settings::AfterAChange;
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &["show", "change", "open menu"];
const WHAT: &[&str] = &[
    "look",
    "bubbles",
    "newest on top or bottom",
    "voice",
    "talk",
    "jokes",
    "thinking",
    "AI",
    "player line",
    "commands",
];

/// One button of each row in the menu that belongs to a setting. The row is
/// found by it, in any language.
const ROWS: &[(&str, &[&str])] = &[
    ("look", &["use the day look"]),
    (
        "bubbles",
        &["put the bubble back around paco", "put my bubble back"],
    ),
    ("newest on top or bottom", &["newest at the top"]),
    (
        "voice",
        &[
            "speak out loud",
            "set your voice to 50%",
            "use the local voice",
        ],
    ),
    ("thinking", &["set thinking to low"]),
    ("AI", &["local only"]),
    ("player line", &["show the player line"]),
    ("commands", &["always show the commands"]),
];

/// How much he says after a change, in the words for it.
const TALK: &[&str] = &["less", "more"];
/// What his jokes can be, with what is said for it.
const JOKES: &[(&str, temper::Wish)] = &[
    ("more", temper::Wish::Funnier),
    ("less", temper::Wish::LessFunny),
    ("off", temper::Wish::Jokes(false)),
    ("on", temper::Wish::Jokes(true)),
    ("serious", temper::Wish::Serious(true)),
];

/// Other words for the same value.
const SAME: &[(&str, &[&str])] = &[
    ("on", &["yes", "true", "show", "back", "enabled"]),
    (
        "off",
        &["no", "false", "hide", "none", "never", "gone", "disabled"],
    ),
    (
        "local",
        &["on this computer", "this computer", "here", "offline"],
    ),
    ("local first", &["here first", "both"]),
    ("cloud", &["in the cloud", "online"]),
    (
        "less",
        &[
            "shorter",
            "short",
            "fewer",
            "quiet",
            "brief",
            "low",
            "talk less",
        ],
    ),
    (
        "more",
        &[
            "longer",
            "long",
            "higher",
            "high",
            "talk more",
            "normal",
            "chatty",
        ],
    ),
];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let to = Takes::Words(|| t!("folders.paco_to"));
    blanks::inputs(
        &[
            ("do", Takes::OneOf(DO)),
            ("what", Takes::OneOf(WHAT)),
            ("to", to),
        ],
        &["do"],
    )
}

// ============================================================================
// Reading the blanks
// ============================================================================

/// Small letters, and only what counts of it.
fn plain(text: &str) -> String {
    let low = text.to_lowercase();
    let words = low
        .split(|c: char| !c.is_alphanumeric() && c != '%')
        .filter(|w| !w.is_empty() && !["the", "a", "at", "to", "look", "it"].contains(w));
    words.collect::<Vec<_>>().join(" ")
}

/// The one word that stands for this value, or the value itself.
fn one_word(to: &str) -> String {
    let low = to.trim().to_lowercase();
    let same = SAME
        .iter()
        .find(|(_, others)| others.contains(&low.as_str()));
    same.map_or(low, |(word, _)| word.to_string())
}

/// Returns which button of a row is meant by a value, or None.
fn button(row: &Row, to: &str) -> Option<usize> {
    let wanted = plain(to);
    if wanted.is_empty() {
        return None;
    }
    let by_label = |fits: &dyn Fn(&str) -> bool| {
        let mut all = row.choices.iter();
        all.position(|one| fits(&plain(&one.label)))
    };
    let other = plain(&one_word(to));
    // "Show it" and "Hide it" are on and off as well.
    let as_a_switch = || {
        let says = |one: &Choice, word: &str| plain(&one.label).split(' ').any(|w| w == word);
        let word = match other.as_str() {
            "on" => "show",
            "off" => "hide",
            _ => return None,
        };
        row.choices.iter().position(|one| says(one, word))
    };
    let in_the_order = || {
        // "local" is "On this computer" on the button, and "local only" in what
        // it says. The shortest one that has the word is the plainest.
        let has = |one: &Choice| {
            let say = plain(&one.say);
            say.split(' ').any(|w| w == other) || say.contains(&other)
        };
        let mut all: Vec<usize> = (0..row.choices.len()).collect();
        all.retain(|at| has(&row.choices[*at]));
        all.into_iter().min_by_key(|at| row.choices[*at].say.len())
    };
    by_label(&|label| label == wanted || label == other)
        .or_else(as_a_switch)
        .or_else(|| by_label(&|label| label.contains(&wanted)))
        .or_else(in_the_order)
}

/// The names of all buttons of a row. A slider has too many of them.
fn all_of(row: &Row) -> String {
    let labels: Vec<&str> = row.choices.iter().map(|one| one.label.as_str()).collect();
    match labels.as_slice() {
        [first, .., last] if labels.len() > blanks::AT_MOST => [first, " - ", last].concat(),
        all => all.join(", "),
    }
}

/// A row in one line: what it's called, how it is now and what it can be.
fn in_one_line(row: &Row) -> String {
    let now = row.now.and_then(|at| row.choices.get(at));
    let now = now.map_or("-", |one| one.label.as_str());
    t!(
        "folders.a_setting",
        name = row.label,
        now = now,
        all = all_of(row)
    )
}

/// Whether an order in words is one of the things of this folder: a button of
/// one of these rows, or what the two without a row understand.
pub(super) fn is_its(order: &str) -> bool {
    let low = order.trim().trim_end_matches(['.', '!']).to_lowercase();
    let is_known = ROWS
        .iter()
        .any(|(_, buttons)| buttons.contains(&low.as_str()));
    let of_his_looks = matches!(
        dress::understand(order),
        Some(dress::Wish::Ready(_) | dress::Wish::Bubbles(..))
    );
    is_known
        || of_his_looks
        || copying::newest_on_top(order).is_some()
        || matches!(exactly(order), Some(Intent::SetMode(_)))
        || few_words::understand(order).is_some()
        || temper::understand(order).is_some()
        || menu::understand(order).is_some()
        || super::thinking::understand(order).is_some()
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "paco".
    pub(super) fn in_paco(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.paco_by_blanks(session, input))
    }

    /// The same for an order that one of these buttons says now.
    pub(super) fn is_about_himself(&self, order: &str) -> bool {
        let low = order.trim().trim_end_matches(['.', '!']).to_lowercase();
        let says = |row: &Row| row.choices.iter().any(|one| one.say.to_lowercase() == low);
        is_its(order)
            || ROWS
                .iter()
                .any(|(name, _)| self.rows_of(name).iter().any(says))
    }

    /// The rows of the menu that belong to a setting.
    fn rows_of(&self, what: &str) -> Vec<Row> {
        let found = ROWS.iter().find(|(name, _)| *name == what);
        let buttons = found.map_or(&[][..], |(_, buttons)| buttons);
        let tabs = self.menu().tabs.into_iter();
        let all: Vec<Row> = tabs
            .flat_map(|tab| tab.sections)
            .flat_map(|section| section.rows)
            .collect();
        let has = |row: &&Row, button: &str| row.choices.iter().any(|one| one.say == button);
        let each = buttons
            .iter()
            .filter_map(|button| all.iter().find(|row| has(row, button)));
        each.cloned().collect()
    }

    fn paco_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let input = &blanks::sorted(input, DO, WHAT, "change");
        let to_do = needed(one_of(PACO, input, "do", DO)?, "do")?;
        let what = match one_of(PACO, input, "what", WHAT) {
            Ok(what) => what,
            Err(_) if to_do == "open menu" => None,
            Err(stop) => return Err(stop),
        };
        match to_do {
            "open menu" => {
                let reply = self.show_the_menu(&menu::Wanted::all_of_it());
                self.hands_on(session, reply)
            }
            "show" => Ok(Found::facts(self.how_he_is_set(what))),
            _ => {
                let what = needed(what, "what")?;
                let to = needed(text(input, "to"), "to")?;
                self.changes_himself(session, what, &to)
            }
        }
    }

    // -- show -------------------------------------------------------------------

    fn how_he_is_set(&mut self, what: Option<&str>) -> String {
        let these: Vec<&str> = match what {
            Some(what) => vec![what],
            None => WHAT.to_vec(),
        };
        let mut lines = Vec::new();
        for one in these {
            match one {
                "talk" => {
                    let now = match self.settings.paco.after_a_change {
                        AfterAChange::AWord => TALK[0],
                        AfterAChange::ASentence => TALK[1],
                    };
                    let all = TALK.join(", ");
                    lines.push(t!("folders.a_setting", name = one, now = now, all = all));
                }
                "jokes" => lines.push(self.temper(temper::Wish::HowAreYouSet, None).text),
                _ => lines.extend(self.rows_of(one).iter().map(in_one_line)),
            }
        }
        lines.join("\n")
    }

    // -- change -----------------------------------------------------------------

    fn changes_himself(&mut self, session: &mut Session, what: &str, to: &str) -> Did {
        let order = ["set ", what, " to ", to].concat();
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        match what {
            "talk" => {
                let how = match one_word(to).as_str() {
                    "less" => AfterAChange::AWord,
                    "more" => AfterAChange::ASentence,
                    _ => return Err(blanks::only_can("talk", TALK)),
                };
                let reply = self.set_after_a_change(how);
                self.hands_on(session, reply)
            }
            "jokes" => {
                let word = one_word(to);
                let wish = JOKES.iter().find(|(name, _)| *name == word);
                let number = word.parse::<u8>().ok().map(temper::Wish::Humor);
                let Some(wish) = wish.map(|(_, wish)| *wish).or(number) else {
                    let all: Vec<&str> = JOKES.iter().map(|(name, _)| *name).collect();
                    return Err(blanks::only_can("jokes", &all));
                };
                let reply = self.temper(wish, None);
                self.hands_on(session, reply)
            }
            _ => self.presses_a_button(session, what, to),
        }
    }

    /// Does what a press in the menu does, and looks whether the row stands on
    /// it then.
    fn presses_a_button(&mut self, session: &mut Session, what: &str, to: &str) -> Did {
        let rows = self.rows_of(what);
        // "50%" is the slider of his voice, and "on" the switch above it.
        let meant: Vec<(Row, usize)> = rows
            .iter()
            .filter_map(|row| Some((row.clone(), button(row, to)?)))
            .collect();
        let meant = match what {
            // Both bubbles at once, unless one of them was named.
            "bubbles" => meant,
            _ => meant.into_iter().take(1).collect(),
        };
        if meant.is_empty() {
            let all: Vec<String> = rows.iter().map(all_of).collect();
            return Err(blanks::only_can(what, &[all.join(", ").as_str()]));
        }
        let mut whole: Option<Reply> = None;
        let mut back: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        for (row, at) in &meant {
            let new = &row.choices[*at];
            let reply = self.as_settled(session, &new.say, &mut |_| {});
            if reply.asks || !reply.ok {
                return self.hands_on(session, reply);
            }
            if row.now != Some(*at) {
                lines.push(t!(
                    "folders.setting_line",
                    name = row.label,
                    now = new.label
                ));
                let before = row.now.and_then(|at| row.choices.get(at));
                back.extend(before.map(|one| one.say.clone()));
            }
            whole = Some(match whole {
                None => reply,
                Some(before) => before.and_then(reply),
            });
        }
        // The row has to stand on it now.
        let now = self.rows_of(what);
        let stands = |(row, at): &(Row, usize)| {
            let same = now.iter().find(|one| one.label == row.label);
            same.is_none_or(|one| one.now == Some(*at))
        };
        let Some(mut reply) = whole.filter(|_| meant.iter().all(stands)) else {
            return Ok(blanks::not_seen());
        };
        // Whoever answers may be another one now, and has no last word.
        if what == "AI" {
            return Ok(Found::asks(reply));
        }
        if lines.is_empty() {
            return self.hands_on(session, reply);
        }
        // One press brings one back. Two go back with what the code remembers.
        let has_undo = reply.choices.iter().any(|one| one.say == "undo that");
        if let ([before], false) = (back.as_slice(), has_undo) {
            reply = reply.choice(t!("folders.undo_button"), before.clone());
        }
        Ok(blanks::changed(reply, lines.join("\n")))
    }
}

// END OF FILE
