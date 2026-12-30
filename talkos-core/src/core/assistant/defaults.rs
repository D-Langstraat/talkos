// ============================================================================
// File: talkos-core/src/core/assistant/defaults.rs
// Module: Default Programs (assistant wishes)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Handles what opens a kind of file, what starts by itself, and the
// microphone: "Make Firefox my default browser", "start Spotify when I log
// in", "mute my mic". These are the settings that people send each other
// screenshots for.
//
//   - How it fits in: `understand` reads the sentence, and `set_default`
//     carries it out with the usual tools of the desktop: xdg-mime, the
//     autostart folder and wpctl. Every change can be taken back.
//   - Limits: only the kinds in KINDS are known. The mic here is the one of
//     the computer. Whether Paco listens is a setting of its own.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::exec::plan::quote;
use crate::core::lang;
use crate::t;
use serde::{Deserialize, Serialize};

// ============================================================================
// Public API: What Can Be Asked
// ============================================================================

/// What someone wants with default programs, with what starts by itself, or
/// with the microphone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    /// Which program opens this kind from now on. None asks which one.
    Opens(String, Option<String>),
    /// Which one does now.
    WhichOpens(String),
    /// A program that starts by itself, or no longer does.
    AtLogin(String, bool),
    /// "What starts by itself?"
    WhatStarts,
    Mic(bool),
}

/// Something that one program opens by default.
#[derive(Debug, PartialEq, Eq)]
struct Kind {
    /// How people call it, the usual way first.
    words: &'static [&'static str],
    /// "Links open in Firefox".
    what: &'static str,
    category: &'static str,
    types: &'static [&'static str],
}

impl Kind {
    /// Returns the name of the kind as it stands in an answer.
    fn shown(&self) -> &'static str {
        lang::named("kinds_of_files", self.what)
    }
}

/// All kinds that can be asked for. The first type of each stands for the whole
/// kind when it is looked up what opens it now.
const KINDS: &[Kind] = &[
    Kind {
        words: &["browser", "web browser", "links", "websites", "internet"],
        what: "Links",
        category: "WebBrowser",
        types: &[
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "text/html",
        ],
    },
    Kind {
        words: &[
            "email",
            "mail",
            "e-mail",
            "email program",
            "mail program",
            "email app",
            "mail app",
        ],
        what: "New mails",
        category: "Email",
        types: &["x-scheme-handler/mailto"],
    },
    Kind {
        words: &["pdf", "pdfs", "pdf files", "pdf viewer", "pdf reader"],
        what: "PDF files",
        category: "Viewer",
        types: &["application/pdf"],
    },
    Kind {
        words: &["text editor", "editor", "text files", "txt files"],
        what: "Text files",
        category: "TextEditor",
        types: &["text/plain"],
    },
    Kind {
        words: &[
            "music player",
            "music",
            "songs",
            "mp3s",
            "mp3 files",
            "audio files",
        ],
        what: "Songs",
        category: "Audio",
        types: &[
            "audio/mpeg",
            "audio/flac",
            "audio/ogg",
            "audio/x-wav",
            "audio/mp4",
        ],
    },
    Kind {
        words: &[
            "video player",
            "videos",
            "movies",
            "films",
            "video files",
            "media player",
        ],
        what: "Videos",
        category: "Video",
        types: &[
            "video/mp4",
            "video/x-matroska",
            "video/webm",
            "video/x-msvideo",
        ],
    },
    Kind {
        words: &[
            "image viewer",
            "photo viewer",
            "picture viewer",
            "photos",
            "pictures",
            "images",
        ],
        what: "Pictures",
        category: "Viewer",
        types: &["image/jpeg", "image/png", "image/webp", "image/gif"],
    },
];

// ============================================================================
// Internal Helpers: Reading the Sentence
// ============================================================================

/// Returns the kind that is called exactly this, or None.
fn kind_called(words: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.words.contains(&words))
}

/// Finds the kind that is named somewhere in `words`. Returns it with the place
/// where its name begins and the place after its end, or None.
fn kind_in(words: &[&str]) -> Option<(&'static Kind, usize, usize)> {
    // Longer names are tried first, so that "pdf viewer" isn't taken for "pdf".
    (1..=3).rev().find_map(|length| {
        (0..(words.len() + 1).saturating_sub(length)).find_map(|at| {
            kind_called(&words[at..at + length].join(" ")).map(|kind| (kind, at, at + length))
        })
    })
}

