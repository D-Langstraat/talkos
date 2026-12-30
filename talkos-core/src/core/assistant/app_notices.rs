// ============================================================================
// File: talkos-core/src/core/assistant/app_notices.rs
// Module: App Notifications (one app)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns the notifications of one app off or on: "no more notifications from
// Firefox". That app is quiet, and the rest is not.
//
//   - How it fits in: the engine calls understand() and then app_notices().
//     The change goes through the same way as every setting, so undo takes it
//     back.
//   - Where it is kept: in the settings of the GNOME desktop, which have one
//     place for each app.
//   - Limit: requests about all apps, a time or the lock screen are left to
//     other readers. The words are English.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::preferences;
use crate::core::undo::Place;
use crate::t;

/// One app, and whether it may show notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    app: String,
    on: bool,
}

/// Reads the app and the direction from a message, or returns None when it is
/// not about the notifications of one app.
///
/// Every word that belongs to such a request is known. What is left over has to
/// be the name of the app.
pub(super) fn understand(text: &str) -> Option<Wish> {
    const THEM: &[&str] = &["notifications", "notification", "alerts", "popups"];
    const OFF: &[&str] = &[
        "no", "off", "stop", "mute", "silence", "block", "disable", "hide", "don't", "dont",
        "never", "without", "quiet",
    ];
    const ON: &[&str] = &[
        "on", "allow", "let", "enable", "show", "unmute", "again", "back",
    ];
    const AROUND: &[&str] = &[
        "please", "can", "you", "could", "i", "want", "to", "get", "any", "more", "the", "all",
        "of", "from", "by", "for", "with", "send", "sending", "sends", "showing", "me", "my",
        "turn", "switch", "app", "app's", "anymore", "now", "just", "paco", "hey", "a", "its",
        "that", "it", "your", "giving", "getting", "see", "keep", "and", "make", "be",
    ];
    // All of them, some place or some time: those are others.
    const NOT: &[&str] = &[
        "lock",
        "screen",
        "apps",
        "everything",
        "you",
        "yourself",
        "hour",
        "hours",
        "minutes",
        "until",
        "when",
        "while",
        "if",
        "why",
        "what",
        "how",
        "which",
        "sound",
        "sounds",
        "do",
        "disturb",
        "tonight",
        "tomorrow",
        "settings",
        "system",
        "ubuntu",
        "every",
        "at",
        "in",
        "old",
        "clear",
        "delete",
        "is",
        "are",
    ];
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",?!".contains(c))
        .map(|w| w.trim_end_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 14 || !has(THEM) || has(&["what", "which", "why", "how", "is", "are"]) {
        return None;
    }
    let off = has(OFF);
    if !off && !has(ON) {
        return None;
    }
    // The words that are in none of the lists.
    let rest = words.iter().filter(|w| {
        ![THEM, OFF, ON, AROUND]
            .iter()
            .any(|known| known.contains(*w))
    });
    let name: Vec<&str> = rest.copied().collect();
    if name.is_empty() || name.len() > 4 || name.iter().any(|w| NOT.contains(w)) {
        return None;
    }
    // "I'm recording, no popups" names no app: whose they are stands beside it.
    // The words of the name have to stand next to each other, in one piece.
    let first = words.iter().position(|w| *w == name[0])?;
    let is_name = |(word, there): (&&str, &&str)| word == there;
    if !words[first..].iter().zip(&name).all(is_name) {
        return None;
    }
    let is = |at: usize, any: &[&str]| words.get(at).is_some_and(|w| any.contains(w));
    let next = first + name.len();
    let next = if is(next, &["app", "app's"]) {
        next + 1
    } else {
        next
    };
    // The name has to stand beside the word for notifications or a word like
    // "from". Otherwise the leftover words are about something else.
    let beside = first > 0 && is(first - 1, &["from", "of", "for", "by"])
        || is(next, THEM)
        || is(next, &["from", "sending", "send", "showing", "show"])
        || name.last().is_some_and(|word| word.ends_with("'s"));
    if !beside {
        return None;
    }
    let app = name.join(" ");
    Some(Wish {
        app: app.trim_end_matches("'s").to_string(),
        on: !off,
    })
}

