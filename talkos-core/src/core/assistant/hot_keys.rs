//! "Make Super and Tab open you", "when I press Ctrl+Alt+M, play music",
//! "what does Super and L do?"
//!
//! Every key is looked up in the settings of the desktop first, so one that
//! has a job already is never taken without a word. What a key of one's own
//! says goes through the same door as something typed, and may as much.

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use super::yes_or_no::confirmation;
use crate::core::desktop::combo::{self, Combo, Said};
use crate::core::desktop::key_list::{self, Key};
use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// These keys open the Smart Terminal.
    Open(Combo),
    /// These keys do something else, in the person's words.
    Does(Combo, String),
    WhatIs(Combo),
    /// They do nothing any more.
    Blank(Combo),
    /// They do what Ubuntu has them do.
    Usual(Combo),
    List,
    /// The keys of the window itself.
    Mine(super::own_keys::Which),
}

/// Words in front of what a key should do.
const LEADS: &[&str] = &[
    "i want you to",
    "i would like you to",
    "i'd like you to",
    "you should",
    "you",
    "should",
    "it should",
    "please",
    "then",
    "to",
    "do",
    "just",
    "go ahead and",
    "for",
    "so that it",
    "make it",
    "have it",
    "let it",
    "will",
    "can",
    "that",
];

/// Words in front of the keys that say nothing about what they do.
const ASKS: &[&str] = &[
    "i want",
    "i want to",
    "i would like",
    "i'd like",
    "i'd like to",
    "can you",
    "could you",
    "please",
    "let me",
    "let",
    "make",
    "set",
    "bind",
    "assign",
    "map",
    "use",
    "have",
    "change",
    "put",
    "add",
    "create",
    "a",
    "an",
    "the",
    "new",
    "hotkey",
    "hot key",
    "hot",
    "key",
    "keys",
    "shortcut",
    "keyboard shortcut",
    "keyboard",
    "combination",
    "combo",
    "for",
    "pressing",
    "press",
    "so",
    "that",
    "it",
    "when",
    "whenever",
    "if",
    "every time",
    "each time",
    "i",
    "hit",
    "my",
    "to",
    "you",
    "push",
    "id rather have",
    "i'd rather have",
];

fn off<'a>(text: &'a str, starts: &[&str]) -> &'a str {
    let mut rest = text.trim();
    loop {
        let next = starts
            .iter()
            .filter_map(|start| rest.strip_prefix(start))
            .filter(|after| after.is_empty() || after.starts_with(' '))
            .min_by_key(|after| after.len());
        match next {
            Some(after) => rest = after.trim_start(),
            None => return rest,
        }
    }
}

enum Whole {
    Open,
    /// Whether it's said that the key should do nothing.
    Blank(bool),
    Usual,
}

/// Words that say nothing about what a key should do.
const SMALL: &[&str] = &[
    "a",
    "an",
    "the",
    "to",
    "me",
    "my",
    "for",
    "of",
    "on",
    "in",
    "as",
    "at",
    "it",
    "so",
    "that",
    "is",
    "be",
    "should",
    "would",
    "will",
    "can",
    "could",
    "i",
    "i'd",
    "id",
    "i'll",
    "like",
    "want",
    "please",
    "now",
    "from",
    "then",
    "do",
    "does",
    "have",
    "has",
    "make",
    "set",
    "use",
    "using",
    "with",
    "and",
    "when",
    "whenever",
    "if",
    "every",
    "each",
    "time",
    "press",
    "pressing",
    "hit",
    "push",
    "let",
    "just",
    "this",
    "one",
    "new",
    "by",
    "you",
    "key",
    "keys",
    "hotkey",
    "hotkeys",
    "hot",
    "shortcut",
    "shortcuts",
    "keyboard",
    "combo",
    "combination",
    "whatever",
    "ever",
    "again",
    "thing",
];
const US: &[&str] = &["you", "your", "yourself", "paco", "talkos", "smart"];
const OPENS: &[&str] = &[
    "getting", "bringing", "rather", "open", "opens", "opening", "bring", "brings", "pop", "pops",
    "up", "call", "calls", "launch", "launches", "show", "shows", "summon", "summons", "start",
    "starts", "get", "gets", "trigger", "triggers", "window", "terminal", "smart", "your", "paco",
    "talkos", "yourself", "front", "switch", "change", "move", "assign", "bind", "map", "put",
];
const OFF: &[&str] = &[
    "remove",
    "delete",
    "clear",
    "unbind",
    "forget",
    "disable",
    "off",
    "stop",
    "nothing",
    "don't",
    "dont",
    "not",
    "blank",
    "empty",
    "unused",
    "free",
    "rid",
    "drop",
    "alone",
    "shouldn't",
    "won't",
    "never",
];
const BACK: &[&str] = &[
    "before", "back", "reset", "usual", "usually", "normal", "default", "again", "restore",
    "original",
];

