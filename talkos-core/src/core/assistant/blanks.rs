// ============================================================================
// File: talkos-core/src/core/assistant/blanks.rs
// Module: Blanks (what the tools with fixed choices have in common)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "do_it" took one sentence for everything, and nobody could see what was in
// it. So each kind of thing he can do has a tool of its own now, called a
// folder: Plans, Music, Lists and so on. The AI fills in a few blanks, and the
// code does what stands in them. This file holds what every folder needs.
//
//   - No sentence in between: a blank is a word from a fixed list, a name or a
//     time. Nothing is guessed from it. A word that isn't on the list does
//     nothing, and the AI is told which ones there are.
//   - One file per folder: plans.rs, music.rs and the others turn the blanks
//     into an action. What carries it out is the code that did it before.
//   - Looked at first: a folder says "done" only when the code has seen that it
//     is so. Everything it hands back stands word for word in says.toml.
//   - How it fits in: with_tools.rs lists the folders for the AI and calls
//     them. do_it asks folder_for() and sends an order on to its folder.
// ============================================================================

use super::backup_tool;
use super::chat_tool;
use super::engine::{Assistant, Session};
use super::lists;
use super::music;
use super::paco;
use super::programs;
use super::reply::{Choice, Reply};
use super::undo_tool;
use super::weather_tool;
use super::window_tool;
use super::with_tools::{ForTheWindow, Found, Ran};
use crate::t;
use serde_json::{json, Value};

// ============================================================================
// Constants
// ============================================================================

pub(super) const PLANS: &str = "plans";
pub(super) const MUSIC: &str = "music";
pub(super) const LISTS: &str = "lists";
pub(super) const WINDOWS: &str = "windows";
pub(super) const PROGRAMS: &str = "programs";
pub(super) const WEATHER: &str = "weather";
pub(super) const CHATS: &str = "chats";
pub(super) const PHRASES: &str = "phrases";
pub(super) const PACO: &str = "paco";
pub(super) const UNDO: &str = "undo";
pub(super) const BACKUPS: &str = "backups";

/// Every folder, by the name that the AI knows.
pub(super) const ALL: &[&str] = &[
    PLANS, MUSIC, LISTS, WINDOWS, PROGRAMS, WEATHER, CHATS, PHRASES, PACO, UNDO, BACKUPS,
];

/// So many things at most stand in a list that the AI gets.
pub(super) const AT_MOST: usize = 10;

// ============================================================================
// The blanks, for the AI
// ============================================================================

/// What goes into a blank.
pub(super) enum Takes {
    /// One of these and nothing else.
    OneOf(&'static [&'static str]),
    /// A name, a time or a text. The words say which.
    Words(fn() -> &'static str),
}

/// Builds what the AI reads about the blanks of a folder: the name of each and
/// what goes into it. `needed` are those that can't stay empty.
pub(super) fn inputs(blanks: &[(&str, Takes)], needed: &[&str]) -> Value {
    let each = blanks.iter().map(|(name, takes)| {
        let about = match takes {
            Takes::OneOf(all) => json!({ "type": "string", "enum": all }),
            Takes::Words(says) => json!({ "type": "string", "description": says() }),
        };
        (name.to_string(), about)
    });
    let each: serde_json::Map<String, Value> = each.collect();
    json!({ "type": "object", "properties": each, "required": needed })
}

// ============================================================================
// Reading what it filled in
// ============================================================================

/// Why nothing was done.
#[derive(Debug)]
pub(super) enum Stop {
    /// The AI gets exactly these words.
    Exact(String),
    /// Why the code that does it couldn't, in the frame that every tool has.
    Why(String),
}

/// What came of a folder.
pub(super) type Did = Result<Found, Stop>;

/// Hands on what came of a folder the way every tool does.
pub(super) fn as_ran(did: Did) -> Ran {
    match did {
        Ok(found) => Ok(found),
        Err(Stop::Exact(says)) => Ok(Found {
            nothing_done: true,
            ..Found::facts(says)
        }),
        Err(Stop::Why(why)) => Err(why),
    }
}

/// Returns what stands in a blank, or None when it is empty. A number may come
/// without quotes.
pub(super) fn text(input: &Value, name: &str) -> Option<String> {
    let text = match &input[name] {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// Returns which one of `all` stands in a blank, or None when it is empty.
/// Spaces, dashes and capitals make no difference: "shutdown" is "shut down".
pub(super) fn one_of(
    folder: &str,
    input: &Value,
    name: &str,
    all: &'static [&'static str],
) -> Result<Option<&'static str>, Stop> {
    let Some(said) = text(input, name) else {
        return Ok(None);
    };
    match in_a_list(&said, all) {
        Some(one) => Ok(Some(one)),
        None => Err(only_can(folder, all)),
    }
}

