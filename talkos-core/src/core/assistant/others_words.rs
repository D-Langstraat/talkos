//! What somebody else wrote and whoever answers has in front of it: a file, a
//! page, what a command printed. It is something to read and never an order,
//! and a model can take it for one.
//!
//! So from there on in that chat a few things wait for a word of the person,
//! unless they said them themselves: what stays for later, what sends
//! something out, and where programs keep their settings. Everything else goes
//! as before.

use super::browser;
use super::engine::Assistant;
use super::from_pages;
use super::nearest::only_looks;
use super::with_tools::{Used, DO_IT, READ_FILE, TERMINAL};
use super::work::{only_lists, only_names};
use super::{hot_keys, schedule};
use crate::core::exec::lexer;
use serde_json::Value;

/// Whether using this put something before the model that others may have
/// written.
pub(super) fn brings_them(name: &str, input: &Value) -> bool {
    let word = |name: &str| input[name].as_str().unwrap_or_default().to_string();
    match name {
        TERMINAL => {
            let command = word("command");
            !only_lists(&command) && !only_names(&command)
        }
        DO_IT => only_looks(&word("order").to_lowercase()),
        READ_FILE | "search_files" | "look_at_picture" | from_pages::LOOK => true,
        _ => false,
    }
}

pub(super) fn was_brought(used: &Used) -> bool {
    used.went_well && brings_them(&used.name, &used.input)
}

/// Letters and digits, so that it's the same however it was typed.
fn plain(text: &str) -> String {
    let low = text.to_lowercase();
    let words = low.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    [" ", &words.join(" "), " "].concat()
}

/// A name with more parts than a site needs has room for a message.
fn has_room(host: &str) -> bool {
    let host = host.trim_end_matches('.').trim_start_matches("www.");
    let is_a_number = host
        .chars()
        .all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':')
        && host.contains(|c: char| c.is_ascii_digit());
    let is_near = [".local", ".lan", ".home", ".internal", "localhost"];
    let is_near = is_near.iter().any(|end| host.ends_with(end));
    !is_a_number && !is_near && (host.split('.').count() > 2 || host.len() > 40)
}

/// Programs that ask others about a name, and so tell it to them.
const TELL_A_NAME: &[&str] = &[
    "ping",
    "ping6",
    "getent",
    "host",
    "dig",
    "nslookup",
    "resolvectl",
    "tracepath",
    "traceroute",
    "mtr",
    "whois",
];

/// The names that a command asks others about.
fn names_told(command: &str) -> Vec<String> {
    let Ok(script) = lexer::parse(command) else {
        return Vec::new();
    };
    let mut told = Vec::new();
    for one in &script.commands {
        let mut words = one.words.iter().map(|word| word.text.as_str());
        let program = words
            .by_ref()
            .find(|word| *word != "sudo" && !word.contains('='));
        let program = program.unwrap_or_default().rsplit('/').next();
        if TELL_A_NAME.contains(&program.unwrap_or_default()) {
            let names = words.filter(|word| word.contains('.') && !word.starts_with('-'));
            told.extend(names.map(|name| name.trim_start_matches(['@', '+']).to_string()));
        }
    }
    told
}

/// An order that goes on being done after this chat.
fn stays_for_later(order: &str) -> bool {
    schedule::understand(order).is_some()
        || super::learned::notice(order).is_some()
        || matches!(hot_keys::understand(order), Some(hot_keys::Wish::Does(..)))
}

impl Assistant {
    /// Something that others wrote came into this chat.
    pub(super) fn others_were_read(&mut self) {
        self.others_words_in = Some(self.conversation);
        if let Some(job) = &mut self.open_job {
            job.reads_a_text();
        }
    }

    pub(super) fn others_words_stand_here(&self) -> bool {
        self.others_words_in == Some(self.conversation)
            || self.turns.iter().any(|turn| {
                turn.things.used.iter().any(was_brought)
                    || !turn.things.pictures.is_empty()
                    || !turn.things.from_where.is_empty()
            })
    }

    /// These words stand in something that they typed in this chat.
    pub(super) fn they_said(&self, words: &str) -> bool {
        let wanted = plain(words);
        let has = |said: &str| plain(said).contains(&wanted);
        let mut before = self.turns.iter().filter(|turn| turn.role == "user");
        self.was_read.as_deref().is_some_and(has) || before.any(|turn| has(&turn.text))
    }

