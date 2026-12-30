// ============================================================================
// File: talkos-core/src/core/assistant/stays.rs
// Module: Settings That Stay (what an update changed)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What someone chose stays chosen. Everything that was set through Paco is
// written down, so he can see when it isn't like that any more.
//
//   - By hand: changing a setting oneself is everyone's right, and gets no
//     comment.
//   - By an update: that is said once, with an offer to put it back.
//   - Nothing is ever put back without a yes.
//   - How it knows: `look_after_settings` runs now and then in the background.
//     A setting that moved counts as changed by an update when packages were
//     installed or updated since the look before.
//   - How it fits in: the list of changes in core/undo.rs says what was set.
// ============================================================================

use super::changed::some_of;
use super::chats::on_day_and_time;
use super::engine::Assistant;
use super::reply::Reply;
use super::speaking_up::{self, Topic};
use crate::core::undo::{Place, Set};
use crate::t;
use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What was seen the last time.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    /// When that was, in milliseconds since 1970. Zero before the first look.
    at_ms: i64,
    /// Not the way they were chosen, already then.
    moved: Vec<String>,
    /// An update did it, and nobody was told yet.
    by_update: Vec<String>,
}

/// The name under which `Seen` is kept in the memory.
const KEY: &str = "settings that moved";

/// One setting that isn't the way someone chose it, and when they chose it.
pub(super) struct Moved {
    set: Set,
    chosen: DateTime<Local>,
}

/// What someone wants about their settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "Did anything change my settings?"
    Look,
    /// "Set my changed settings back"
    SetBack,
}

// ============================================================================
// Understanding What Is Said
// ============================================================================

/// Reads whether someone asks about changed settings or wants them back.
/// Returns None for anything else.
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

/// Returns a name for the place where a setting is kept. It is the key for
/// remembering which ones moved.
fn name_of(place: &Place) -> String {
    match place {
        Place::Setting { schema, key } => [schema, " ", key].concat(),
        Place::File { file, key } => [&file.to_string_lossy(), " ", key.as_str()].concat(),
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the settings that were set through Paco and are something else
    /// now. For each one only the last choice counts.
    fn moved_settings(&self) -> Vec<Moved> {
        let mut chosen: BTreeMap<String, Moved> = BTreeMap::new();
        for change in self.parts.undo.all() {
            for set in &change.set {
                let name = name_of(&set.place);
                match change.undone {
                    // Taking it back by asking is a choice too, so there is
                    // nothing to look after any more.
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
            // The outer Option is None when the place can't be read. The inner
            // one is None when nothing is set there.
            .filter(|moved| match hand.read(&moved.set.place) {
                Some(Some(now)) => now != moved.set.after,
                Some(None) => true,
                None => false,
            })
            .collect()
    }

    /// Looks whether settings moved, and keeps the ones that an update moved
    /// for the next hello. It runs now and then in the background, and does
    /// nothing within about an hour of the last look or in a private chat.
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
        // The first look can't know what was before it. And without an update
        // someone changed it by hand.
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

    /// Returns what was seen the last time, or an empty one before the first
    /// look.
    fn seen_settings(&self) -> Seen {
        let kept = self.parts.memory.get_value(KEY).ok().flatten();
        kept.and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default()
    }

    /// Keeps what was seen, and returns true if that worked.
    fn keep_seen(&self, seen: &Seen) -> bool {
        let text = serde_json::to_string(seen).unwrap_or_default();
        self.parts.memory.set(KEY, &text).is_ok()
    }

    /// Returns a sentence for the hello about what an update changed that
    /// someone had chosen, or None. It is said once.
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
        // Only said when it can be marked as said. Else it would come back with
        // every hello.
        if !self.keep_seen(&seen) || what.is_empty() {
            return None;
        }
        self.brought_up.replace(Some(topic));
        Some(t!("stays.an_update_changed", what = some_of(&what, 4)))
    }

    /// Answers whether settings moved, with a list and a button to set them
    /// back, or sets them back when `wish` says so.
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

    /// Sets each of these back to what was chosen, and says which ones worked
    /// or didn't.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Questions about changed settings are understood. Orders to change some,
    /// and questions about Paco or the system, are left alone.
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

// END OF FILE
