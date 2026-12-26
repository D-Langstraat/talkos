//! What someone chose stays chosen. Everything that was set through me is
//! written down, so I can see when it isn't like that any more. Changing it by
//! hand is everyone's right and gets no comment. Only when an update did it,
//! that is said once, with an offer to put it back. Nothing is ever put back
//! without a yes.

use std::collections::BTreeMap;

use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};

use super::changed::some_of;
use super::chats::on_day_and_time;
use super::engine::Assistant;
use super::reply::Reply;
use super::speaking_up::{self, Topic};
use crate::core::undo::{Place, Set};
use crate::t;

/// What was seen the last time.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    at_ms: i64,
    /// Not the way they were chosen, already then.
    moved: Vec<String>,
    /// An update did it, and nobody was told yet.
    by_update: Vec<String>,
}

const KEY: &str = "settings that moved";

/// One setting that isn't the way someone chose it.
pub(super) struct Moved {
    set: Set,
    chosen: DateTime<Local>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "Did anything change my settings?"
    Look,
    SetBack,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 16 || !has(&["settings", "setting", "preferences"]) {
        return None;
    }
    let changed = has(&[
        "changed",
        "change",
        "changing",
        "moved",
        "different",
        "reset",
        "same",
        "still",
    ]);
    if low.contains("changed settings back") || low.contains("back the way i chose") {
        return Some(Wish::SetBack);
    }
    let asks = [
        "did", "has", "have", "are", "is", "which", "what", "whats", "who", "why", "any", "check",
    ];
    // "Did you change my settings" is about me, and the list of what I did.
    let about_me = has(&["you"]) || has(&["system", "core", "etc"]);
    (changed && !about_me && asks.contains(words.first()?)).then_some(Wish::Look)
}

fn name_of(place: &Place) -> String {
    match place {
        Place::Setting { schema, key } => [schema, " ", key].concat(),
        Place::File { file, key } => [&file.to_string_lossy(), " ", key.as_str()].concat(),
    }
}

impl Assistant {
    /// What was set through me last, for each setting, where it is something
    /// else now.
    fn moved_settings(&self) -> Vec<Moved> {
        let mut chosen: BTreeMap<String, Moved> = BTreeMap::new();
        for change in self.parts.undo.all() {
            for set in &change.set {
                let name = name_of(&set.place);
                match change.undone {
                    // Put back by asking is a choice too.
                    true => chosen.remove(&name),
                    false => chosen.insert(
                        name,
                        Moved {
                            set: set.clone(),
                            chosen: change.when,
                        },
                    ),
                };
            }
        }
        let hand = self.hand();
        chosen
            .into_values()
            .filter(|moved| match hand.read(&moved.set.place) {
                Some(Some(now)) => now != moved.set.after,
                Some(None) => true,
                None => false,
            })
            .collect()
    }

    /// Now and then, while nobody asks for anything.
    pub(super) fn look_after_settings(&self) {
        const APART: i64 = 55 * 60 * 1000;
        let now = Local::now().timestamp_millis();
        let seen = self.seen_settings();
        if (now - seen.at_ms).abs() < APART || self.is_private() {
            return;
        }
        let moved: Vec<String> = self
            .moved_settings()
            .iter()
            .map(|one| name_of(&one.set.place))
            .collect();
        let new: Vec<String> = moved
            .iter()
            .filter(|name| !seen.moved.contains(name))
            .cloned()
            .collect();
        let updated = || {
            let since = Local.timestamp_millis_opt(seen.at_ms).single();
            self.package_runs()
                .iter()
                .any(|run| since.is_some_and(|since| run.when().is_some_and(|when| when > since)))
        };
        let mut by_update = seen.by_update.clone();
        // The first look can't know what was before it.
        if seen.at_ms > 0 && !new.is_empty() && updated() {
            by_update.extend(new);
        }
        by_update.retain(|name| moved.contains(name));
        self.keep_seen(&Seen {
            at_ms: now,
            moved,
            by_update,
        });
    }

    fn seen_settings(&self) -> Seen {
        let kept = self.parts.memory.get_value(KEY).ok().flatten();
        kept.and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default()
    }

    fn keep_seen(&self, seen: &Seen) -> bool {
        let text = serde_json::to_string(seen).unwrap_or_default();
        self.parts.memory.set(KEY, &text).is_ok()
    }

    /// For the hello: what an update changed that someone had chosen. Once.
    pub(super) fn settings_an_update_changed(&self) -> Option<String> {
        let topic = Topic::all(speaking_up::Kind::Settings);
        if self.is_private() || !self.may_bring_up(&topic, true) {
            return None;
        }
        let mut seen = self.seen_settings();
        if seen.by_update.is_empty() {
            return None;
        }
        let names = std::mem::take(&mut seen.by_update);
        let moved = self.moved_settings();
        let what: Vec<String> = moved
            .iter()
            .filter(|one| names.contains(&name_of(&one.set.place)))
            .map(|one| one.set.what.clone())
            .collect();
        if !self.keep_seen(&seen) || what.is_empty() {
            return None;
        }
        self.brought_up.replace(Some(topic));
        Some(t!("stays.an_update_changed", what = some_of(&what, 4)))
    }

    pub(super) fn settings_that_moved(&self, wish: Wish) -> Reply {
        let moved = self.moved_settings();
        if moved.is_empty() {
            return Reply::say(t!("stays.all_as_chosen"));
        }
        if wish == Wish::SetBack {
            return self.set_them_back(&moved);
        }
        let lines: Vec<String> = moved
            .iter()
            .map(|one| {
                let when = on_day_and_time(one.chosen);
                t!("stays.line", what = one.set.what, when = when)
            })
            .collect();
        Reply::say(t!("stays.some_moved", count = moved.len()))
            .details(lines.join("\n"))
            .choice(t!("stays.set_back"), "set my changed settings back")
    }

    fn set_them_back(&self, moved: &[Moved]) -> Reply {
        let hand = self.hand();
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        for one in moved {
            match hand.write(&one.set.place, Some(&one.set.after)) {
                Ok(()) => done.push(one.set.what.clone()),
                Err(_) => failed.push(one.set.what.clone()),
            }
        }
        done.dedup();
        failed.dedup();
        match failed.as_slice() {
            [] => Reply::say(t!("stays.done", what = some_of(&done, 6))),
            some => Reply::sorry(t!("stays.not_all", what = some_of(some, 6))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_whether_settings_stayed() {
        for text in [
            "did anything change my settings?",
            "are my settings still the same?",
            "which settings changed since the update",
            "have my settings been reset",
        ] {
            assert_eq!(understand(text), Some(Wish::Look), "{text}");
        }
        for text in [
            "change my settings",
            "did you change my settings",
            "open settings",
            "which system settings files changed",
            "put all my settings back",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
        assert_eq!(
            understand("set my changed settings back"),
            Some(Wish::SetBack)
        );
    }
}