/// Reads what someone wants with default programs, with what starts by itself
/// or with the microphone. Returns None if `text` is about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    if super::at_sign_in::asks_what_starts(&low) {
        return Some(Wish::WhatStarts);
    }
    // A bunch of things, or only on some days, is a plan.
    if super::schedule::understand(text).is_some_and(|draft| draft.is_more_than_one_app()) {
        return None;
    }
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",?!".contains(c))
        .map(|w| w.trim_end_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if has(&["mic", "microphone"]) && has(&["mute", "unmute"]) && words.len() <= 6 {
        return Some(Wish::Mic(has(&["unmute"])));
    }
    at_login(&words).or_else(|| opens(&words))
}

/// Reads which program should start by itself, or no longer: "start Spotify when
/// I log in", "stop Slack from starting by itself". None if it's no such order.
///
/// The words for the moment are taken out first. What is left without verbs and
/// small words is the name.
fn at_login(words: &[&str]) -> Option<Wish> {
    const WHEN: &[&str] = &[
        "when i log in",
        "when i login",
        "when i sign in",
        "whenever i log in",
        "every time i log in",
        "when the computer starts",
        "when my computer starts",
        "when i start the computer",
        "when i start my computer",
        "when i turn on the computer",
        "when i turn on my computer",
        "when it boots",
        "after i log in",
        "at login",
        "on login",
        "at startup",
        "on startup",
        "at start up",
        "at boot",
        "on boot",
        "by itself",
        "by themselves",
        "on its own",
    ];
    let all = words.join(" ");
    let when = WHEN.iter().find(|when| all.contains(*when))?;
    let rest = all.replacen(when, " ", 1);
    let rest: Vec<&str> = rest.split_whitespace().collect();
    let no = rest.iter().any(|w| {
        [
            "don't", "dont", "not", "stop", "no", "never", "remove", "disable", "prevent",
        ]
        .contains(w)
    });
    const VERBS: &[&str] = &[
        "open",
        "opens",
        "opening",
        "start",
        "starts",
        "starting",
        "launch",
        "launches",
        "launching",
        "run",
        "runs",
        "running",
        "load",
        "loading",
        "add",
    ];
    if !rest.iter().any(|w| VERBS.contains(w)) && !no {
        return None;
    }
    const SMALL: &[&str] = &[
        "do",
        "don't",
        "dont",
        "not",
        "stop",
        "no",
        "longer",
        "never",
        "remove",
        "disable",
        "prevent",
        "from",
        "to",
        "the",
        "my",
        "app",
        "program",
        "please",
        "i",
        "want",
        "make",
        "let",
        "always",
        "should",
        "have",
        "can",
        "you",
        "could",
        "automatically",
        "keep",
        "it",
        "be",
        "would",
        "like",
    ];
    let first = *rest.first()?;
    if ["what", "which", "why", "how", "who"].contains(&first) {
        return None;
    }
    let name: Vec<&str> = rest
        .into_iter()
        .filter(|w| !VERBS.contains(w) && !SMALL.contains(w))
        .collect();
    (!name.is_empty() && name.len() <= 3).then(|| Wish::AtLogin(name.join(" "), !no))
}

