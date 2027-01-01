// ============================================================================
// File: talkos-core/src/core/assistant/asked_there.rs
// Module: Asked in the Menu
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers what is typed or said on a page of the settings menu, in the line at
// its bottom.
//
//   - The page helps: which page is open, and which setting they were on, says
//     most of it already. So "what does this do?" and "turn it off" are about
//     that.
//   - No model when none is needed: what the page explains itself comes from
//     the page, and an order goes the same way as a press on its button.
//   - How it fits in: talkos-service calls asked_in_the_menu(). What is not
//     about the page goes on to handle(), like in the chat.
//   - Private: names of chats and folders are left out of what a model gets.
//     The question goes to a model on this computer, or to the cloud only when
//     the user shares such things.
// ============================================================================

use super::again::{CHATTER, IT};
use super::brain::{Carries, NoAnswer, Question, Task};
use super::engine::{Assistant, OnProgress, Session};
use super::just_happened::NOT_THERE;
use super::menu::{Choice, Kind, Menu, Row, Tab};
use super::reply::Reply;
use crate::core::ai_router::LlmChatMessage;
use crate::core::text::shorten;
use crate::t;
use serde::{Deserialize, Serialize};

/// Where in the menu they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    /// The page that is open, by its name.
    pub tab: String,
    /// The setting they looked at or touched last, counted from the top.
    #[serde(default)]
    pub row: Option<usize>,
}

// What a model is told before it gets the page.
const TO_READ_IT: &str = "They have the page of your settings below open, and ask about it. \
Answer from what stands there, in one or two short sentences and plain words. Say what a setting \
does for them, and never that you changed something.";

// ============================================================================
// Internal Helpers: Reading the Question
// ============================================================================

/// Returns the words of a text in small letters, without small talk.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '%')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .map(str::to_string)
        .collect()
}

/// Whether one of the words in `any` was said.
fn has(said: &[String], any: &[&str]) -> bool {
    said.iter().any(|w| any.contains(&w.as_str()))
}

/// They want to know something, and nothing should change. Such a word also
/// comes late: "huh, what is that", "i don't get it, why is it off".
///
/// Returns true when it is a question.
fn asks(said: &[String]) -> bool {
    const FIRST: &[&str] = &[
        "when", "who", "where", "is", "are", "does", "do", "did", "should", "tell", "will", "would",
    ];
    const ANYWHERE: &[&str] = &[
        "what",
        "what's",
        "whats",
        "why",
        "how",
        "which",
        "explain",
        "mean",
        "means",
        "difference",
    ];
    said.first().is_some_and(|w| FIRST.contains(&w.as_str())) || has(said, ANYWHERE)
}

/// They want to hear what something is, which the page says itself. "What time
/// is it" points at nothing here.
///
/// `by_name` tells whether they named a setting of this page. Then "what does
/// the dock do" is enough.
fn wants_it_explained(said: &[String], by_name: bool) -> bool {
    let what = has(said, &["what", "what's", "whats"]);
    let small = [
        "do", "does", "is", "are", "for", "here", "about", "mean", "means", "to", "happens",
        "happen", "if", "on", "off", "turn", "switch", "a", "the", "setting", "settings", "row",
        "one", "thing", "exactly", "me", "tell", "i", "can", "what", "what's", "whats", "page",
        "with", "of", "tab", "part", "huh", "all",
    ];
    has(said, &["explain", "mean", "means"])
        || what
            && said
                .iter()
                .all(|w| small.contains(&w.as_str()) || IT.contains(&w.as_str()))
        || by_name && what && has(said, &["do", "does", "for", "is"])
}

/// Words that name nothing.
const SMALL: &[&str] = &[
    "a", "an", "the", "of", "in", "on", "to", "when", "is", "his", "my", "your", "it", "for",
    "and", "at", "he", "i", "me", "with", "other",
];

/// Returns a word without its plural or possessive ending, to compare it with
/// another one.
fn stem(word: &str) -> String {
    let word = word.trim_end_matches("'s").trim_end_matches('s');
    word.trim_end_matches('\'').to_string()
}

// ============================================================================
// Internal Helpers: Finding the Setting
// ============================================================================