/// What is asked when every word around the keys is about the keys alone.
/// Anything else is about something they should do.
fn all_about_the_key(before: &str, after: &str) -> Option<Whole> {
    let rest = [before, after].join(" ");
    let words: Vec<&str> = rest
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let only = |more: &[&[&str]]| {
        words
            .iter()
            .all(|w| SMALL.contains(w) || more.iter().any(|m| m.contains(w)))
    };
    let any = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let back = [
        "did", "ubuntu", "ubuntus", "ubuntu's", "was", "way", "what", "job", "give", "put", "old",
        "how", "before",
    ];
    if any(BACK) && only(&[BACK, &back]) {
        return Some(Whole::Usual);
    }
    let off = [
        "about", "leave", "turn", "get", "anything", "any", "more", "anymore", "doing",
    ];
    if any(OFF) && only(&[OFF, &off]) {
        return Some(Whole::Blank(any(&["nothing", "blank", "empty", "unused"])));
    }
    // "Make it so these open" lacks the one who should come.
    let ours = any(&US[1..])
        || rest.contains("you")
            && any(&[
                "open", "opens", "bring", "call", "calls", "pop", "summon", "launch", "getting",
                "get", "start", "trigger", "show",
            ]);
    (ours && only(&[OPENS])).then_some(Whole::Open)
}

