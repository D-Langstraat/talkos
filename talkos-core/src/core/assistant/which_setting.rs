//! Which of Ubuntu's settings they mean.
//!
//! Ubuntu has more settings than fit in the short list that a sentence is read
//! with. So "don't dim the screen" came back as "make the screen brighter",
//! the nearest thing on that list. Here the names of all settings are held
//! against the words of the sentence. When one of them says more of it than
//! what was read, the few that fit best are shown once more, each with what it
//! can be, and the model only says which of them it is, or none. Those that lie
//! close to it in meaning are among them, for whoever knows no name.

use serde_json::json;

use super::brain::{json_in, Carries, Question, Task};
use super::engine::{might_be_an_order, wants_more_than, Assistant, OnProgress};
use super::reading;
use super::reply::Reply;
use super::Progress;
use crate::core::ai_router::LlmChatMessage;
use crate::core::desktop::{panels, preferences, what_they_do};
use crate::core::undo::Place;
use crate::t;

const SHOWN: usize = 5;

/// What they mean, after a second look.
pub(super) enum Meant {
    /// A change, in words that are understood.
    Change(String),
    /// An order for what is so already.
    IsSo(Box<Reply>),
    /// Something on a page of the settings that nothing here can change.
    On(panels::Panel),
    /// None of these, and not what it was taken for either.
    Neither,
}

/// One line of what the model picks from.
struct Line {
    says: String,
    can_be: Vec<String>,
    /// The same, the way it is shown.
    shown: Vec<String>,
    is: Is,
}

enum Is {
    Setting(&'static str),
    /// What the sentence was taken for before.
    Taken,
    On(panels::Panel),
}

impl Assistant {
    /// `request` is what the sentence was taken for. With `nothing_else`, no
    /// order fits it, and a page of the settings may still have it. Without
    /// `sure`, that was only the nearest thing.
    pub(super) fn which_setting(
        &mut self,
        text: &str,
        request: &str,
        nothing_else: bool,
        sure: bool,
        progress: OnProgress,
    ) -> Option<Meant> {
        if !self.parts.desktop.has_preferences() || text.split_whitespace().count() > 25 {
            return None;
        }
        // Read with every word of it, so there is nothing left to look at.
        let whole = |r: &reading::Reading| reading::left_anywhere(text, r).is_empty();
        if !nothing_else && request == text && reading::of(text).as_ref().is_some_and(whole) {
            return None;
        }
        // A rule that knows "the sound" hears no more than that in "the startup
        // sound".
        let request = &match reading::of(request) {
            Some(reading) if !nothing_else => reading::heard(request, &reading),
            _ if nothing_else => String::new(),
            _ => request.to_string(),
        };
        // Said as it stands, with every word of it known here.
        if let Some(way) = preferences::as_it_stands(text) {
            if preferences::as_it_stands(request).as_ref() == Some(&way) {
                return None;
            }
            self.log("INFO", &format!("a setting as it stands: {way}"));
            return Some(Meant::Change(way));
        }
        // An order may be for what is so already. Whoever only says what
        // bothers them wants it to be another way.
        let is_an_order = might_be_an_order(text) || preferences::starts_like_an_order(text);
        let near = self.settings_near(text, if sure { request } else { "" });
        if let Some(way) = near
            .first()
            .and_then(|name| Some((name, preferences::with_their_time(name, text)?)))
            .filter(|(name, _)| self.is_far_from(text, request, name))
            .map(|(_, way)| way)
        {
            self.log("INFO", &format!("a setting and how long: {way}"));
            return Some(Meant::Change(way));
        }
        let ones = preferences::ones_about(text, request, &near);
        // Only what this computer has, and how it is now.
        let ones: Vec<&str> = ones
            .into_iter()
            .filter(|name| self.may_be_about(text, name))
            .collect();
        let read = |place: &Place| self.hand().read(place).flatten();
        let is_now = |name: &str| preferences::is_now(name, read);
        let ones: Vec<(&str, String)> = ones
            .into_iter()
            .filter_map(|name| Some((name, is_now(name)?)))
            .take(SHOWN)
            .collect();
        let mut list: Vec<Line> = ones
            .iter()
            .map(|(name, now)| {
                let can_be = preferences::choices(name, text, if is_an_order { "" } else { now });
                let shown = in_sentences(name, &can_be);
                Line {
                    says: match what_they_do::of(name) {
                        Some(about) => t!(
                            "which_setting.a_setting",
                            name = name,
                            about = about,
                            now = now
                        ),
                        None => name.to_string(),
                    },
                    can_be,
                    shown,
                    is: Is::Setting(name),
                }
            })
            .collect();
        // What only has a page, by the names people have for it. "Connect to a
        // hidden network" is more than anything that was read out of it.
        let named = panels::named(text)
            .filter(|name| nothing_else || !request.contains(name))
            .filter(|name| !ones.iter().any(|(one, _)| one.contains(name)));
        let page = named.and(panels::sure(&(self.parts.panels)(), text));
        if list.is_empty() && page.is_none() {
            return None;
        }
        // Nothing that is known here, and a page that has it by its name.
        let by_all_of_it = named.is_some_and(|name| name.contains(' '));
        let holds = |page: &panels::Panel| by_all_of_it || !wants_more_than(page, text);
        if list.is_empty() && nothing_else && page.as_ref().is_some_and(holds) {
            return page.map(Meant::On);
        }
        // What it was taken for stays one of them, unless it says nothing of
        // what they named: "connect my VPN" for "connect to a hidden network".
        let of_that = |name: &str| name.split(' ').all(|word| request.contains(word));
        let misses_it = by_all_of_it && !named.is_some_and(of_that);
        // Nothing that is known here comes close, and a page has its name.
        let is_close = |me: &mut Self, name: &&str| me.is_far_from(text, "", name);
        if misses_it && !near.iter().any(|name| is_close(self, name)) {
            return page.map(Meant::On);
        }
        let closest = near.first().filter(|_| !nothing_else);
        let is_far = closest.is_some_and(|name| self.is_far_from(text, request, name));
        let taken = !nothing_else && !misses_it && !is_far;
        if taken {
            list.push(Line {
                says: request.to_string(),
                can_be: Vec::new(),
                shown: Vec::new(),
                is: Is::Taken,
            });
        }
        if let (Some(page), Some(name)) = (page, named) {
            // Named by more than one word it is likelier than the rest.
            let at = if by_all_of_it { 0 } else { list.len() };
            let line = Line {
                says: t!(
                    "which_setting.something_with",
                    name = name,
                    page = page.name,
                    others = panels::some_of(&page)
                ),
                can_be: Vec::new(),
                shown: Vec::new(),
                is: Is::On(page),
            };
            list.insert(at, line);
        }
        progress(Progress::Doing(
            t!("nearest.working_out_what_you_mean").into(),
        ));
        let lines: Vec<String> = list
            .iter()
            .enumerate()
            .map(|(i, line)| match line.can_be.is_empty() {
                true => format!("{}. {}", i + 1, line.says),
                false => format!("{}. {}: {}", i + 1, line.says, line.shown.join(" / ")),
            })
            .collect();
        self.log("INFO", &format!("settings to pick from: {ones:?}"));
        // Only what one of them can be, and nothing for the other lines.
        let mut to: Vec<&str> = vec![""];
        for one in list.iter().flat_map(|line| &line.shown) {
            if !to.contains(&one.as_str()) {
                to.push(one);
            }
        }
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("which_setting.pick_one")),
                LlmChatMessage::new(
                    "user",
                    t!("which_setting.said", text = text, list = lines.join("\n")),
                ),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": {
                    "number": { "type": "integer", "minimum": 0, "maximum": list.len() },
                    "to": { "type": "string", "enum": to }
                },
                "required": ["number", "to"]
            })),
            max_tokens: Some(60),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let answer = json_in(&answer.text);
        let number = usize::try_from(answer["number"].as_u64()?).ok()?;
        let Some(at) = number.checked_sub(1) else {
            return taken.then_some(Meant::Neither);
        };
        let to = answer["to"].as_str().unwrap_or_default().to_lowercase();
        let line = list.into_iter().nth(at)?;
        let meant = match line.is {
            Is::Taken => return None,
            Is::On(page) => Meant::On(page),
            Is::Setting(name) => {
                let now = ones.iter().find(|(one, _)| *one == name);
                let now = now.map(|(_, now)| now.as_str()).unwrap_or_default();
                let picked = line
                    .shown
                    .iter()
                    .position(|one| one.to_lowercase() == to.trim())?;
                let choice = line.can_be.get(picked)?;
                // "At the bottom right" is what they said, whatever was picked.
                let choice = said_in_words(text, &line.can_be).unwrap_or(choice);
                let other = line.can_be.iter().find(|one| *one != choice);
                match (choice == now, is_an_order) {
                    (true, true) => {
                        let reply = Reply::say(preferences::is_so_already(name, now));
                        let change = other.filter(|_| now == "on" || now == "off");
                        let change = change.and_then(|other| preferences::picked(name, other));
                        let label = match now {
                            "on" => t!("preferences.turn_it_off"),
                            _ => t!("preferences.turn_it_on"),
                        };
                        Meant::IsSo(Box::new(match change {
                            Some(change) => reply.choice(label, change),
                            None => reply,
                        }))
                    }
                    (true, false) => Meant::Change(preferences::picked(name, other?)?),
                    _ => Meant::Change(preferences::picked(name, choice)?),
                }
            }
        };
        self.log(
            "INFO",
            &match &meant {
                Meant::Change(way) => format!("the setting they mean: {way}"),
                Meant::IsSo(_) => "it is so already".to_string(),
                Meant::Neither => "none of the settings".to_string(),
                Meant::On(page) => format!("a setting on the {} page", page.name),
            },
        );
        Some(meant)
    }
}