/// The setting whose name is in what they said. Most of its words have to be
/// there, and of two that fit the closer one is meant.
///
/// Returns its place in `rows`. None when no name fits, or when two fit equally
/// well.
fn named(rows: &[&Row], said: &[String]) -> Option<usize> {
    let said: Vec<String> = said.iter().map(|w| stem(w)).collect();
    let fits = |row: &Row| {
        let label: Vec<String> = words(&row.label)
            .iter()
            .filter(|w| !SMALL.contains(&w.as_str()))
            .map(|w| stem(w))
            .collect();
        let there = label.iter().filter(|w| said.contains(w)).count();
        // At least half of the words. The second number is larger for a shorter
        // name, so of two with the same count the shorter one wins.
        (there * 2 > label.len() || there > 0 && there * 2 == label.len())
            .then_some((there, usize::MAX - label.len()))
    };
    let found = rows.iter().enumerate();
    let mut found: Vec<_> = found.filter_map(|(i, row)| Some((fits(row)?, i))).collect();
    found.sort_by_key(|(fits, _)| std::cmp::Reverse(*fits));
    match found.as_slice() {
        [(first, _), (second, _), ..] if first == second => None,
        [(_, at), ..] => Some(*at),
        [] => None,
    }
}

/// The button that this order is a press on.
///
/// `said` holds the words of the order. None when it fits no button of this
/// setting.
fn button<'a>(row: &'a Row, said: &[String]) -> Option<&'a Choice> {
    const ON: &[&str] = &["on", "yes", "enable", "start", "allow", "activate"];
    const OFF: &[&str] = &[
        "off",
        "disable",
        "stop",
        "don't",
        "dont",
        "deactivate",
        "never",
    ];
    const TURNS: &[&str] = &["toggle", "flip", "opposite", "other"];
    match row.kind {
        Kind::Switch => {
            let at = match (has(said, OFF), has(said, ON)) {
                (true, _) => 0,
                (false, true) => 1,
                // TURNS stands for the other state, whatever it is now: 0
                // becomes 1, and 1 becomes 0.
                _ if has(said, TURNS) => 1 - row.now?.min(1),
                _ => return None,
            };
            row.choices.get(at)
        }
        Kind::Pick | Kind::Slide => {
            let fits = |choice: &&Choice| {
                let label = words(&choice.label);
                let one = |w: &String| {
                    let bare = w.trim_end_matches('%');
                    said.iter()
                        .any(|s| s == w || s.trim_end_matches('%') == bare)
                };
                !label.is_empty() && label.iter().all(one)
            };
            let all: Vec<&Choice> = row.choices.iter().filter(fits).collect();
            // "In the cloud" is also in "here first, then in the cloud".
            all.into_iter().max_by_key(|c| c.label.len())
        }
        _ => None,
    }
}

// ============================================================================
// Internal Helpers: Answers From the Page
// ============================================================================

/// How it is set, for a setting that has a few ways to be.
///
/// Returns a sentence like "It's on", or None for one that has no state.
fn set_to(row: &Row) -> Option<String> {
    let now = row.now?;
    Some(match row.kind {
        Kind::Switch if now == 1 => t!("asked_there.its_on").to_string(),
        Kind::Switch => t!("asked_there.its_off").to_string(),
        Kind::Pick | Kind::Slide => t!("asked_there.set_to", now = row.choices.get(now)?.label),
        _ => return None,
    })
}

/// Returns what the page says about one setting, and how it is set. None when
/// the page has no explanation for it.
fn explained(row: &Row) -> Option<Reply> {
    let more = row.more.as_deref()?;
    let says = [Some(more.to_string()), set_to(row)];
    Some(Reply::say(
        says.into_iter().flatten().collect::<Vec<_>>().join(" "),
    ))
}

/// Returns the explanations of the whole page as details of one answer. None
/// when it has fewer than two.
fn whole_page(rows: &[&Row]) -> Option<Reply> {
    let lines: Vec<String> = rows
        .iter()
        .filter_map(|row| Some(format!("{}: {}", row.label, row.more.as_deref()?)))
        .collect();
    (lines.len() > 1).then(|| Reply::say(t!("asked_there.this_page")).details(lines.join("\n\n")))
}