/// "open you", "opens the smart terminal", "bring up paco"
fn is_us(what: &str) -> bool {
    let words: Vec<&str> = what.split_whitespace().collect();
    let opens = [
        "open", "opens", "start", "starts", "bring", "brings", "show", "shows", "call", "calls",
        "launch", "launches", "opening", "get", "gets", "summon",
    ];
    let around = [
        "up", "the", "to", "me", "window", "smart", "terminal", "front",
    ];
    let ours = |w: &str| ["you", "talkos", "paco", "yourself"].contains(&w);
    let smart = what.contains("smart terminal");
    let first = words.first().is_some_and(|w| opens.contains(w));
    (smart || words.iter().any(|w| ours(w)))
        && words
            .iter()
            .all(|w| opens.contains(w) || around.contains(w) || ours(w))
        && (first || smart || words.len() == 1)
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    if let Some(mine) = super::own_keys::wish(text) {
        return Some(mine);
    }
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let low = low
        .replace("talk os", "talkos")
        .replace("hot-key", "hotkey");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let named =
        has(&["hotkey", "hotkeys"]) || low.contains("hot key") || low.contains("keyboard shortcut");
    let Some(said) = combo::find(&low).or_else(|| one_letter(&low)) else {
        let lists = has(&["what", "which", "list", "show", "my", "see"]);
        let short = words.len() <= 8 && !has(&["how", "change", "make", "why"]);
        return (named && lists && short).then_some(Wish::List);
    };
    if words.len() > 40 {
        return None;
    }
    let combo = said.combo.clone();
    let before = said.before.trim();
    let after = said.after.trim().trim_end_matches(['.', '!', '?']);
    // "Tell me what these do" is the same as "what do these do".
    let first = match low.trim_start().strip_prefix("tell me ") {
        Some(rest) => rest.split(' ').next().unwrap_or_default(),
        None => words.first().copied().unwrap_or_default(),
    };
    // The switch that turns the computer off has settings of its own.
    if said.power_button {
        return None;
    }
    let tap = combo.key.is_empty();
    if ["what", "what's", "whats", "is", "which", "does"].contains(&first) {
        let asks = after.is_empty()
            || ["do", "does", "for", "taken", "free", "used", "already"]
                .iter()
                .any(|w| after.split(' ').any(|a| a == *w));
        return (asks && !tap && words.len() <= 12).then_some(Wish::WhatIs(combo));
    }
    // Those ask for advice, and get it from someone who knows.
    if ["how", "why", "where", "who", "did"].contains(&first) {
        return None;
    }
    if let Some(whole) = all_about_the_key(before, after) {
        return match whole {
            Whole::Usual => (!tap).then_some(Wish::Usual(combo)),
            // Super by itself has a switch of its own, unless it's to be dead.
            Whole::Blank(dead) => (!tap || dead).then_some(Wish::Blank(combo)),
            Whole::Open => (!tap).then_some(Wish::Open(combo)),
        };
    }
    if tap {
        // A tap of Super is a choice of its own.
        return None;
    }
    // "When I press these, do that" and "make these do that".
    let does = off(after.trim_start_matches([',', ' ']), LEADS);
    let left = off(before, ASKS);
    if !does.is_empty() {
        if !left.is_empty() && !is_us(left) && !left.contains("press") {
            return None;
        }
        return made(combo, does);
    }
    // "A hotkey for my budget, these"
    if let Some((_, what)) = before.split_once("key for ") {
        let what = what.trim_end_matches([',', ':', ' ']);
        let thing = ["my ", "the "].iter().any(|start| what.starts_with(start));
        return made(
            combo,
            &if thing {
                format!("open {what}")
            } else {
                what.into()
            },
        );
    }
    // "Lock the screen with these", "put the player on these".
    let what = [
        "by pressing",
        "when i press",
        "whenever i press",
        "if i press",
        "when i hit",
        "with",
        "on",
        "to",
        "using",
        "is",
        "at",
        "under",
        "when pressing",
        "via",
        "through",
        "by",
    ]
    .iter()
    .find_map(|end| before.strip_suffix(end))?;
    let what = off(what, ASKS);
    // "Change the key that opens you to these".
    let what = off(what, &["that", "which"]);
    if what.is_empty() {
        return None;
    }
    made(combo, what)
}

fn made(combo: Combo, does: &str) -> Option<Wish> {
    // Whether this shows windows or switches apps is asked for elsewhere.
    let tab = combo.sup && combo.key == "Tab";
    if tab
        && [
            "switch",
            "all windows",
            "all my windows",
            "overview",
            "between",
        ]
        .iter()
        .any(|w| does.contains(w))
    {
        return None;
    }
    // "Press ctrl c to copy" tells, and "it doesn't work" complains.
    let first = does.split(' ').next().unwrap_or_default();
    let tells = [
        "doesn't", "does", "didn't", "isn't", "not", "nothing", "is", "was", "in", "but",
    ];
    if tells.contains(&first) || first.ends_with("n't") {
        return None;
    }
    Some(match is_us(does) {
        true => Wish::Open(combo),
        false => Wish::Does(combo, does.to_string()),
    })
}

/// "When I press m, play music". Only right after the word for it.
fn one_letter(low: &str) -> Option<Said> {
    for press in ["press ", "hit ", "push "] {
        let Some((before, rest)) = low.split_once(press) else {
            continue;
        };
        let rest = rest.trim_start_matches("the ").trim_start_matches("key ");
        let rest = rest.trim_start_matches("letter ");
        let (one, after) = rest.split_once([' ', ','])?;
        let mut letters = one.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            continue;
        };
        if !letter.is_alphanumeric() {
            continue;
        }
        return Some(Said {
            combo: Combo {
                key: one.into(),
                ..Combo::default()
            },
            words: one.into(),
            before: format!("{before}{}", press.trim()),
            after: after.trim_start_matches([',', ' ']).into(),
            power_button: false,
        });
    }
    None
}

