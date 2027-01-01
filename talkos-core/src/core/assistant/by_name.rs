//! Opening something and changing a setting, asked for by name and value.
//! Whoever answers has read the sentence already. A second reading of its
//! words here would only find new ways to get them wrong.

use super::engine::{Assistant, Session};
use super::intent::{Intent, Zoom};
use super::reply::{Choice, Reply};
use super::with_tools::{text_in, ForTheWindow, Found, Ran};
use crate::core::desktop::{preferences, SystemAction};
use crate::core::exec::known_names::with_its_spaces;
use crate::core::settings::AiMode;
use crate::t;
use serde_json::{json, Value};

/// Those that no list of the desktop has, with what they can be.
const OTHERS: &[(&str, &str, &str)] = &[
    ("volume", "volume", "0 to 100, up, down, mute, unmute"),
    ("brightness", "brightness", "0 to 100, up, down"),
    ("wifi", "wifi", "on, off"),
    ("bluetooth", "bluetooth", "on, off"),
    ("dark mode", "dark_mode", "on, off"),
    ("do not disturb", "do_not_disturb", "on, off"),
    (NIGHT_LIGHT, "", "on, off"),
    (THINKS, "", "on this computer, in the cloud"),
    (EVERYTHING, "", "100, 125, 150, 200, bigger, smaller"),
];
const THINKS: &str = "where paco thinks";
const NIGHT_LIGHT: &str = "night light";
const EVERYTHING: &str = "size of everything on the screen";

/// Every setting that has a name here, and its values.
fn catalog() -> String {
    let own = OTHERS
        .iter()
        .map(|(name, _, can)| [name, ": ", can].concat());
    own.chain(preferences::with_their_values().filter(|line| {
        let name = line.split(':').next().unwrap_or_default();
        OTHERS.iter().all(|(other, ..)| *other != name)
    }))
    .collect::<Vec<_>>()
    .join("\n")
}

pub(super) fn inputs_of_a_setting() -> Value {
    json!({
        "type": "object",
        "properties": {
            "setting": { "type": "string", "description": t!("tools.which_setting", all = catalog()) },
            "to": { "type": "string", "description": t!("tools.what_it_becomes") },
        },
        "required": ["setting", "to"],
    })
}

/// Only what they are called. A value that one can't have comes back with
/// those that it can.
pub(super) fn inputs_in_short() -> Value {
    let all = catalog();
    let names = all.lines().filter_map(|line| line.split(':').next());
    let names = names.collect::<Vec<_>>().join(", ");
    json!({
        "type": "object",
        "properties": {
            "setting": { "type": "string", "description": t!("tools.which_setting_here", all = names) },
            "to": { "type": "string", "description": t!("tools.what_it_becomes_here") },
        },
        "required": ["setting", "to"],
    })
}

/// A setting and a value that both exist.
fn meant(setting: &str, to: &str) -> Option<Intent> {
    let setting = setting.trim().to_lowercase().replace('_', " ");
    let low = to.trim().to_lowercase();
    let low = match (setting.as_str(), low.as_str()) {
        ("volume" | "brightness", "bigger" | "more" | "higher") => "up".to_string(),
        ("volume" | "brightness", "smaller" | "less" | "lower") => "down".to_string(),
        _ => low,
    };
    let on = matches!(low.as_str(), "on" | "true" | "yes" | "dark");
    match setting.as_str() {
        NIGHT_LIGHT => Some(Intent::System(SystemAction::NightLight(on))),
        THINKS => Some(Intent::SetMode(match low.contains("cloud") {
            true => AiMode::Cloud,
            false => AiMode::Local,
        })),
        EVERYTHING => Some(Intent::Scale(match low.as_str() {
            "bigger" | "more" | "up" => Zoom::More,
            "smaller" | "less" | "down" => Zoom::Less,
            percent => Zoom::Percent(percent.trim_end_matches('%').trim().parse().ok()?),
        })),
        name => match OTHERS.iter().find(|(other, ..)| *other == name) {
            Some((_, action, _)) => Intent::from_model(action, &low),
            None => preferences::from_model(&[name, &low].join(" = ")).map(Intent::Change),
        },
    }
}

/// The same in the words of an order, for the next time they say it.
pub(super) fn as_an_order(input: &Value) -> Option<String> {
    if let Some(what) = input["what"].as_str() {
        return Intent::Open(what.trim().to_string()).in_words();
    }
    meant(input["setting"].as_str()?, input["to"].as_str()?)?.in_words()
}

/// The name of the setting and its value for something that is done already, the
/// way the AI would have asked for it. `order` is the same in words, for a value
/// that is a number. None when it isn't in the list.
pub(super) fn as_a_setting(intent: &Intent, order: &str) -> Option<Value> {
    let numbers = order
        .split(|c: char| !c.is_ascii_digit())
        .filter(|number| !number.is_empty());
    let numbers: Vec<&str> = numbers.collect();
    catalog().lines().find_map(|line| {
        let (name, values) = line.split_once(": ")?;
        let mut values = values.split(", ").map(str::trim).chain(numbers.clone());
        let to = values.find(|to| meant(name, to).as_ref() == Some(intent))?;
        Some(json!({ "setting": name, "to": to }))
    })
}