/// The page in words, for a model.
fn as_text(tab: &Tab) -> String {
    let mut all = format!("Page \"{}\":\n", tab.title);
    for row in tab.sections.iter().flat_map(|s| &s.rows) {
        // Chats and folders have names of their own, and those stay here.
        let has_no_state = [Kind::Chat, Kind::More, Kind::Deeds, Kind::Link, Kind::Deed];
        if has_no_state.contains(&row.kind) {
            continue;
        }
        let labels: Vec<&str> = row.choices.iter().map(|c| c.label.as_str()).collect();
        let now = row.now.and_then(|now| labels.get(now));
        all += &format!("- {}", row.label);
        match row.kind {
            Kind::Switch => {
                all += if row.now == Some(1) {
                    " (on)"
                } else {
                    " (off)"
                }
            }
            _ if now.is_some() => {
                all += &format!(" ({} of: {})", now.unwrap_or(&""), labels.join(", "));
            }
            _ => (),
        }
        if let Some(more) = &row.more {
            all += &format!(": {more}");
        }
        all.push('\n');
    }
    all
}

/// Finds a page by its name, among the tabs and the pages for help.
fn page<'a>(menu: &'a Menu, name: &str) -> Option<&'a Tab> {
    menu.tabs
        .iter()
        .chain(&menu.help)
        .find(|tab| tab.name == name)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Typed or said on a page of the menu. The answer shows there too.
    ///
    /// `here` is where in the menu they are, and `text` is what they said.
    /// Returns the answer, or the result when it was an order.
    pub fn asked_in_the_menu(
        &mut self,
        session: &mut Session,
        here: &Here,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let said = words(text);
        let menu = self.menu();
        if let Some(tab) = page(&menu, &here.tab) {
            let rows: Vec<&Row> = tab.sections.iter().flat_map(|s| &s.rows).collect();
            let by_name = named(&rows, &said);
            // They point at the setting they were on when they say a word like
            // "it", or hardly anything.
            let points = has(&said, IT) || said.len() <= 2;
            let on = here.row.filter(|_| points);
            let row = by_name.or(on).and_then(|at| rows.get(at));
            let wants_it = wants_it_explained(&said, by_name.is_some());
            if asks(&said) {
                let reply = match row {
                    Some(row) if wants_it => explained(row),
                    None if wants_it && points => whole_page(&rows),
                    _ => None,
                };
                let reply = reply.or_else(|| self.about_the_page(tab, row.copied(), text));
                if let Some(reply) = reply {
                    self.was_answered_there(text, &reply);
                    return reply;
                }
            } else if let Some(press) = row.and_then(|row| button(row, &said)) {
                return self.picked_in_the_menu(session, &press.say, progress);
            }
        }
        // An answer to a question that waits, a number, or anything else that
        // can be said.
        self.in_the_menu = true;
        let reply = self.handle(session, text, progress);
        self.in_the_menu = false;
        reply
    }

    /// So that "and why is that?" has something to go on.
    fn was_answered_there(&mut self, text: &str, reply: &Reply) {
        self.remember("user", text, false);
        self.remember("assistant", &reply.text, false);
    }

    /// Asks a model about the page, and returns its answer.
    ///
    /// None when no model can be asked, or when it says that the question is
    /// not about this page. Then the message is handled like any other.
    fn about_the_page(&mut self, tab: &Tab, row: Option<&Row>, text: &str) -> Option<Reply> {
        let on = row.map_or(String::new(), |row| {
            format!("They are at \"{}\".\n", shorten(&row.label, 80))
        });
        let asked = format!(
            "{TO_READ_IT}\n\n{}\n{on}Their question: {text}\n\
             If that isn't about this page, write only {NOT_THERE}.",
            as_text(tab)
        );
        let question = Question {
            task: Task::Chat,
            messages: vec![
                LlmChatMessage::new("system", self.how_to_talk()),
                LlmChatMessage::new("user", asked),
            ],
            max_tokens: Some(120),
            ..Question::with(Carries::StaysHere("what is on a page of the settings"))
        };
        let answer = match self.brain.ask(&question, false, &mut |_| {}) {
            Ok(answer) => answer,
            Err(NoAnswer::NeedsConsent(_) | NoAnswer::Unavailable(_)) => return None,
        };
        let says = answer.text.trim();
        if says.is_empty() || says.to_uppercase().contains(NOT_THERE) {
            return None;
        }
        Some(Reply {
            source: answer.source,
            took_ms: answer.took_ms,
            ..Reply::say(says)
        })
    }
}

// END OF FILE