/// Where the desktop keeps what it may show of one app.
///
/// The desktop names that place after the id of the app, in small letters and
/// with a dash for every other sign.
fn place(app: &App) -> Place {
    let id = app.id.trim_end_matches(".desktop").to_lowercase();
    let id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    const OF: &str = "org.gnome.desktop.notifications.application";
    Place::Setting {
        schema: format!("{OF}:/org/gnome/desktop/notifications/application/{id}/"),
        key: "enable".to_string(),
    }
}

impl Assistant {
    /// Turns the notifications of one app on or off and says so.
    ///
    /// When several apps fit the name, it asks which one is meant. When none
    /// fits, or the setting can not be changed, the answer offers the page of
    /// the notification settings, or says that it did not work.
    pub(super) fn app_notices(&mut self, wish: &Wish) -> Reply {
        let page = |reply: Reply| {
            reply.choice(t!("app_notices.the_page"), "open the notification settings")
        };
        let app = match apps::find(&(self.parts.apps)(), &wish.app) {
            Found::One(app) => app,
            Found::Several(some) => {
                let ask = Reply::ask_back(t!("app_notices.which"));
                let verb = if wish.on { "allow" } else { "no more" };
                return some.iter().take(6).fold(ask, |ask, app| {
                    let say = [verb, "notifications from", &app.name].join(" ");
                    ask.choice(app.name.as_str(), say)
                });
            }
            Found::Nothing => return page(Reply::sorry(t!("app_notices.no_app", name = wish.app))),
        };
        let place = place(&app);
        let is_on = match self.hand().read(&place).flatten() {
            Some(now) => now == "true",
            None => return page(Reply::sorry(t!("app_notices.cant", name = app.name))),
        };
        let says = match wish.on {
            true => t!("app_notices.on", name = app.name),
            false => t!("app_notices.off", name = app.name),
        };
        if is_on == wish.on {
            return Reply::say(says);
        }
        let about = t!("app_notices.about", name = app.name);
        let mut outcome = self
            .hand()
            .set_all(&[(about.clone(), place, wish.on.to_string())]);
        outcome.says = match outcome.failed.is_empty() {
            true => says,
            false => t!("app_notices.cant", name = app.name),
        };
        let outcome: Result<preferences::Outcome, String> = match outcome.set.is_empty() {
            true => Err(outcome.says),
            false => Ok(outcome),
        };
        self.changed(&about, outcome)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that a request about one app is read, and one about all or none
    /// is not.
    #[test]
    fn one_app_and_not_all_of_them() {
        let wish = |app: &str, on: bool| {
            Some(Wish {
                app: app.into(),
                on,
            })
        };
        for (said, wanted) in [
            ("no more notifications from firefox", wish("firefox", false)),
            (
                "turn off notifications from Text Editor",
                wish("text editor", false),
            ),
            ("mute Spotify's notifications", wish("spotify", false)),
            (
                "don't let steam send me notifications",
                wish("steam", false),
            ),
            ("let steam send notifications again", wish("steam", true)),
            ("turn firefox notifications back on", wish("firefox", true)),
            ("turn off notifications", None),
            ("hide notifications on the lock screen", None),
            ("no notifications for an hour", None),
            ("turn off notifications for all apps", None),
            ("what notifications did i get", None),
            ("why does firefox send notifications", None),
            ("turn off your notifications", None),
            ("I'm painting, no alerts", None),
        ] {
            assert_eq!(understand(said), wanted, "{said}");
        }
    }

    /// Checks the name of the place for an id with dots and capitals.
    #[test]
    fn the_place_is_named_like_the_desktop_does() {
        let app = App {
            id: "org.gnome.TextEditor".into(),
            name: "Text Editor".into(),
            generic_name: String::new(),
            keywords: Vec::new(),
            categories: Vec::new(),
            program: "gnome-text-editor".into(),
            file: "/x".into(),
        };
        let Place::Setting { schema, .. } = place(&app) else {
            panic!("a setting");
        };
        assert!(
            schema.ends_with("/application/org-gnome-texteditor/"),
            "{schema}"
        );
    }
}

// END OF FILE
