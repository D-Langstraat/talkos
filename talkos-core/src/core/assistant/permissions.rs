//! "Paco can't change any of this himself." What he may do is up to the
//! person: by a press of their own, or by words of their own that say so. A
//! guess at what somebody meant, a step that a model came up with, or a
//! command never opens anything.
//!
//! Also here: whether any Bash runs at all, and what the page about all of
//! this shows.

use super::engine::{Assistant, Session};
use super::menu::{self, Kind, Row, Section};
use super::reply::Reply;
use crate::core::exec::always::{self, Allowed};
use crate::core::exec::consent::Asking;
use crate::core::exec::floor::Reach;
use crate::core::exec::plan::Plan;
use crate::core::exec::safety::Risk;
use crate::core::paths;
use crate::core::settings::{AiMode, Housekeeping, LookUp, May, Settings, Typos};
use crate::core::stores;
use crate::t;
use std::collections::{BTreeMap, BTreeSet};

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
    let (was_open, is_open) = (how_open(before), how_open(after));
    open(after).iter().any(|key| !was.contains(key))
        || after
            .files
            .indexed_folders
            .iter()
            .any(|folder| !folders.contains(folder))
        // One that was closed or only read, and has nothing written beside it
        // any more, could be changed.
        || before.files.may.iter().any(|(folder, was)| {
            let now = after.files.may.get(folder).copied();
            now.unwrap_or(May::Change) > *was
        })
        || is_open.iter().zip(was_open).any(|(new, old)| *new > old)
        || new.password_lasts > old.password_lasts
        // A tool that they switched off comes back only by their own word.
        || before
            .paco
            .tools_off
            .iter()
            .any(|tool| !after.paco.tools_off.contains(tool))
}

/// Each choice that he could go further with, as a number: 0 is the strictest.
/// So one step up is seen from wherever it starts.
fn how_open(settings: &Settings) -> [u8; 18] {
    let (commands, paco) = (&settings.commands, &settings.paco);
    let by_itself = |part: Housekeeping| match part {
        Housekeeping::Off => 0,
        Housekeeping::AskFirst => 1,
        Housekeeping::EveryDay => 2,
    };
    [
        match commands.ask {
            Asking::More => 0,
            Asking::Normal => 1,
            Asking::Less => 2,
        },
        match commands.typos {
            Typos::Ask => 0,
            Typos::Looks => 1,
            Typos::Always => 2,
        },
        match settings.web.look_up {
            LookUp::Never => 0,
            LookUp::Ask => 1,
            LookUp::Always => 2,
        },
        match settings.ai.mode {
            AiMode::Local => 0,
            AiMode::Auto => 1,
            AiMode::Cloud => 2,
        },
        u8::from(!settings.cloud.ask_first),
        u8::from(settings.cloud.share_personal_context),
        u8::from(settings.voice.cloud),
        u8::from(settings.voice.cloud_says_everything),
        u8::from(settings.chats.delete_without_asking),
        u8::from(commands.approved.files),
        u8::from(commands.approved.settings),
        u8::from(commands.approved.deletes),
        u8::from(commands.approved.for_good),
        u8::from(!commands.no_bash),
        by_itself(paco.housekeeping),
        by_itself(paco.snaps),
        by_itself(paco.flatpaks),
        by_itself(paco.firmware),
    ]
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

/// How things stood before an AI used a skill.
pub(super) struct AsItWas {
    settings: Settings,
    always: BTreeSet<Allowed>,
}

impl Assistant {
    pub(super) fn as_it_is(&self) -> AsItWas {
        AsItWas {
            settings: self.settings.clone(),
            always: self.parts.always.all(),
        }
    }

    /// Whether what an AI just did lets it do more than before. Then it is
    /// taken back: such a thing they say themselves.
    pub(super) fn opened_more_and_went_back(&mut self, was: AsItWas) -> Result<bool, String> {
        let now = self.parts.always.all();
        let more: Vec<&Allowed> = now.difference(&was.always).collect();
        if more.is_empty() && !opens(&was.settings, &self.settings) {
            return Ok(false);
        }
        self.log("INFO", "taken back: only they open something");
        was.settings.save().map_err(|e| e.to_string())?;
        for one in more {
            self.parts.always.take_off(one).map_err(|e| e.to_string())?;
        }
        self.settings = was.settings;
        // What thinks goes by the same ones from here on.
        self.thinks_by_the_settings();
        Ok(true)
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
    fn a_line_of_the_list_names_itself() {
        for words in ["updating programs", "git push \"it\" --dry-run", "x"] {
            assert_eq!(named(&again(words)), Some(words));
        }
        assert_eq!(named("ask me again before updates"), None);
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
}