/// "Turn it off" says little when the setting is one that stops something. So
/// where each way has a sentence, that is what is picked from.
fn in_sentences(name: &str, all: &[String]) -> Vec<String> {
    let said: Option<Vec<String>> = all
        .iter()
        .map(|choice| preferences::said_for(name, choice))
        .collect();
    said.unwrap_or_else(|| all.to_vec())
}

/// The one of these that stands in the sentence word for word, when no other
/// one does. "On" and "longer" stand in many sentences.
fn said_in_words<'a>(text: &str, all: &'a [String]) -> Option<&'a String> {
    const NOT_ONE: &[&str] = &[
        "on", "off", "bigger", "smaller", "longer", "shorter", "faster", "slower", "warmer",
        "cooler", "never", "none", "both", "usual",
    ];
    let low = format!(" {} ", text.to_lowercase());
    let said = |one: &&String| {
        !NOT_ONE.contains(&one.as_str()) && low.contains(&format!(" {} ", one.to_lowercase()))
    };
    let mut there = all.iter().filter(said);
    match (there.next(), there.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_they_said_is_what_it_is_set_to() {
        let all = ["top left", "top right", "bottom right"].map(String::from);
        let said = |text| said_in_words(text, &all).map(String::as_str);
        assert_eq!(
            said("new icons go at the bottom right"),
            Some("bottom right")
        );
        assert_eq!(said("not the top left but the top right"), None);
        assert_eq!(said("in some other corner"), None);
        assert_eq!(said_in_words("leave it on", &["on".to_string()]), None);
    }
}