/// Reads which program opens a kind of file: "make Firefox my default browser",
/// "always open PDFs with Okular". None if it is a wish for this one time, or
/// if no kind is named.
fn opens(words: &[&str]) -> Option<Wish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let default = has(&["default", "standard"]);
    let all = words.join(" ");
    let for_good = ["from now on", "every time", "whenever"];
    let for_good = has(&["always"]) || for_good.iter().any(|w| all.contains(w));
    let always = for_good && has(&["open", "use", "opens"]);
    if !default && !always {
        return None;
    }
    let (kind, from, to) = kind_in(words)?;
    let asks = ["what", "what's", "whats", "which", "who", "is"].contains(&words[0]);
    const SMALL: &[&str] = &[
        "make",
        "set",
        "use",
        "my",
        "the",
        "to",
        "as",
        "default",
        "standard",
        "change",
        "is",
        "should",
        "be",
        "into",
        "switch",
        "i",
        "want",
        "a",
        "an",
        "for",
        "always",
        "open",
        "opens",
        "with",
        "in",
        "app",
        "program",
        "of",
        "please",
        "it",
        "can",
        "you",
        "could",
        "from",
        "now",
        "on",
        "different",
        "another",
        "new",
        "other",
        "files",
        "links",
        "one",
        "player",
        "which",
        "what",
        "what's",
        "whats",
        "have",
        "pick",
        "choose",
        "every",
        "time",
        "whenever",
    ];
    let name: Vec<&str> = words[..from]
        .iter()
        .chain(&words[to..])
        .copied()
        .filter(|w| !SMALL.contains(w))
        .collect();
    match (asks, name.is_empty()) {
        (true, true) => Some(Wish::WhichOpens(kind.words[0].into())),
        (true, false) => None,
        (false, true) => Some(Wish::Opens(kind.words[0].into(), None)),
        (false, false) if name.len() <= 3 => {
            Some(Wish::Opens(kind.words[0].into(), Some(name.join(" "))))
        }
        _ => None,
    }
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Carries out one understood wish and returns the answer. If a name fits
    /// more than one app, it asks which one is meant.
    pub(super) fn set_default(&mut self, wish: Wish) -> Reply {
        let kind = match &wish {
            Wish::Opens(kind, _) | Wish::WhichOpens(kind) => kind_called(kind),
            _ => None,
        };
        let kind = kind.unwrap_or(&KINDS[0]);
        match wish {
            Wish::Mic(on) => self.mute_the_mic(on),
            Wish::WhatStarts => self.what_starts(),
            Wish::WhichOpens(_) => match self.opener(kind) {
                Some(name) => Reply::say(t!("defaults.open_in", what = kind.shown(), name = name)),
                None => Reply::say(t!(
                    "defaults.nothing_is_set_to_open",
                    what = lower(kind.shown())
                )),
            },
            Wish::Opens(_, None) => self.which_opener(kind),
            Wish::Opens(_, Some(name)) => match apps::find(&(self.parts.apps)(), &name) {
                Found::One(app) => self.opens_with(kind, &app),
                Found::Several(several) => {
                    let mut reply = Reply::ask_back(t!("defaults.which_one"));
                    for app in several.iter().take(4) {
                        reply = reply.choice(
                            app.name.clone(),
                            format!("always open {} with {}", kind.words[0], app.name),
                        );
                    }
                    reply
                }
                Found::Nothing => {
                    Reply::sorry(t!("defaults.i_dont_see_on_this_computer", name = name))
                        .choice(t!("defaults.install_it"), format!("install {name}"))
                }
            },
            Wish::AtLogin(name, on) => self.start_at_login(&name, on),
        }
    }

    /// Returns the name of the program that opens this kind now, or None if
    /// nothing is set.
    fn opener(&self, kind: &Kind) -> Option<String> {
        let id = self.opens_now(kind.types[0]);
        if id.is_empty() {
            return None;
        }
        let there = (self.parts.apps)();
        let app = there.iter().find(|app| app.id == id);
        Some(app.map_or(id, |app| app.name.clone()))
    }

    /// Asks which program should open this kind, with a button for each that
    /// can. If there is only one or none, it says that.
    fn which_opener(&self, kind: &'static Kind) -> Reply {
        let mut fitting: Vec<App> = (self.parts.apps)()
            .into_iter()
            .filter(|app| app.categories.iter().any(|c| c == kind.category))
            .collect();
        fitting.dedup_by(|a, b| a.name == b.name);
        if fitting.is_empty() {
            return Reply::sorry(t!(
                "defaults.i_see_no_program_here_that",
                what = lower(kind.shown())
            ));
        }
        if let [only] = fitting.as_slice() {
            return Reply::say(t!(
                "defaults.is_the_only_program_here_that",
                name = only.name,
                what = lower(kind.shown())
            ));
        }
        let mut reply = Reply::ask_back(t!("defaults.which_one"));
        for app in fitting.iter().take(5) {
            reply = reply.choice(
                app.name.clone(),
                format!("always open {} with {}", kind.words[0], app.name),
            );
        }
        reply
    }

    /// The program that opens files of this type now, by the name of its file.
    /// Nothing when there is none.
    fn opens_now(&self, file_type: &str) -> String {
        let said = self.look_up(&format!("xdg-mime query default {file_type}"));
        let id = said.stdout.trim();
        id.trim_end_matches(".desktop").to_string()
    }

    fn opens_with(&mut self, kind: &'static Kind, app: &App) -> Reply {
        // Each type may have had a program of its own.
        let before: Vec<String> = kind.types.iter().map(|one| self.opens_now(one)).collect();
        if before.iter().all(|one| *one == app.id) {
            return Reply::say(t!(
                "defaults.already_open_in",
                what = kind.shown(),
                name = app.name
            ));
        }
        let back: Vec<String> = kind
            .types
            .iter()
            .zip(&before)
            .filter(|(_, id)| !id.is_empty() && **id != app.id)
            .map(|(one, id)| format!("xdg-mime default {} {one}", quote(&format!("{id}.desktop"))))
            .collect();
        let outcome = self.run_quietly(&format!(
            "xdg-mime default {} {}",
            quote(&format!("{}.desktop", app.id)),
            kind.types.join(" ")
        ));
        if !outcome.success() {
            return Reply::sorry(t!("defaults.didnt_take_that", name = app.name))
                .details(outcome.stderr);
        }
        let says = t!(
            "defaults.open_in_from_now_on",
            what = kind.shown(),
            name = app.name
        );
        if back.is_empty() {
            return Reply::say(says);
        }
        self.remember_change(
            &says,
            format!("what opens {}", lower(kind.shown())),
            Vec::new(),
            back,
        )
    }

    /// Makes the app called `name` start at login, or no longer, as `on` says.
    /// Returns the answer, or a question if the name fits more than one app.
    pub(super) fn start_at_login(&mut self, name: &str, on: bool) -> Reply {
        if !on {
            if let Some(reply) = self.drop_from_sign_in(name) {
                return reply;
            }
        }
        let app = match apps::find(&(self.parts.apps)(), name) {
            Found::One(app) => app,
            Found::Several(several) => {
                let mut reply = Reply::ask_back(t!("defaults.which_one"));
                for app in several.iter().take(4) {
                    let say = match on {
                        true => format!("start {} when i log in", app.name),
                        false => format!("don't start {} when i log in", app.name),
                    };
                    reply = reply.choice(app.name.clone(), say);
                }
                return reply;
            }
            Found::Nothing => {
                return Reply::sorry(t!("defaults.i_dont_see_on_this_computer", name = name))
                    .choice(t!("defaults.install_it"), format!("install {name}"))
            }
        };
        // GNOME starts what lies in here. The same name in the system's folder
        // is switched off by one in here that says so.
        let own = self
            .parts
            .home
            .join(".config/autostart")
            .join(format!("{}.desktop", app.id));
        let own = quote(&own.to_string_lossy());
        let system = quote(&format!("/etc/xdg/autostart/{}.desktop", app.id));
        let add = format!(
            "mkdir -p ~/.config/autostart && cp {} {own}",
            quote(&app.file.to_string_lossy())
        );
        let remove = format!("rm -f {own}");
        let hide = format!(
            "mkdir -p ~/.config/autostart && printf '[Desktop Entry]\\nType=Application\\nName=%s\\nHidden=true\\n' {} > {own}",
            quote(&app.name)
        );
        let starts = self
            .look_up(&format!("test -f {own} && ! grep -qi '^Hidden=true' {own}"))
            .success();
        let of_the_system = self.look_up(&format!("test -f {system}")).success();
        let hidden = self
            .look_up(&format!("grep -qi '^Hidden=true' {own}"))
            .success();
        let already = starts || of_the_system && !hidden;
        if already == on {
            return Reply::say(match on {
                true => t!("defaults.already_starts_when_you_log_in", name = app.name),
                false => t!("defaults.doesnt_start_by_itself", name = app.name),
            });
        }
        // What has to run now, and what takes it back. An app from the system's
        // folder is switched on by removing the file that hides it.
        let (now, back) = match (on, of_the_system) {
            (true, true) => (remove, hide),
            (true, false) => (add, remove),
            (false, true) => (hide, remove),
            (false, false) => (remove, add),
        };
        let outcome = self.run_quietly(&now);
        if !outcome.success() {
            return Reply::sorry(t!("defaults.that_didnt_work")).details(outcome.stderr);
        }
        let says = match on {
            true => t!("defaults.starts_when_you_log_in_from", name = app.name),
            false => t!("defaults.no_longer_starts_by_itself", name = app.name),
        };
        self.remember_change(
            &says,
            format!("the start of {}", app.name),
            Vec::new(),
            vec![back],
        )
    }

    /// Mutes the microphone of the computer or switches it on again, as `on` says.
    /// That is for calls. Whether Paco listens is another matter.
    fn mute_the_mic(&mut self, on: bool) -> Reply {
        let set = |on: bool| {
            format!(
                "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ {}",
                if on { 0 } else { 1 }
            )
        };
        let outcome = self.run_quietly(&set(on));
        if !outcome.success() {
            return Reply::sorry(t!("defaults.i_dont_see_a_microphone_on")).details(outcome.stderr);
        }
        let says = match on {
            true => t!("defaults.your_microphone_is_on_again_for"),
            false => t!("defaults.your_microphone_is_muted_for_every"),
        };
        self.remember_change(says, "the microphone".into(), Vec::new(), vec![set(!on)])
    }
}

