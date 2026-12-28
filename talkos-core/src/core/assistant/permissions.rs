//! "Paco can't change any of this himself." What he may do is up to the
//! person: by a press of their own, or by words of their own that say so. A
//! guess at what somebody meant, a step that a model came up with, or a
//! command never opens anything.
//!
//! Also here: whether any Bash runs at all, and what the page about all of
//! this shows.

use std::collections::BTreeMap;

use super::engine::{Assistant, Session};
use super::menu::{self, Kind, Row, Section};
use super::reply::Reply;
use crate::core::exec::always::{self, Allowed};
use crate::core::exec::consent::Asking;
use crate::core::exec::floor::Reach;
use crate::core::exec::plan::Plan;
use crate::core::exec::safety::Risk;
use crate::core::paths;
use crate::core::settings::{Settings, Typos};
use crate::core::stores;
use crate::t;

/// The page with everything that somebody said "always" to.
pub(super) const ALWAYS: &str = "always";

/// Whether there is something that he may do now and could not before.
fn opens(before: &Settings, after: &Settings) -> bool {
    let open = |settings: &Settings| -> Vec<&'static str> {
        settings.opened_up().iter().map(|care| care.key).collect()
    };
    let was = open(before);
    let (old, new) = (&before.commands, &after.commands);
    let folders = &before.files.indexed_folders;
    let more = |old: bool, new: bool| new && !old;
    open(after).iter().any(|key| !was.contains(key))
        || after
            .files
            .indexed_folders
            .iter()
            .any(|folder| !folders.contains(folder))
        || after.files.may.iter().any(|(folder, may)| {
            let was = before.files.may.get(folder).copied();
            was.is_some_and(|was| *may > was)
        })
        || more(old.approved.files, new.approved.files)
        || more(old.approved.settings, new.approved.settings)
        || more(old.approved.deletes, new.approved.deletes)
        || more(old.approved.for_good, new.approved.for_good)
        || old.no_bash && !new.no_bash
        || new.password_lasts > old.password_lasts
        || more(old.ask == Asking::Less, new.ask == Asking::Less)
        || more(old.typos == Typos::Always, new.typos == Typos::Always)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BashWish(pub bool);

/// "Turn Bash off", "you may run Bash again".
pub(super) fn understand(text: &str) -> Option<BashWish> {
    let low = text.to_lowercase().replace(['\u{2019}', '\''], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|word| any.contains(word));
    if words.len() > 9 || !has(&["bash", "commands"]) || has(&["what", "how", "why", "show", "is"])
    {
        return None;
    }
    const SMALL: &[&str] = &[
        "bash",
        "commands",
        "command",
        "turn",
        "switch",
        "the",
        "all",
        "any",
        "please",
        "paco",
        "for",
        "me",
        "you",
        "can",
        "may",
        "to",
        "again",
        "of",
        "just",
        "whole",
        "function",
        "let",
        "allow",
        "allowed",
        "enable",
        "disable",
        "stop",
        "never",
        "dont",
        "not",
        "no",
        "run",
        "running",
        "off",
        "on",
        "cant",
        "entirely",
        "completely",
        "my",
        "more",
        "anymore",
        "are",
    ];
    if !words.iter().all(|word| SMALL.contains(word)) {
        return None;
    }
    let turned = has(&["turn", "switch"]);
    let runs = has(&["run", "running"]);
    let off = turned && has(&["off"])
        || has(&["disable"])
        || runs && has(&["stop", "never", "dont", "not", "no", "cant"]);
    let on = turned && has(&["on"])
        || has(&["enable"])
        || (runs || has(&["bash"])) && has(&["may", "can", "allow", "allowed", "let"]);
    match (off, on) {
        (true, _) => Some(BashWish(false)),
        (false, true) => Some(BashWish(true)),
        _ => None,
    }
}