/// Whether one of Ubuntu's keys is for just this.
fn is_for(key: &Key, does: &str) -> bool {
    const SMALL: &[&str] = &[
        "a", "an", "the", "my", "this", "all", "to", "of", "open", "launch", "start", "show",
        "switch", "toggle", "take", "between", "go",
    ];
    let content = |text: &str| -> std::collections::BTreeSet<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !SMALL.contains(w))
            .map(|w| w.trim_end_matches('s').to_string())
            .collect()
    };
    let asked = content(does);
    let by_name = content(&key.name.replace('-', " ").replace("static", ""));
    key.command.is_none()
        && !asked.is_empty()
        && !key.name.ends_with("-static")
        && !key.name.ends_with("-backward")
        && (asked == content(&key.does) || asked == by_name)
}

impl Assistant {
    fn keys(&self) -> Vec<Key> {
        key_list::read(&self.look_up(key_list::LIST).stdout)
    }

    pub(super) fn hot_keys(&mut self, session: &mut Session, wish: Wish) -> Reply {
        // What is typed here works on any desktop.
        match &wish {
            Wish::Open(combo) if combo.is_for_writing() => {
                return self.only_with_another(combo, None);
            }
            Wish::Does(combo, does) if combo.is_for_writing() => {
                return self.only_with_another(combo, Some(does));
            }
            _ => (),
        }
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!("hot_keys.not_on_this_desktop"));
        }
        let all = self.keys();
        // Without the list, keys of the person's own could get lost.
        if all.is_empty() {
            return Reply::sorry(t!("hot_keys.cant_read_them"));
        }
        match wish {
            Wish::List => self.list_hot_keys(&all),
            Wish::WhatIs(combo) => self.what_a_key_does(&all, &combo),
            Wish::Mine(which) => self.own_keys(&all, which),
            Wish::Blank(combo) => self.blank_a_key(&all, &combo),
            Wish::Usual(combo) => self.usual_key(&all, &combo),
            Wish::Open(combo) => self.set_hot_key(session, &all, combo, None, false),
            Wish::Does(combo, does) => self.set_hot_key(session, &all, combo, Some(does), false),
        }
    }

    /// The person said that these keys may lose the job they have.
    pub(super) fn take_the_key(
        &mut self,
        session: &mut Session,
        combo: Combo,
        does: Option<String>,
    ) -> Reply {
        let all = self.keys();
        self.set_hot_key(session, &all, combo, does, true)
    }

    fn set_hot_key(
        &mut self,
        session: &mut Session,
        all: &[Key],
        combo: Combo,
        does: Option<String>,
        may_take: bool,
    ) -> Reply {
        let keys = combo.in_words();
        if all.is_empty() {
            return Reply::sorry(t!("hot_keys.cant_read_them"));
        }
        // A yes is an answer to what was read, and never a key.
        if does.as_deref().is_some_and(|d| confirmation(d).is_some()) {
            return Reply::sorry(t!("hot_keys.no_yes_on_a_key"));
        }
        let has_it: Vec<&Key> = all.iter().filter(|key| key.is_on(&combo)).collect();
        // It does that already.
        let same = has_it.iter().any(|key| match &does {
            None => key.opens_us(),
            Some(does) => is_for(key, does) || key.says() == Some(does),
        });
        if same {
            return Reply::say(t!("hot_keys.does_already", keys = keys));
        }
        let ours_too = combo.sup && combo.key == "Tab" && !combo.ctrl && !combo.alt && !combo.shift;
        // Both show windows, so losing one of them is no loss of its own.
        if !may_take && !has_it.is_empty() {
            let job: Vec<&str> = has_it.iter().map(|key| key.does.as_str()).collect();
            let job = match ours_too && self.key_is_ours("super-tab") {
                true => t!("hot_keys.shows_windows").to_string(),
                false if has_it[0].opens_us() => t!("hot_keys.opens_me").to_string(),
                false => format!("\"{}\"", job.join(", ")),
            };
            session.pending = Some(Pending::HotKey(combo, does.clone()));
            let new = does.unwrap_or_else(|| t!("hot_keys.open_me").into());
            return Reply::ask(
                t!("hot_keys.taken", keys = keys, job = job, new = new),
                "yes",
            );
        }
        let mut set: Vec<String> = has_it
            .iter()
            .filter(|key| !key.opens_us())
            .map(|key| key.without(&combo))
            .collect();
        let mut back: Vec<String> = has_it.iter().map(|key| key.as_it_is()).collect();
        if ours_too && self.key_is_ours("super-tab") {
            set.insert(0, "gsettings set org.talkos.desktop super-tab false".into());
            back.push("gsettings set org.talkos.desktop super-tab true".into());
        }
        let tap = does.is_none() && self.key_is_ours("super-key");
        let says = match &does {
            None => {
                set.extend(
                    self.parts
                        .desktop
                        .hotkey_commands(&combo.accelerator(), "talkos-overlay"),
                );
                if let Some(old) = all.iter().find(|key| key.opens_us()) {
                    back.insert(0, old.as_it_is());
                }
                // One key opens it, and the others are free again.
                if tap {
                    set.push("gsettings set org.talkos.desktop super-key false".into());
                    back.insert(0, "gsettings set org.talkos.desktop super-key true".into());
                }
                match tap {
                    true => t!("hot_keys.opens_me_now_and_super", keys = keys),
                    false => t!("hot_keys.opens_me_now", keys = keys),
                }
            }
            Some(does) => {
                match all.iter().find(|key| is_for(key, does)) {
                    // Ubuntu does this by itself, also when I'm not there.
                    Some(key) => {
                        set.push(key.with(&combo));
                        back.insert(0, key.as_it_is());
                    }
                    None => {
                        let (new, old) = key_list::say_commands(all, &combo, does);
                        set.extend(new);
                        back.splice(0..0, old);
                    }
                }
                t!("hot_keys.does_now", keys = keys, does = does)
            }
        };
        if let Err(reply) = self.set_keys(&set, &back) {
            return reply;
        }
        // What counts is what the desktop says now.
        let there = self.keys().iter().any(|key| key.is_on(&combo));
        if !there {
            for command in &back {
                self.run_quietly(command);
            }
            return Reply::sorry(t!("hot_keys.not_taken", keys = keys));
        }
        self.keep_our_key();
        let reply = self.remember_change(&says, t!("hot_keys.the_keys").into(), Vec::new(), back);
        match tap {
            true => reply
                .choice(t!("hot_keys.the_overview"), "give the super key back")
                .choice(t!("hot_keys.leave_it"), "leave the super key empty"),
            false => reply,
        }
    }

    #[allow(clippy::result_large_err)]
    fn set_keys(&mut self, set: &[String], back: &[String]) -> Result<(), Reply> {
        for command in set {
            let outcome = self.run_quietly(command);
            if !outcome.success() {
                for command in back {
                    self.run_quietly(command);
                }
                return Err(
                    Reply::sorry(t!("open_key.the_key_didnt_change")).details(outcome.stderr)
                );
            }
        }
        Ok(())
    }

    /// The settings of TalkOS follow what the desktop has.
    pub(super) fn keep_our_key(&mut self) {
        let now = self.keys().into_iter().find(Key::opens_us);
        let Some(key) = now.and_then(|key| key.set.into_iter().next()) else {
            return;
        };
        if !key.is_empty() && key != self.settings.desktop.hotkey {
            self.settings.desktop.hotkey = key;
            if let Err(e) = self.settings.save() {
                self.log("WARN", &format!("key not kept: {e}"));
            }
        }
    }

    /// A letter that did something everywhere could not be typed any more. It
    /// works as something to type here, and with other keys from anywhere.
    fn only_with_another(&mut self, combo: &Combo, does: Option<&str>) -> Reply {
        let better = Combo {
            ctrl: true,
            alt: true,
            ..combo.clone()
        };
        let keys = combo.in_words();
        let one = combo.key.chars().count() == 1 && !combo.shift;
        let reply = match does {
            Some(does) if one => {
                let mut made = self.make_a_shortcut(&combo.key, does);
                if !made.ok {
                    return made;
                }
                made.text += t!("hot_keys.typed_here", keys = keys).as_str();
                made
            }
            _ => Reply::ask_back(t!("hot_keys.for_writing", keys = keys)),
        };
        let does = does.unwrap_or(t!("hot_keys.open_you"));
        reply.choice(
            t!("hot_keys.these_instead", keys = better.in_words()),
            format!("when i press {}, {does}", better.in_words()),
        )
    }

    pub(super) fn what_a_key_does(&mut self, all: &[Key], combo: &Combo) -> Reply {
        let keys = combo.in_words();
        let tab = combo.accelerator() == "<Super>Tab" && self.key_is_ours("super-tab");
        let on: Vec<&Key> = all.iter().filter(|key| key.is_on(combo)).collect();
        if tab {
            return Reply::say(t!("open_key.super_and_tab_show_all_your"));
        }
        match on.first() {
            None => match super::own_keys::does(combo) {
                Some(does) => Reply::say(t!("hot_keys.does", keys = keys, does = does)),
                None => Reply::say(t!("hot_keys.is_free", keys = keys)),
            },
            Some(key) if key.opens_us() => Reply::say(t!(
                "hot_keys.does",
                keys = keys,
                does = t!("hot_keys.open_me")
            )),
            Some(key) => Reply::say(t!("hot_keys.does", keys = keys, does = key.does)),
        }
    }

    fn blank_a_key(&mut self, all: &[Key], combo: &Combo) -> Reply {
        let keys = combo.in_words();
        // Nothing may listen to Super, not even Ubuntu.
        if combo.key.is_empty() {
            let set = [
                "gsettings set org.talkos.desktop super-key false".to_string(),
                "gsettings set org.gnome.mutter overlay-key ''".to_string(),
            ];
            let back = vec!["gsettings reset org.gnome.mutter overlay-key".to_string()];
            return match self.set_keys(&set, &back) {
                Err(reply) => reply,
                Ok(()) => self.remember_change(
                    t!("hot_keys.super_does_nothing"),
                    t!("hot_keys.the_keys").into(),
                    Vec::new(),
                    back,
                ),
            };
        }
        let on: Vec<Key> = all.iter().filter(|k| k.is_on(combo)).cloned().collect();
        if on.is_empty() {
            return Reply::say(t!("hot_keys.is_free", keys = keys));
        }
        // There has to be a key that opens this window.
        if on.iter().any(Key::opens_us) && !self.key_is_ours("super-key") {
            return Reply::ask_back(t!("hot_keys.the_last_one", keys = keys));
        }
        let mut set = Vec::new();
        let mut back = Vec::new();
        for key in &on {
            match key.command.is_some() && !key.opens_us() {
                true => {
                    let (gone, again) = key_list::drop_commands(all, key);
                    set.extend(gone);
                    back.extend(again);
                }
                false => {
                    set.push(key.without(combo));
                    back.push(key.as_it_is());
                }
            }
        }
        if let Err(reply) = self.set_keys(&set, &back) {
            return reply;
        }
        let says = t!("hot_keys.does_nothing_now", keys = keys);
        self.remember_change(&says, t!("hot_keys.the_keys").into(), Vec::new(), back)
    }

    /// Back to the job that Ubuntu ships it with.
    fn usual_key(&mut self, all: &[Key], combo: &Combo) -> Reply {
        let keys = combo.in_words();
        let theirs: Vec<Key> = all
            .iter()
            .filter(|key| key.command.is_none())
            .filter(|key| {
                let usual = self.look_up(&format!(
                    "env GSETTINGS_BACKEND=memory gsettings get {} {}",
                    key.schema, key.name
                ));
                Key {
                    set: key_list::texts(&usual.stdout),
                    ..(*key).clone()
                }
                .is_on(combo)
            })
            .cloned()
            .collect();
        let Some(first) = theirs.first() else {
            return Reply::say(t!("hot_keys.no_usual_job", keys = keys));
        };
        let mut set = Vec::new();
        let mut back = Vec::new();
        for key in all.iter().filter(|key| key.is_on(combo)) {
            if key.opens_us() && !self.key_is_ours("super-key") {
                return Reply::ask_back(t!("hot_keys.the_last_one", keys = keys));
            }
            set.push(key.without(combo));
            back.push(key.as_it_is());
        }
        for key in &theirs {
            set.push(key.usual());
            back.push(key.as_it_is());
        }
        let does = first.does.clone();
        if let Err(reply) = self.set_keys(&set, &back) {
            return reply;
        }
        let says = t!("hot_keys.usual_again", keys = keys, does = does);
        self.remember_change(&says, t!("hot_keys.the_keys").into(), Vec::new(), back)
    }

    fn list_hot_keys(&mut self, all: &[Key]) -> Reply {
        let line = |key: &Key, does: &str| {
            let keys: Vec<String> = key
                .set
                .iter()
                .filter_map(|one| Combo::read(one))
                .map(|combo| combo.in_words())
                .collect();
            (!keys.is_empty()).then(|| format!("{}: {does}", keys.join(", ")))
        };
        let own: Vec<String> = all
            .iter()
            .filter(|key| key.command.is_some() && !key.opens_us())
            .filter_map(|key| line(key, &key.does))
            .collect();
        // Those with a picture of their own on the keyboard need no list.
        let ubuntu: Vec<String> = all
            .iter()
            .filter(|key| key.command.is_none())
            .filter(|key| !key.set.iter().all(|one| one.contains("XF86")))
            .filter(|key| {
                !key.name.ends_with("-backward") && !key.name.starts_with("switch-to-session")
            })
            .filter_map(|key| line(key, &key.does))
            .filter(|line| !line.contains("XF86") && !line.contains("KP_"))
            .collect();
        let typed = self.shortcuts_in_words();
        let mut parts = Vec::new();
        for (title, lines) in [
            (t!("hot_keys.yours"), &own),
            (t!("hot_keys.typed"), &typed),
            (t!("own_keys.here"), &super::own_keys::in_words()),
            (t!("hot_keys.ubuntus"), &ubuntu),
        ] {
            if !lines.is_empty() {
                parts.push(format!("{title}\n{}", lines.join("\n")));
            }
        }
        let opens = self.keys_in_words();
        let text = match own.len() {
            0 => t!("hot_keys.none_of_yours", opens = opens),
            count => t!("hot_keys.these", opens = opens, count = count),
        };
        Reply::say(text).details(parts.join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::own_keys::Which;
    use super::*;

    #[test]
    fn keys_are_asked_for_in_everyday_words() {
        for (text, keys) in [
            ("make super and tab open the smart terminal", "<Super>Tab"),
            ("i want the windows key and tab to open you", "<Super>Tab"),
            ("open you with ctrl space", "<Control>space"),
            ("change your key to alt space", "<Alt>space"),
            ("use command j to bring you up", "<Super>j"),
            ("put the smart terminal on f9", "F9"),
            ("change the key that opens you to super+j", "<Super>j"),
        ] {
            let wanted = Wish::Open(Combo::read(keys).unwrap());
            assert_eq!(understand(text), Some(wanted), "{text}");
        }
        for (text, keys, does) in [
            (
                "when i press ctrl+alt+m, play music",
                "<Control><Alt>m",
                "play music",
            ),
            (
                "whenever i hit the windows key and w show me the weather",
                "<Super>w",
                "show me the weather",
            ),
            (
                "make ctrl alt k lock the screen",
                "<Control><Alt>k",
                "lock the screen",
            ),
            (
                "lock the screen with super k",
                "<Super>k",
                "lock the screen",
            ),
            ("bind play my music to alt f3", "<Alt>F3", "play my music"),
            (
                "i want ctrl alt b to open my budget",
                "<Control><Alt>b",
                "open my budget",
            ),
            ("when i press m, play music", "m", "play music"),
        ] {
            let wanted = Wish::Does(Combo::read(keys).unwrap(), does.into());
            assert_eq!(understand(text), Some(wanted), "{text}");
        }
    }

    #[test]
    fn asked_about_cleared_and_given_back() {
        let l = || Combo::read("<Super>l").unwrap();
        for text in [
            "what does super l do?",
            "is windows l taken",
            "what is command+l for",
        ] {
            assert_eq!(understand(text), Some(Wish::WhatIs(l())), "{text}");
        }
        for text in [
            "remove super l",
            "leave super l blank",
            "make super l do nothing",
        ] {
            assert_eq!(understand(text), Some(Wish::Blank(l())), "{text}");
        }
        for text in ["give super l back to ubuntu", "set super l back to normal"] {
            assert_eq!(understand(text), Some(Wish::Usual(l())), "{text}");
        }
        for text in [
            "what are my hot keys?",
            "list my hotkeys",
            "show my keyboard shortcuts",
        ] {
            assert_eq!(understand(text), Some(Wish::List), "{text}");
        }
        assert!(matches!(
            understand("leave the super key empty"),
            Some(Wish::Blank(_))
        ));
    }

    #[test]
    fn what_only_mentions_a_key_is_left_alone() {
        for text in [
            "ctrl c doesn't work in the terminal",
            "press ctrl alt delete",
            "use the super key to open you",
            "super tab shows all windows",
            "what happens when i press the power button",
            "play alt rock",
            "how do i copy with ctrl c",
            "write a note about ctrl z",
            "start the music",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// Sentences of made-up people, from before the rules were tried on
    /// them. The number only goes up; a wrong act is worse than none.
    #[test]
    fn how_other_people_ask_for_keys() {
        let mut right = 0;
        let mut wrong = Vec::new();
        let mut missed = Vec::new();
        let file = std::env::var("KEYS_ASKED").unwrap_or_default();
        let other = std::fs::read_to_string(file).ok();
        let all = include_str!("../../../tests/asks_for_keys.tsv");
        let all = other.as_deref().unwrap_or(all);
        for line in all.lines() {
            let mut parts = line.splitn(3, '\t');
            let mut next = || parts.next().unwrap();
            let (kind, keys, text) = (next(), next(), next());
            let got = understand(text);
            let on = |combo: &Combo| Some(combo) == Combo::read(keys).as_ref();
            let good = match &got {
                None => kind == "none",
                Some(Wish::Open(combo)) => kind == "open" && on(combo),
                Some(Wish::Does(combo, _)) => kind == "does" && on(combo),
                Some(Wish::WhatIs(combo)) => kind == "what" && on(combo),
                Some(Wish::Blank(combo)) => kind == "blank" && on(combo),
                Some(Wish::Usual(combo)) => kind == "usual" && on(combo),
                Some(Wish::Mine(Which::One(combo))) => kind == "what" && on(combo),
                Some(Wish::List | Wish::Mine(_)) => kind == "list",
            };
            match (good, &got) {
                (true, _) => right += 1,
                (false, None) => missed.push(text),
                (false, Some(got)) => wrong.push(format!("{text}: {got:?}")),
            }
        }
        println!("{right} right\nmissed: {missed:#?}\nwrong: {wrong:#?}");
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert!(right >= 68, "{right}");
    }
}