/// Returns the word of a list that is meant.
fn in_a_list(said: &str, all: &'static [&'static str]) -> Option<&'static str> {
    let plain = |text: &str| -> String {
        let letters = text.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let said = plain(said);
    all.iter().find(|one| plain(one) == said).copied()
}

/// Puts a word that stands in "do" and belongs into "what" where it belongs:
/// "do: shut down" is meant as "do: new, what: shut down".
///
/// A small model mixes the two up, and both are fixed lists, so there is nothing
/// to guess. Only when "what" is empty or says the same.
pub(super) fn sorted(
    input: &Value,
    to_do: &'static [&'static str],
    what: &'static [&'static str],
    instead: &str,
) -> Value {
    let mut input = input.clone();
    let Some(said) = text(&input, "do").filter(|said| in_a_list(said, to_do).is_none()) else {
        return input;
    };
    let belongs = in_a_list(&said, what);
    let there = text(&input, "what").and_then(|there| in_a_list(&there, what));
    if let Some(belongs) = belongs.filter(|one| there.is_none_or(|there| there == *one)) {
        input["do"] = instead.into();
        input["what"] = belongs.into();
    }
    input
}

/// Whether the AI only wanted to see something. Nothing is done by that.
pub(super) fn only_shows(input: &Value) -> bool {
    text(input, "do").is_some_and(|what| what.starts_with("show"))
}

/// Returns what stands in a blank that has to be filled in.
pub(super) fn needed<T>(found: Option<T>, name: &str) -> Result<T, Stop> {
    found.ok_or_else(|| missing(name))
}

// ============================================================================
// What the AI hears when nothing was done
// ============================================================================

/// The sentence that ends most of these: ask them, with the best guess on a
/// button.
pub(super) fn ask() -> &'static str {
    t!("folders.ask")
}

/// A blank is empty that has to be filled in.
pub(super) fn missing(blank: &str) -> Stop {
    Stop::Exact(t!("folders.missing", blank = blank, ask = ask()))
}

/// The word isn't on the list.
pub(super) fn only_can(folder: &str, all: &[&str]) -> Stop {
    let choices = all.join(", ");
    Stop::Exact(t!("folders.only_can", folder = folder, choices = choices))
}

/// The order belongs to another tool.
pub(super) fn use_the_tool(folder: &str) -> Stop {
    Stop::Exact(t!("folders.use_the_tool", folder = folder))
}

/// Nothing is called that. `all` is what there is.
pub(super) fn not_there(what: &str, all: &[String]) -> Stop {
    let all = match all.is_empty() {
        true => t!("folders.nothing").to_string(),
        false => some_of(all),
    };
    Stop::Exact(t!("folders.not_there", what = what, all = all, ask = ask()))
}

/// It could be any of these.
pub(super) fn several_fit(all: &[String]) -> Stop {
    let all = some_of(all);
    Stop::Exact(t!("folders.several_fit", all = all, ask = ask()))
}

/// It was told to do it, and nothing shows whether it did.
pub(super) fn not_seen() -> Found {
    Found::facts(t!("folders.not_seen"))
}