/// Returns the name of a kind in small letters for the middle of a sentence.
/// "PDF" stays as it is.
fn lower(what: &str) -> String {
    match what.starts_with("PDF") {
        true => what.to_string(),
        false => what.to_lowercase(),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind and the program are found in many sentences, and a wish for one
    /// time is left alone.
    #[test]
    fn what_opens_what() {
        let app = |text: &str| match understand(text) {
            Some(Wish::Opens(kind, app)) => Some((kind, app)),
            _ => None,
        };
        for (text, kind, name) in [
            (
                "make firefox my default browser",
                "browser",
                Some("firefox"),
            ),
            (
                "change my default browser to brave",
                "browser",
                Some("brave"),
            ),
            ("i want a different default browser", "browser", None),
            ("always open pdfs with okular", "pdf", Some("okular")),
            (
                "use thunderbird as the default mail app",
                "email",
                Some("thunderbird"),
            ),
            ("change my default browser", "browser", None),
            (
                "open pictures with gimp from now on",
                "image viewer",
                Some("gimp"),
            ),
            ("set vlc as default video player", "browser", None),
        ] {
            let found = app(text);
            if text.contains("vlc") {
                assert_eq!(found, Some(("video player".into(), Some("vlc".into()))));
                continue;
            }
            assert_eq!(
                found,
                Some((kind.to_string(), name.map(String::from))),
                "{text}"
            );
        }
        assert!(matches!(
            understand("what is my default browser?"),
            Some(Wish::WhichOpens(_))
        ));
        for text in [
            "open the browser",
            "set the text size back to default",
            "always be nice",
            "play music",
            "open the pictures folder",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// The program that starts at login is found, and longer stories are left
    /// alone.
    #[test]
    fn what_starts_by_itself() {
        for (text, name, on) in [
            ("start spotify when i log in", "spotify", true),
            ("open my calendar app at startup", "calendar", true),
            ("don't start slack when i log in", "slack", false),
            ("stop slack from starting by itself", "slack", false),
            ("make firefox open every time i log in", "firefox", true),
        ] {
            assert_eq!(
                understand(text),
                Some(Wish::AtLogin(name.into(), on)),
                "{text}"
            );
        }
        for text in [
            "why does slack start by itself",
            "the door opens by itself and my cat walks out of the kitchen",
            "tell me a story when i log in and make it a long one about bears",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// Muting is understood for the microphone and not for the sound.
    #[test]
    fn the_mic_is_muted() {
        assert_eq!(understand("mute my microphone"), Some(Wish::Mic(false)));
        assert_eq!(understand("unmute the mic please"), Some(Wish::Mic(true)));
        assert_eq!(understand("mute the sound"), None);
    }
}

// END OF FILE