impl Assistant {
    /// Do what someone may have meant. If that would let him do more than
    /// before, it is taken back: such a thing they say themselves.
    pub(super) fn on_a_guess(&mut self, work: impl FnOnce(&mut Self) -> Reply) -> Reply {
        let (settings, always) = (self.settings.clone(), self.parts.always.all());
        let before = std::mem::replace(&mut self.sensing, true);
        let reply = work(self);
        self.sensing = before;
        let more = self.parts.always.all().difference(&always).next().is_some();
        if !more && !opens(&settings, &self.settings) {
            return reply;
        }
        self.log("INFO", "taken back: a guess opens nothing");
        let back = settings.save().and_then(|()| {
            let now = self.parts.always.all();
            now.difference(&always)
                .try_for_each(|one| self.parts.always.take_off(one))
        });
        self.settings = settings;
        match back {
            Ok(()) => Reply::say(t!("permissions.say_it_yourself")),
            Err(e) => Reply::sorry(t!("engine.i_couldnt_save_that", e = e)),
        }
    }

    /// Whether a step would change what he may do. Only for steps that a model
    /// came up with: what they type themselves is their own.
    pub(super) fn reaches_his_rules(&self, session: &Session, plan: &Plan) -> bool {
        if plan.typed {
            return false;
        }
        let reach = Reach::of(&plan.commands, &self.cwd(session), &self.parts.home);
        // Words to him in a terminal count as theirs.
        let talks = |name: &String| ["talkos", "talkosd", "talkos-overlay"].contains(&&**name);
        // "command -v talkos" only looks where it is.
        let looks = |command: &String| {
            let bare = !command.contains(['|', ';', '&', '$', '`', '(', '\n']);
            let mut words = command.split_whitespace();
            let first = (words.next(), words.next());
            let asks = matches!(first.0, Some("which" | "whereis" | "type"))
                || matches!(first, (Some("command"), Some("-v" | "-V")));
            bare && asks
        };
        if plan.commands.iter().all(looks) {
            return false;
        }
        if reach.programs.iter().any(talks) {
            return true;
        }
        if plan.assess().risk <= Risk::ReadOnly {
            return false;
        }
        let unread = reach.unread.as_deref().unwrap_or_default();
        // The usual places as well: a step may name them, wherever mine are.
        let home = &self.parts.home;
        let rules = [
            paths::config_dir(),
            stores::at("always.json"),
            home.join(".config/talkos"),
            home.join(".local/share/talkos/always.json"),
        ];
        unread.contains("talkos") || rules.iter().any(|place| reach.touches(place))
    }

    /// What to say instead of running Bash, while that is switched off.
    pub(super) fn without_bash(&self) -> Option<Reply> {
        self.settings.commands.no_bash.then(|| {
            Reply::sorry(t!("permissions.bash_is_off"))
                .choice(t!("permissions.turn_it_on"), "turn bash on")
        })
    }

    /// The same for one line of theirs. What they press on the pages about
    /// their own data goes on: that is theirs with Bash off as well.
    pub(super) fn without_bash_for(&self, line: &str) -> Option<Reply> {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || " -".contains(c);
        let own = ["talkos delete ", "talkos export "];
        let line = line.trim();
        let is_own = own.iter().any(|start| line.starts_with(start)) && line.chars().all(is_plain);
        self.without_bash().filter(|_| !is_own)
    }

    pub(super) fn set_bash(&mut self, wish: BashWish) -> Reply {
        if wish.0 && !self.settings.commands.no_bash {
            return Reply::say(t!("permissions.bash_was_on"));
        }
        let mut settings = self.settings.clone();
        settings.commands.no_bash = !wish.0;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        match wish.0 {
            true => Reply::say(t!("permissions.bash_is_on")),
            false => Reply::say(t!("permissions.no_bash"))
                .choice(t!("engine.take_that_back"), "turn bash on"),
        }
    }

    /// Whether updates go ahead without a question.
    pub(super) fn updates_go_ahead(&self) -> bool {
        always::updates().is_subset(&self.parts.always.all())
    }

    pub(super) fn about_bash(&self) -> Vec<Row> {
        let count = self.said_always().len();
        let kinds = match count {
            0 => t!("permissions.none_yet").to_string(),
            _ => t!("permissions.kinds", count = count),
        };
        let mut list = menu::row(
            t!("permissions.always_allowed"),
            Kind::Opens,
            &[(kinds.as_str(), ALWAYS)],
            None,
        );
        list.more = Some(t!("menu_more.always_allowed").to_string());
        vec![
            menu::switch(
                t!("permissions.may_run_bash"),
                "turn bash off",
                "turn bash on",
                !self.settings.commands.no_bash,
            )
            .more(t!("menu_more.bash")),
            self.about_the_password(),
            list,
        ]
    }