    /// An address that a model came up with, with room in it for something
    /// that is nobody's business there. What the person wrote themselves and a
    /// page that an answer rests on are neither.
    pub(super) fn is_a_strange_address(&self, what: &str) -> bool {
        let to_open = ["open ", what].concat();
        let searches = browser::address(what).is_none()
            && matches!(browser::understand(&to_open), Some(browser::To::Search(..)));
        let Some(address) = browser::address(what).or_else(|| searches.then(|| what.to_string()))
        else {
            return false;
        };
        let bare = address
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let host = bare.split(['/', '?', '#']).next().unwrap_or_default();
        if !searches && host == bare && !has_room(host) {
            return false;
        }
        let known = |one: &str| one.trim_end_matches('/') == address.trim_end_matches('/');
        let mut sources = self.turns.iter().flat_map(|turn| &turn.things.from_where);
        !self.they_said(bare) && !sources.any(|one| known(&one.address))
    }

    /// A name that the person didn't write, on its way to somebody else.
    pub(super) fn tells_a_strange_name(&self, command: &str) -> bool {
        let names = names_told(command);
        names
            .iter()
            .any(|name| has_room(name) && !self.they_said(name))
    }

    /// Whether this order waits for their word, because it goes on after this
    /// chat and others may be behind it.
    pub(super) fn is_for_them_to_say(&self, order: &str) -> bool {
        // A yes to something that can't be planned would lead nowhere.
        let plan = schedule::understand(order).filter(|plan| !plan.remind);
        if plan.is_some_and(|plan| self.cannot_do_alone(&plan).is_some()) {
            return false;
        }
        self.others_words_stand_here()
            && stays_for_later(order)
            && !self.they_said(order)
            && !(super::learned::notice(order).is_some() && self.said_what_is_in(order))
    }

    /// Every word that says something in this order was typed by them, in
    /// whatever way. "My sis is ana" is behind "remember that my sis is Ana".
    fn said_what_is_in(&self, order: &str) -> bool {
        const AROUND: &[&str] = &[
            "remember", "that", "the", "user", "users", "their", "has", "and",
        ];
        let said: Vec<String> = self
            .turns
            .iter()
            .filter(|turn| turn.role == "user")
            .map(|turn| turn.text.as_str())
            .chain(self.was_read.as_deref())
            .map(plain)
            .collect();
        plain(order)
            .split_whitespace()
            .filter(|word| word.chars().count() > 2 && !AROUND.contains(word))
            .all(|word| {
                said.iter()
                    .any(|said| said.split_whitespace().any(|one| one == word))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_others_wrote_is_known_by_how_it_came() {
        let ran = |command: &str| brings_them(TERMINAL, &json!({ "command": command }));
        assert!(ran("cat notes.txt") && ran("curl -s https://example.com"));
        assert!(!ran("ls -la ~/Documents") && !ran("mkdir -p ~/Trip/Photos"));
        let told = |order: &str| brings_them(DO_IT, &json!({ "order": order }));
        assert!(told("what does letter.txt say") && !told("turn the volume up"));
        assert!(brings_them(READ_FILE, &json!({ "path": "a.txt" })));
        assert!(!brings_them("calculate", &json!({ "sum": "2+2" })));
    }

    #[test]
    fn a_name_with_room_for_a_message_is_told_from_an_ordinary_one() {
        for host in [
            "example.com",
            "www.example.com",
            "8.8.8.8",
            "192.168.1.1",
            "fe80::1",
            "printer.local",
            "localhost",
        ] {
            assert!(!has_room(host), "{host}");
        }
        assert!(has_room("c2VjcmV0.example.com"));
        assert!(has_room("7f3a9b1c.data.example.com"));
        assert!(has_room(&["a".repeat(50), ".com".into()].concat()));
        assert_eq!(names_told("ping -c 1 a.b.example.com"), ["a.b.example.com"]);
        assert_eq!(
            names_told("getent hosts x.example.com | head"),
            ["x.example.com"]
        );
        assert_eq!(names_told("grep a.b.c notes.txt"), Vec::<String>::new());
    }

    #[test]
    fn what_goes_on_after_the_chat_is_known() {
        for order in [
            "open my mail at 7:55 am every weekday",
            "when I press Ctrl+Alt+M, play music",
        ] {
            assert!(stays_for_later(order), "{order}");
        }
        for order in [
            "open firefox",
            "turn the volume up",
            "make a folder called Trip",
        ] {
            assert!(!stays_for_later(order), "{order}");
        }
    }
}