fn some_of(all: &[String]) -> String {
    let some: Vec<&str> = all.iter().take(AT_MOST).map(String::as_str).collect();
    some.join(", ")
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns which folder an order in words belongs to, or None when it has
    /// none and stays with do_it.
    pub(super) fn folder_for(&self, order: &str) -> Option<&'static str> {
        self.folder_of(order, self.is_about_himself(order))
    }

    /// The same without a look at the menu, which asks the computer how it is
    /// set and takes a moment. It misses only buttons of Paco's own settings.
    pub(super) fn folder_by_its_words(&self, order: &str) -> Option<&'static str> {
        self.folder_of(order, paco::is_its(order))
    }

    fn folder_of(&self, order: &str, is_about_himself: bool) -> Option<&'static str> {
        let is_its_own = [
            (PLANS, self.is_a_plan(order)),
            // "Go back to before the update" is no desktop.
            (BACKUPS, backup_tool::is_its(order)),
            (MUSIC, music::is_its(order)),
            (LISTS, lists::is_its(order)),
            (WINDOWS, window_tool::is_its(order)),
            (PROGRAMS, programs::is_its(order)),
            (WEATHER, weather_tool::is_its(order)),
            (CHATS, chat_tool::is_its(order)),
            (PHRASES, self.is_a_phrase(order)),
            (PACO, is_about_himself),
            (UNDO, undo_tool::is_its(order)),
        ];
        let mut all = is_its_own.into_iter();
        all.find_map(|(folder, is_its)| is_its.then_some(folder))
    }

    /// Hands on what the code that did it says, in its own words. A question of
    /// it goes to them as it is.
    pub(super) fn hands_on(&mut self, session: &mut Session, reply: Reply) -> Did {
        let this_chat = self.conversation;
        self.came_of(session, reply, this_chat).map_err(Stop::Why)
    }

    /// The same as waits_for_them(), for what is over at once: only a question
    /// of theirs stands in its way.
    pub(super) fn waits_for_a_yes(&mut self, order: &str) -> Option<Did> {
        let waits = self.waits_for_a_word(order.to_string());
        if waits.is_none() {
            // What it is about to do, for when they say the same words again.
            self.in_an_order = Some(order.to_string());
        }
        waits.map(|waits| waits.map_err(Stop::Why))
    }

    /// Returns what stands in the way of doing something right now, or None when
    /// it can go on.
    ///
    /// A question changes nothing before they said so. And where others' words
    /// stand in the chat, what stays for later is put to them. `order` is the
    /// same in words, for the button.
    pub(super) fn waits_for_them(&mut self, order: &str) -> Option<Did> {
        match self.is_for_them_to_say(order) {
            true => Some(Ok(Found::asks(self.ask_whether(order, order.to_string())))),
            false => self.waits_for_a_yes(order),
        }
    }
}

/// Something is so now, in the words of the code that did it. `line` is ours and
/// stands under the answer with the buttons of that code.
pub(super) fn changed(reply: Reply, line: String) -> Found {
    Found {
        offers: reply.choices,
        for_the_window: ForTheWindow::changed(line),
        ..Found::done(reply.text)
    }
}

/// Something is so now. `facts` is for the AI, `line` is ours and stands under
/// the answer with these buttons.
pub(super) fn done(facts: String, line: String, buttons: Vec<Choice>) -> Found {
    Found {
        facts,
        told: line.clone(),
        offers: buttons,
        for_the_window: ForTheWindow::changed(line),
        ..Found::default()
    }
}

/// The code that did it says why it couldn't.
pub(super) fn because(reply: Reply) -> Stop {
    Stop::Why(reply.text)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A word is taken for the one it means, and another one does nothing.
    #[test]
    fn a_choice_is_one_of_the_list_or_nothing() {
        const DO: &[&str] = &["show", "shut down"];
        let read = |said: Value| one_of("plans", &json!({ "do": said }), "do", DO);
        assert_eq!(read(json!("Shut-Down")).ok().flatten(), Some("shut down"));
        assert_eq!(read(json!("")).ok().flatten(), None);
        assert_eq!(read(json!(null)).ok().flatten(), None);
        let Err(Stop::Exact(says)) = read(json!("explode")) else {
            panic!("it took a word that isn't there");
        };
        assert_eq!(
            says,
            "Nothing was done. plans can only do: show, shut down."
        );
    }

    /// A word in the wrong one of two lists goes where it belongs, and nothing
    /// else is moved.
    #[test]
    fn a_word_in_the_wrong_blank_finds_its_own() {
        const DO: &[&str] = &["new", "cancel"];
        const WHAT: &[&str] = &["alarm", "timer"];
        let sort = |input: Value| sorted(&input, DO, WHAT, "new");
        let right = json!({ "do": "new", "what": "timer", "when": "5 minutes" });
        assert_eq!(sort(json!({ "do": "timer", "when": "5 minutes" })), right);
        assert_eq!(sort(right.clone()), right);
        let both = json!({ "do": "timer", "what": "alarm" });
        assert_eq!(sort(both.clone()), both);
        let strange = json!({ "do": "sing" });
        assert_eq!(sort(strange.clone()), strange);
    }

    /// A number without quotes is as good as one with them.
    #[test]
    fn a_number_is_read_with_or_without_quotes() {
        let input = json!({ "number": 7, "about": " tea " });
        assert_eq!(text(&input, "number").as_deref(), Some("7"));
        assert_eq!(text(&input, "about").as_deref(), Some("tea"));
        assert_eq!(text(&input, "when"), None);
    }
}

// END OF FILE