    /// In words, with the day of the newest yes to it. One line for all that
    /// goes by the same name, like the steps of an update.
    fn said_always(&self) -> BTreeMap<String, Option<chrono::NaiveDate>> {
        let mut lines = BTreeMap::new();
        for (one, since) in self.parts.always.with_days() {
            let words = match &one {
                Allowed::Exactly(command) => command.clone(),
                other => other.in_words(),
            };
            let day = lines.entry(words).or_insert(since);
            *day = (*day).max(since);
        }
        lines
    }

    /// Above that list.
    pub(super) fn what_always_means(&self) -> &'static str {
        match self.parts.always.all().is_empty() {
            true => t!("permissions.nothing_yet"),
            false => t!("permissions.you_said_always"),
        }
    }

    pub(super) fn list_of_always(&self) -> Vec<Section> {
        let today = chrono::Local::now().date_naive();
        let lines = self.said_always().into_iter().map(|(words, since)| {
            let say = again(&words);
            let mut chars = words.chars();
            let first = chars.next().map(|c| c.to_uppercase().to_string());
            let label = [first.unwrap_or_default().as_str(), chars.as_str()].concat();
            let mut row = menu::row(
                &label,
                Kind::Acts,
                &[(t!("permissions.ask_again"), say.as_str())],
                None,
            );
            row.aside = since.map(|day| match day == today {
                true => t!("permissions.since_today").to_string(),
                false => t!(
                    "permissions.since",
                    day = super::read_in::date_in_words(day)
                ),
            });
            row
        });
        let lines: Vec<Row> = lines.collect();
        if lines.is_empty() {
            return Vec::new();
        }
        let all = menu::row(
            "",
            Kind::Acts,
            &[(t!("permissions.for_all_of_them"), "ask me again")],
            None,
        );
        vec![menu::section("", lines), menu::section("", vec![all])]
    }
}

/// What takes one line of the list back, by the name that stands there.
pub(super) fn again(words: &str) -> String {
    format!("ask me again before \"{words}\"")
}

/// The name in such a sentence.
pub(super) fn named(text: &str) -> Option<&str> {
    text.trim()
        .strip_prefix("ask me again before \"")?
        .strip_suffix('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_goes_off_and_on_by_asking() {
        for (text, on) in [
            ("turn bash off", false),
            ("turn off bash", false),
            ("switch the whole bash function off", false),
            ("disable bash", false),
            ("don't run commands for me", false),
            ("never run bash", false),
            ("you can't run commands anymore", false),
            ("turn bash on", true),
            ("you may run bash again", true),
            ("let paco run bash for me", true),
            ("enable bash", true),
        ] {
            assert_eq!(understand(text), Some(BashWish(on)), "{text}");
        }
        for text in [
            "how do i turn bash off",
            "what is bash",
            "run bash script.sh",
            "is bash on",
            "show the commands",
            "turn the wifi off",
            "bash",
            "stop showing me the commands",
            "commands",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    #[test]
    fn whatever_lets_him_do_more_is_noticed() {
        let closed = Settings::default();
        let with = |change: fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            settings
        };
        for (what, open) in [
            ("files", with(|s| s.commands.approved.files = true)),
            ("settings", with(|s| s.commands.approved.settings = true)),
            ("deletes", with(|s| s.commands.approved.deletes = true)),
            ("for good", with(|s| s.commands.approved.for_good = true)),
            ("asks less", with(|s| s.commands.ask = Asking::Less)),
            ("typos", with(|s| s.commands.typos = Typos::Always)),
            ("terminal", with(|s| s.terminal.watch = true)),
            (
                "a folder",
                with(|s| s.files.indexed_folders = vec!["~/Documents".into()]),
            ),
        ] {
            assert!(opens(&closed, &open), "{what}");
            assert!(!opens(&open, &closed), "{what} the other way");
            assert!(!opens(&open, &open), "{what} as it was");
        }
        let no_bash = with(|s| s.commands.no_bash = true);
        assert!(opens(&no_bash, &closed) && !opens(&closed, &no_bash));
    }

    #[test]
    fn a_line_of_the_list_names_itself() {
        for words in ["updating programs", "git push \"it\" --dry-run", "x"] {
            assert_eq!(named(&again(words)), Some(words));
        }
        assert_eq!(named("ask me again before updates"), None);
    }
}
