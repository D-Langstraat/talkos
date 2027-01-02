//! F1: what can be said, which keys there are, and what this is. The same
//! kind of menu as the one behind the time, made from the lists that the
//! answers in the chat are made from.

use super::abilities;
use super::brain::Task;
use super::engine::Assistant;
use super::menu::{Choice, Kind, Row, Section, Tab};
use super::own_keys;
use super::reply::Reply;
use crate::core::exec::situation;
use crate::core::settings::AiMode;
use crate::t;

pub const HELP: &str = "help";
pub const ABOUT: &str = "about";
const KEYS: &str = "keys";

/// "Help" or "about you", and which of the two parts that is.
pub(super) fn understand(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    match words.as_slice() {
        ["help"] | ["open" | "show", "help"] | ["open" | "show", "the" | "me", "help"] => {
            Some(HELP)
        }
        [.., "help", "menu" | "page"] | ["f1"] => (words.len() <= 5).then_some(HELP),
        ["about"] | ["about", "talkos" | "paco"] | [.., "about", "menu" | "page"] => {
            (words.len() <= 5).then_some(ABOUT)
        }
        _ => None,
    }
}

fn row(label: &str, kind: Kind, choice: &str, say: &str) -> Row {
    Row {
        label: label.to_string(),
        kind,
        choices: vec![Choice {
            label: choice.to_string(),
            say: say.to_string(),
        }],
        now: None,
        beside: None,
        about: None,
        more: None,
        aside: None,
    }
}

fn page(name: &str, title: &str, inside: Option<&str>, sections: Vec<Section>) -> Tab {
    Tab {
        name: name.to_string(),
        title: title.to_string(),
        sections,
        leads: None,
        note: None,
        inside: inside.map(str::to_string),
        example: None,
    }
}

fn only(rows: Vec<Row>) -> Vec<Section> {
    vec![Section {
        title: String::new(),
        rows,
    }]
}

/// A line for each group of skills, and the page that it opens. They stand in
/// the help and in the settings, `inside` the one of both that is meant.
pub(super) fn skill_pages(inside: &str) -> (Vec<Row>, Vec<Tab>) {
    let groups = abilities::groups();
    let lines = groups.iter().map(|(name, title, some)| Row {
        about: Some(some.to_string()),
        ..row(title, Kind::Opens, t!("help_menu.see"), name)
    });
    let pages = groups.iter().map(|(name, title, _)| {
        let rows = abilities::to_try(name)
            .map(|(what, say)| row(&what, Kind::Try, say, say))
            .collect();
        page(name, title, Some(inside), only(rows))
    });
    (lines.collect(), pages.collect())
}

impl Assistant {
    pub(super) fn help_menu(&self) -> Vec<Tab> {
        let (mut first, pages) = skill_pages(HELP);
        first.push(Row {
            about: Some(t!("help_menu.keys_in_short").to_string()),
            ..row(t!("help_menu.keys"), Kind::Opens, t!("help_menu.see"), KEYS)
        });
        let mut tabs = vec![
            page(HELP, t!("help_menu.help"), None, only(first)),
            page(
                ABOUT,
                t!("help_menu.about"),
                None,
                only(self.what_this_is()),
            ),
        ];
        tabs.extend(pages);
        let keys = own_keys::pairs()
            .map(|(keys, does)| row(does, Kind::Fact, &keys, ""))
            .collect();
        tabs.push(page(KEYS, t!("help_menu.keys"), Some(HELP), only(keys)));
        tabs
    }

    fn thinks_with(&self) -> String {
        let model = match self.settings.ai.mode {
            AiMode::Cloud => self.settings.cloud.model.clone(),
            _ => self.brain.model_for(Task::Chat).to_string(),
        };
        match (model.is_empty(), self.settings.ai.mode) {
            (true, _) => t!("help_menu.no_model").to_string(),
            (_, AiMode::Cloud) => t!("help_menu.in_the_cloud", model = model),
            _ => t!("help_menu.on_this_computer", model = model),
        }
    }

    pub(super) fn what_this_is_in_words(&self) -> Reply {
        let rows = self.what_this_is();
        let facts = rows.iter().filter(|row| row.kind == Kind::Fact);
        let lines: Vec<String> = facts
            .filter_map(|row| Some(format!("{}: {}", row.label, row.choices.first()?.label)))
            .collect();
        Reply::say(t!("engine.this_is_talkos_based_on_ubuntu")).details(lines.join("\n"))
    }

    /// What someone needs who asks for help elsewhere, and who made it.
    fn what_this_is(&self) -> Vec<Row> {
        let system = situation::system();
        let mut rows = vec![
            row(
                t!("help_menu.version"),
                Kind::Fact,
                &format!("TalkOS {}", crate::core::this_version()),
                "",
            ),
            row(t!("help_menu.based_on"), Kind::Fact, &system, ""),
            row(
                t!("help_menu.thinks_with"),
                Kind::Fact,
                &self.thinks_with(),
                "",
            ),
            row(t!("help_menu.license"), Kind::Fact, "Apache 2.0", ""),
            row(
                t!("help_menu.made_by"),
                Kind::Fact,
                "TacoShell Technologies",
                "",
            ),
        ];
        rows.push(row(
            "",
            Kind::Link,
            t!("help_menu.whats_new"),
            "what's new?",
        ));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_is_a_word_by_itself() {
        for (text, part) in [
            ("help", Some(HELP)),
            ("show me help", Some(HELP)),
            ("open the help menu", Some(HELP)),
            ("about talkos", Some(ABOUT)),
            ("help me with my letter", None),
            ("can you help me", None),
            ("tell me about talkos", None),
            ("remove the help icon", None),
            ("what is this movie about", None),
        ] {
            assert_eq!(understand(text), part, "{text}");
        }
    }
}