/// Why it didn't work, and what stands on the buttons under that.
fn with_what_helps(reply: Reply) -> String {
    let orders: Vec<String> = reply.choices.into_iter().map(|one| one.say).collect();
    match orders.is_empty() {
        true => reply.text,
        false => [
            reply.text.as_str(),
            t!("tools.what_helps"),
            &orders.join(" / "),
        ]
        .concat(),
    }
}

impl Assistant {
    /// What came of it, for whoever answers.
    pub(super) fn found_by_doing(&mut self, mut reply: Reply) -> Ran {
        if reply.asks {
            return Ok(Found {
                asks: Some(Box::new(reply)),
                ..Found::default()
            });
        }
        // Something that takes its time to open is no failure.
        let starts = std::mem::take(&mut self.on_its_way);
        match starts || (reply.ok && !reply.missed) {
            true => Ok(Found {
                for_the_window: ForTheWindow::of(&mut reply),
                offers: reply.choices,
                ..Found::done(reply.text)
            }),
            false => Err(with_what_helps(reply)),
        }
    }

    /// On a question nothing changes, unless it is asked for twice.
    pub(super) fn waits_for_a_word(&mut self, order: String) -> Option<Ran> {
        if self.may_do {
            return None;
        }
        Some(match std::mem::replace(&mut self.insists, true) {
            false => Err(t!("tools.nobody_said_so").to_string()),
            true => Ok(Found {
                asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                ..Found::default()
            }),
        })
    }

    pub(super) fn change_by_name(&mut self, session: &mut Session, input: &Value) -> Ran {
        let (setting, to) = (text_in(input, "setting")?, text_in(input, "to")?);
        let Some(intent) = meant(&setting, &to) else {
            let near = self.orders_near(&[setting.as_str(), &to].join(" "));
            return Err(t!(
                "tools.no_such_value",
                setting = setting,
                to = to,
                near = near
            ));
        };
        let order = intent.in_words();
        let order = order.unwrap_or_else(|| t!("tools.set_it_to", setting = setting, to = to));
        if let Some(waits) = self.waits_for_a_word(order) {
            return waits;
        }
        let elsewhere = matches!(intent, Intent::SetMode(_));
        let reply = self.act(session, intent, &mut |_| {});
        if elsewhere {
            // Whoever was asked is out of it now, and has no last word.
            return Ok(Found {
                asks: Some(Box::new(reply)),
                ..Found::default()
            });
        }
        self.found_by_doing(reply)
    }

    pub(super) fn open_by_name(&mut self, session: &mut Session, input: &Value) -> Ran {
        let what = with_its_spaces(&text_in(input, "what")?, &self.parts.home);
        let is_strange = self.is_a_strange_address(&what);
        if is_strange && (!self.may_do || self.others_words_stand_here()) {
            let order = ["open ", &what].concat();
            return Ok(Found {
                asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                ..Found::default()
            });
        }
        let reply = self.act(session, Intent::Open(what.clone()), &mut |_| {});
        if reply.asks || reply.choices.len() > 1 {
            // Several have that name, and the chat may say which one.
            session.pending = None;
            let all: Vec<&str> = reply
                .choices
                .iter()
                .map(|c: &Choice| c.label.as_str())
                .collect();
            return Err(t!(
                "tools.wants_to_know",
                question = reply.text,
                choices = all.join(" / ")
            ));
        }
        let ran = self.found_by_doing(reply);
        match ran {
            // It would look for another one step by step, for minutes.
            Err(why) if false && !what.contains(['/', '.']) => {
                Err([&why, "\n", &self.programs_in_words(&what)].concat())
            }
            ran => ran,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_that_is_named_can_be_set() {
        for (setting, to) in [
            ("volume", "50"),
            ("volume", "mute"),
            ("volume", "smaller"),
            ("dark mode", "on"),
            ("night light", "off"),
            (EVERYTHING, "125%"),
            ("where Paco thinks", "on this computer"),
            ("text size", "bigger"),
            ("text size", "125%"),
        ] {
            assert!(meant(setting, to).is_some(), "{setting} = {to}");
        }
        assert_eq!(meant("volume", "blue"), None);
        assert_eq!(meant("taste of the coffee", "on"), None);
    }

    /// The list goes along with the skills, so what it says has to be true.
    #[test]
    fn each_value_in_the_list_is_one_it_can_have() {
        for line in preferences::with_their_values() {
            let (name, values) = line.split_once(": ").expect("a name and its values");
            for to in values
                .split(", ")
                .filter(|to| !to.contains(" to ") && !to.starts_with("a number"))
            {
                assert!(meant(name, to).is_some(), "{name} = {to}");
            }
        }
    }
}
