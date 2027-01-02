// ============================================================================
// File: talkos-core/src/core/assistant/understand.rs
// Module: Understand (the rules for plain orders)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Plain words in, a request out.
//
//   - The rules are fast: common requests are recognised with no model, no
//     network and the same result every time.
//   - They aim to be right, not complete. `None` is always a safe answer: it
//     means that this file does not know the sentence, and somebody else has
//     to read it.
//   - How it fits in: an AI with tools reads most sentences itself, see
//     straight.rs. These rules are asked where no AI answers, for orders that
//     run at a set time, and wherever a part of Paco has to know whether a
//     sentence is an order at all.
//   - Matching runs on a lower-case copy of the words, while names are taken
//     from what was typed.
//   - When nothing fits, slips of the finger are repaired ("shutdwon the
//     computre"), as in slips.rs, and it is tried again.
//
// Each rule is one function from `Said`, the words of a sentence, to an
// `Intent`. Their order in `one` matters, because the first that fits wins.
// Only English is read.
// ============================================================================

use super::abilities;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use super::cloud_voice::{cloud_wish, key_wish, voice_wish};
use super::diagnose;
use super::intent::Approval;
use super::intent::{Fact, FileChange, FileRequest, Intent, What, Zoom};
use super::learned::Lesson;
use super::playing;
use super::recipes::recipe;
use super::search_key::search_wish;
use super::slips;
use super::weather;
use super::windows::{Move, Order, Which};
use super::workspaces;
use super::your_boxes::Page;
use crate::core::desktop::preferences;
use crate::core::desktop::{Level, PowerAction, SystemAction};
use crate::core::exec::consent::Asking;
use crate::core::exec::lexer;
use crate::core::files::find::Kind;
use crate::core::settings::{AiMode, Showing, Typos};
use crate::core::undo::PutBack;

// ============================================================================
// Public API
// ============================================================================

/// Recognises a request, also with slips of the finger in it.
///
/// Returns what is wanted, or None if no rule fits.
pub fn understand(text: &str) -> Option<Intent> {
    exactly(text).or_else(|| {
        let mended = slips::mended(text, |text| exactly(text).is_some())?;
        exactly(&mended)
    })
}

/// Recognises a request that is spelled right. Returns None for all else, also
/// for a request with a slip in it.
pub(super) fn exactly(text: &str) -> Option<Intent> {
    let text = text.trim();
    // `$ ls` and `!ls` mean "exactly this command".
    if let Some(command) = text.strip_prefix('$').or_else(|| text.strip_prefix('!')) {
        let command = command.trim();
        return (!command.is_empty()).then(|| Intent::Command(command.to_string()));
    }
    // In quotes it is word for word that, also where it ends with "now".
    if let Some(words) = forgets_in_quotes(text) {
        return Some(Intent::Forget(words.to_string()));
    }
    let said = Said::new(text);
    if said.is_empty() {
        return None;
    }
    if looks_like_a_command(text, &diagnose::programs()) {
        return Some(Intent::Command(text.to_string()));
    }
    recognise(&said)
}

/// `forget "tea time"`, as the button under a list of phrases says it.
fn forgets_in_quotes(text: &str) -> Option<&str> {
    let (verb, rest) = text.split_once(' ')?;
    let words = rest.trim().strip_prefix('"')?.strip_suffix('"')?.trim();
    let is_it = verb.eq_ignore_ascii_case("forget") && !words.is_empty() && !words.contains('"');
    is_it.then_some(words)
}

fn recognise(said: &Said) -> Option<Intent> {
    let said = said.without_politeness();
    // "don't shut down" asks for nothing.
    let forbids = said.starts_any(&["don't", "dont", "do not", "never", "stop asking"]);
    let about_commands = said.has_any(&["command", "commands", "bash"]) && said.has_phrase("show");
    if let Some(rule) = how_much_to_ask(&said) {
        return Some(rule);
    }
    if said.is_empty() {
        return None;
    }
    if forbids && !about_commands && !said.starts("do not disturb") {
        // "Don't show the seconds" is a setting all the same.
        return preferences::forbidden(&said.low)
            .map(Intent::Change)
            .or_else(|| playing::understand(&said.text()).map(Intent::Play));
    }
    if let Some(all) = several(&said) {
        return Some(all);
    }
    one(&said)
}

/// Returns the one request that these words are. The rules are tried from top
/// to bottom, and the first that fits wins.
fn one(said: &Said) -> Option<Intent> {
    learning(said)
        .or_else(|| about_talkos(said))
        .or_else(|| terminal(said))
        .or_else(|| explain(said))
        .or_else(|| failure(said))
        .or_else(|| chats(said))
        .or_else(|| windows(said))
        .or_else(|| power(said))
        .or_else(|| super::defaults::understand(&said.text()).map(Intent::Default))
        .or_else(|| switches(said))
        .or_else(|| preference(said))
        .or_else(|| facts(said))
        .or_else(|| calculate(said))
        .or_else(|| super::sticks::understand(&said.text()).map(Intent::TakeOut))
        .or_else(|| file_changes(said))
        .or_else(|| playing::understand(&said.text()).map(Intent::Play))
        .or_else(|| find_files(said))
        .or_else(|| open(said))
}

/// Reads several requests in one sentence, such as "open firefox and turn the
/// volume up".
///
/// Only when every part is a request by itself, so "pictures of cats and dogs"
/// stays whole. Returns None then.
fn several(said: &Said) -> Option<Intent> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < said.low.len() {
        let joins = matches!(said.low[i].as_str(), "and" | "then" | "&");
        if joins {
            parts.push(said.slice(start, i));
            while i < said.low.len() && matches!(said.low[i].as_str(), "and" | "then" | "&") {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    parts.push(said.slice(start, said.low.len()));
    if parts.len() < 2 {
        return None;
    }
    // Collecting into an `Option` gives None as soon as one part is no request.
    let requests: Option<Vec<Intent>> = parts
        .iter()
        .map(|part| {
            let part = part.without_politeness();
            // Each part needs its own verb: "music and photos" has none.
            let has_verb = part
                .low
                .first()
                .is_some_and(|w| VERBS.contains(&w.as_str()));
            if part.is_empty() || !has_verb {
                None
            } else {
                one(&part)
            }
        })
        .collect();
    requests.map(Intent::Several)
}

/// A part of a longer sentence has to begin with one of these.
const VERBS: &[&str] = &[
    "open", "launch", "start", "run", "find", "show", "turn", "set", "mute", "unmute", "make",
    "take", "lock", "restart", "reboot", "shut", "shutdown", "pause", "play", "resume", "skip",
    "copy", "move", "delete", "remove", "trash", "create", "enable", "disable", "search", "put",
    "switch", "go", "sleep", "lower", "raise", "increase", "decrease", "tell", "check", "list",
];

// ============================================================================
// Internal Helpers: TalkOS Itself
// ============================================================================

/// Reads what someone says about how often Paco asks before he does something,
/// about what he may do without asking, and about typos.
fn how_much_to_ask(said: &Said) -> Option<Intent> {
    if said.is_any(&[
        "ask me less",
        "ask less",
        "ask me less often",
        "stop asking so much",
        "stop asking me so much",
        "stop asking",
        "don't ask so much",
        "you ask too much",
    ]) {
        return Some(Intent::Ask(Asking::Less));
    }
    if said.is_any(&[
        "ask me more",
        "ask more",
        "always ask",
        "always ask me",
        "always ask first",
        "ask before everything",
        "ask me before everything",
        "ask before every change",
        "ask me before every change",
        "ask first",
        "ask me first",
    ]) {
        return Some(Intent::Ask(Asking::More));
    }
    if let Some((kind, on)) = about_approval(said) {
        return Some(Intent::Approve(kind, on));
    }
    about_typos(said).map(Intent::Typos)
}

/// Reads what Paco may do without asking: "always approve deletes", "you can
/// change files without asking", "ask before you delete".
///
/// Returns the kind of change, and true when it needs no question from now on.
fn about_approval(said: &Said) -> Option<(Approval, bool)> {
    let has = |any: &[&str]| said.has_any(any);
    let asks = said
        .low
        .first()
        .is_some_and(|w| ["what", "which", "how", "did", "why"].contains(&w.as_str()));
    if said.low.len() > 14 || asks || has(&["typo", "typos", "chats", "chat"]) {
        return None;
    }
    let for_good = said.has_phrase("come back")
        || said.has_phrase("be undone")
        || said.has_phrase("for good")
        || has(&["permanent", "permanently", "forever"]);
    // What can not come back is looked at first, because it is the graver one.
    let kind = if for_good {
        Approval::ForGood
    } else if has(&[
        "delete",
        "deletes",
        "deleting",
        "deletions",
        "removals",
        "removing",
    ]) {
        Approval::Deletes
    } else if has(&[
        "edits", "edit", "change", "changes", "changing", "editing", "moves",
    ]) {
        let files = has(&["file", "files", "folder", "folders", "documents"]);
        match (files, has(&["setting", "settings"])) {
            (true, false) => Approval::Files,
            (false, true) => Approval::Settings,
            _ => Approval::Changes,
        }
    } else {
        return None;
    };
    let approves = has(&["approve", "approved", "allow", "allowed"]);
    let always = has(&["always", "all", "automatically"]);
    let no_question = said.has_phrase("without asking") || said.has_phrase("don't ask before");
    // The "not" in "what can't come back" stops nothing.
    let stops = has(&["stop", "never", "don't", "dont"]) || !for_good && has(&["no", "not"]);
    let asks = said.has_phrase("ask before")
        || said.has_phrase("ask me before")
        || said.has_phrase("ask first before");
    // "Never delete anything without asking" is the opposite of "delete without
    // asking".
    if said.has_phrase("without asking") && stops {
        return Some((kind, false));
    }
    // A permission needs its own clear words. With a "stop" or a "never" beside
    // "approve", or when it says "ask before" as well, there is none.
    match (approves && always || no_question, asks) {
        (true, false) if approves && stops => Some((kind, false)),
        (true, false) => Some((kind, true)),
        (false, false) if approves && stops => Some((kind, false)),
        // "Ask before every change" is about how often, and has its own words.
        (false, true) if !has(&["every", "everything"]) && !stops => Some((kind, false)),
        _ => None,
    }
}

/// Reads what to do about typos: "always ask before you fix a typo", "just fix
/// my typos". Returns None if the sentence is about something else.
fn about_typos(said: &Said) -> Option<Typos> {
    let has = |any: &[&str]| said.has_any(any);
    let slips = has(&[
        "typo",
        "typos",
        "misspelled",
        "mistyped",
        "misspellings",
        "misspelling",
        "mistypes",
    ]) || said.has_phrase("spelling mistakes");
    if !slips || said.low.len() > 14 || has(&["what", "which", "how", "did", "why"]) {
        return None;
    }
    let asks = has(&["ask", "asking", "show", "check"]);
    let not = has(&["don't", "dont", "never", "stop", "without", "no", "not"]);
    let fixes = has(&["fix", "correct", "repair", "run", "fixing", "correcting"]);
    let changes = has(&["change", "changes", "changing", "edits", "edit"]);
    match (asks, not) {
        (true, true) => Some(Typos::Always),
        (true, false) if changes => Some(Typos::Looks),
        (true, false) => Some(Typos::Ask),
        (false, true) if fixes => Some(Typos::Ask),
        (false, false) if fixes => Some(Typos::Always),
        _ => None,
    }
}

/// Whether the words ask for a new chat: a chat, new, and besides that only a
/// verb for beginning and small words. `words` are in small letters.
fn wants_a_new_chat<S: AsRef<str>>(words: &[S]) -> bool {
    const CHAT: &[&str] = &["chat", "conversation", "talk", "thread", "discussion"];
    const NEW: &[&str] = &[
        "new",
        "fresh",
        "clean",
        "blank",
        "another",
        "empty",
        "different",
    ];
    const SMALL: &[&str] = &[
        "start",
        "begin",
        "open",
        "make",
        "create",
        "give",
        "have",
        "get",
        "do",
        "let's",
        "lets",
        "want",
        "need",
        "go",
        "switch",
        "to",
        "a",
        "an",
        "the",
        "me",
        "us",
        "with",
        "up",
        "i",
        "we",
        "now",
        "you",
        "can",
        "please",
        "could",
        "ask",
        "just",
        "would",
        "like",
        "brand",
        "completely",
    ];
    let has = |some: &[&str]| words.iter().any(|w| some.contains(&w.as_ref()));
    // "Clean chat" is as likely for clearing this one, so that needs a verb.
    let known = words.iter().all(|w| {
        let w = w.as_ref();
        CHAT.contains(&w) || NEW.contains(&w) || SMALL.contains(&w)
    });
    let begins = has(&["new", "fresh", "another"]) || has(NEW) && has(&["start", "begin", "open"]);
    known && begins && has(CHAT) && words.len() <= 9
}

/// Whether someone asks when the system was installed: "when did I install this
/// OS?", and not "when did I install Firefox". One unknown word is enough for
/// a no.
fn asks_when_installed(said: &Said) -> bool {
    let has = |any: &[&str]| said.low.iter().any(|w| any.contains(&w.as_str()));
    let system = has(&["os", "ubuntu", "linux", "system", "computer", "machine"]);
    let known = said.low.iter().all(|w| {
        [
            "when",
            "did",
            "i",
            "we",
            "you",
            "was",
            "is",
            "install",
            "installed",
            "set",
            "up",
            "setup",
            "this",
            "the",
            "my",
            "os",
            "ubuntu",
            "linux",
            "system",
            "operating",
            "computer",
            "machine",
            "how",
            "old",
            "long",
            "ago",
            "have",
            "had",
            "put",
            "on",
            "it",
            "what",
            "day",
            "date",
            "time",
            "first",
            "installation",
            "of",
        ]
        .contains(&w.as_str())
    });
    let asks = has(&["when"])
        || (has(&["how"]) && has(&["old"]))
        || (has(&["how"]) && has(&["long"]) && has(&["ago"]))
        || (has(&["what"]) && has(&["day", "date"]));
    let about = has(&["install", "installed", "installation", "setup"])
        || (has(&["set", "put"]) && has(&["up", "on"]))
        || has(&["old"]);
    asks && known && system && about
}

/// Reads requests about Paco himself: his skills, a new chat, his voice, the
/// microphone, the cloud, his own code, and the folders that he reads.
fn about_talkos(said: &Said) -> Option<Intent> {
    if said.is_any(&[
        "help",
        "what can you do",
        "what can i say",
        "what can i ask",
        "what can i ask you",
        "what can you help with",
        "what can you help me with",
        "what do you do",
        "what are you able to do",
        "what are you good at",
        "what skills do you have",
        "what are your skills",
        "which skills do you have",
        "do you have skills",
        "do you have any skills",
        "show me your skills",
        "show your skills",
        "show skills",
        "list your skills",
        "list skills",
        "your skills",
        "skills",
        "what else can you do",
        "show me what you can do",
        "tell me what you can do",
    ]) {
        return Some(Intent::Help);
    }
    if let Some(group) = abilities::group_in(&said.text()) {
        return Some(Intent::SkillsIn(group.to_string()));
    }
    if asks_when_installed(said) {
        return Some(Intent::Installed);
    }
    if said.is_any(&[
        "show me all your skills",
        "show all your skills",
        "show all skills",
        "list all your skills",
        "all your skills",
        "all skills",
        "what are all your skills",
        "everything you can do",
        "show me everything you can do",
        "tell me everything you can do",
    ]) {
        return Some(Intent::AllSkills);
    }
    if said.is_any(&["start over", "start fresh"]) || wants_a_new_chat(&said.low) {
        return Some(Intent::NewChat);
    }
    // Paco, and not the computer.
    let him = [
        "talkos",
        "yourself",
        "paco",
        "the smart terminal",
        "smart terminal",
        "this window",
        "your window",
        "you",
    ];
    if ["restart", "reboot", "relaunch", "reload"]
        .iter()
        .any(|verb| {
            him.iter()
                .any(|him| said.is_any(&[&format!("{verb} {him}")]))
        })
    {
        return Some(Intent::RestartTalkos);
    }
    let words = said.low.join(" ");
    if let Some(wish) = voice_wish(&words) {
        return Some(Intent::Voice(wish));
    }
    if let Some(wish) = search_wish(&words) {
        return Some(Intent::SearchKey(wish));
    }
    if let Some(wish) = key_wish(&words) {
        return Some(Intent::Key(wish));
    }
    if let Some(wish) = cloud_wish(&said.raw.join(" ")) {
        return Some(wish);
    }
    if said.is_any(&[
        "be quiet",
        "quiet",
        "silence",
        "hush",
        "shush",
        "stop talking",
        "shut up",
        "stop speaking",
        "don't talk",
        "voice off",
        "turn off your voice",
        "turn your voice off",
        "don't talk to me",
        "turn off the voice",
        "stop reading",
        "stop reading out loud",
    ]) {
        return Some(Intent::Speak(false));
    }
    if said.is_any(&[
        "talk to me",
        "speak to me",
        "speak",
        "talk out loud",
        "speak out loud",
        "voice on",
        "turn on your voice",
        "turn your voice on",
        "turn on the voice",
        "read your answers out loud",
        "say it out loud",
        "read it to me",
        "you can talk",
        "you can talk again",
    ]) {
        return Some(Intent::Speak(true));
    }
    if said.is_any(&[
        "stop watching my terminal",
        "stop watching the terminal",
        "don't watch my terminal",
        "don't watch the terminal",
        "stop looking at my terminal",
    ]) {
        return Some(Intent::WatchTerminal(false));
    }
    if said.is_any(&[
        "watch my terminal",
        "watch the terminal",
        "start watching my terminal",
        "look at my terminal from now on",
    ]) {
        return Some(Intent::WatchTerminal(true));
    }
    if said.is_any(&[
        "ask normally",
        "ask me normally",
        "ask like before",
        "ask as usual",
    ]) {
        return Some(Intent::Ask(Asking::Normal));
    }
    if said.is_any(&[
        "show me what you ran",
        "show what you ran",
        "what did you run",
        "what did you just run",
        "what commands did you run",
        "what command did you run",
        "which commands did you run",
        "show me the command",
        "show me the commands",
        "show the command",
        "show the commands",
        "show me the bash",
        "show the bash",
        "what bash did you run",
        "how did you do that",
    ]) {
        return Some(Intent::WhatYouRan);
    }
    if said.is_any(&[
        "what settings can you change",
        "which settings can you change",
        "what settings are there",
        "show me the settings you can change",
        "list the settings",
        "list settings",
    ]) {
        return Some(Intent::WhichSettings);
    }
    if said.has_any(&["command", "commands", "bash"]) {
        let rule = |how| Some(Intent::ShowCommands(how));
        if said.starts_any(&["always show", "show me every", "show every", "show me all"]) {
            return rule(Showing::Always);
        }
        if said.starts_any(&[
            "never show",
            "hide",
            "stop showing",
            "don't show",
            "i don't want to see",
        ]) {
            return rule(Showing::Never);
        }
        if said.starts("show") && said.has_phrase("when i ask") {
            return rule(Showing::Asked);
        }
    }
    if said.has_any(&["mic", "microphone", "listening", "listen"]) {
        let off = [
            "stop listening",
            "mic off",
            "microphone off",
            "turn off the mic",
            "turn the mic off",
            "turn off the microphone",
            "turn the microphone off",
            "don't listen",
            "don't listen to me",
            "turn off mic",
            "mute the mic",
            "mute the microphone",
        ];
        if said.is_any(&off) {
            return Some(Intent::Listen(false));
        }
        if said.is_any(&[
            "start listening",
            "listen to me",
            "mic on",
            "microphone on",
            "turn on the mic",
            "turn the mic on",
            "turn on the microphone",
            "turn the microphone on",
            "turn on mic",
        ]) {
            return Some(Intent::Listen(true));
        }
    }
    if said.has_any(&["cloud", "local", "locally", "offline"]) {
        let mode = if said.is_any(&[
            "go local",
            "stay local",
            "local mode",
            "local only",
            "use local",
            "use the local model",
            "switch to local",
            "keep it local",
            "go offline",
            "turn off the cloud",
            "turn off cloud",
            "turn the cloud off",
            "stop using the cloud",
            "local",
            "use local ai",
        ]) {
            Some(AiMode::Local)
        } else if said.is_any(&[
            "go cloud",
            "cloud mode",
            "use the cloud",
            "use cloud",
            "use the cloud model",
            "switch to cloud",
            "switch to the cloud",
            "turn on the cloud",
            "turn on cloud",
            "cloud",
            "turn the cloud on",
            "use cloud ai",
        ]) {
            Some(AiMode::Cloud)
        } else if said.is_any(&[
            "auto mode",
            "use both",
            "use local and cloud",
            "local first",
            "local then cloud",
        ]) {
            Some(AiMode::Auto)
        } else {
            None
        };
        if mode.is_some() {
            return mode.map(Intent::SetMode);
        }
        if said.has_any(&["sent", "send"]) && said.starts_any(&["what", "show"]) {
            return Some(Intent::WhatWasSent);
        }
    }
    if said.is_any(&[
        "what did you send",
        "what was sent",
        "what was sent to the cloud",
        "what have you sent",
        "what left my computer",
        "what left this computer",
        "what has left my computer",
        "what did you send out",
    ]) {
        return Some(Intent::WhatWasSent);
    }
    if said.is_any(&[
        "undo your last change",
        "undo your change",
        "undo that change",
        "undo the last change",
        "undo the fix",
        "put yourself back",
        "undo your last fix",
    ]) {
        return Some(Intent::UndoSelfChange);
    }
    let own = said.has_any(&["yourself", "talkos"])
        || said.has_phrase("your code")
        || said.has_phrase("your own code")
        || said.has_phrase("your logs")
        || said.has_phrase("your own logs")
        || said.has_phrase("your log");
    if own {
        // Only when it is about how TalkOS works. A new version of it, or
        // anything that can be set, is never a reason to touch the code.
        let mends = said.starts_any(&[
            "fix",
            "improve",
            "repair",
            "patch",
            "rewrite",
            "teach",
            "there's a bug",
            "there is a bug",
        ]);
        let in_the_code = said.has_phrase("your code")
            || said.has_phrase("your own code")
            || said.has_any(&["source", "bug"]);
        let edits = said.starts_any(&["change", "edit", "make", "add", "update"]) && in_the_code;
        let a_version = said.has_any(&["version", "newest", "latest", "install", "upgrade"]);
        let change = (mends || edits) && !a_version;
        let look = said.starts_any(&[
            "check",
            "look",
            "search",
            "read",
            "show",
            "what's in",
            "what is in",
            "how does",
            "how do",
            "where in",
            "where is",
            "find",
            "why",
            "explain",
            "is there",
            "are there",
            "anything",
            "any",
        ]);
        if change && !said.has_phrase("make yourself") {
            return Some(Intent::ImproveSelf(said.text()));
        }
        if look {
            return Some(Intent::InspectSelf(said.text()));
        }
    }
    let folder_reading = said
        .after_any(&[
            "index",
            "start reading",
            "learn",
            "you can read",
            "you may read",
            "you can look inside",
            "you can look in",
            "read through",
        ])
        .or_else(|| {
            let all = said.after_any(&["read"])?;
            all.has_any(&["folder", "directory"]).then_some(all)
        });
    if let Some(folder) = folder_reading.and_then(|f| f.folder_name()) {
        return Some(Intent::ReadFolder(folder));
    }
    let stop_reading = said.after_any(&[
        "stop reading",
        "stop indexing",
        "stop looking in",
        "forget what's in",
    ]);
    if let Some(what) = &stop_reading {
        let all = [
            "files",
            "everything",
            "folders",
            "anything",
            "documents and files",
        ];
        let what = what.low.join(" ");
        let what = what.trim_start_matches("in ").trim_start_matches("inside ");
        let what = what.trim_start_matches("all ").trim_start_matches("my ");
        if all.contains(&what) {
            return Some(Intent::ForgetFolder(EVERY_FOLDER.into()));
        }
    }
    if let Some(folder) = stop_reading.and_then(|f| f.folder_name()) {
        return Some(Intent::ForgetFolder(folder));
    }
    None
}

/// Reads things the user wants kept in mind, said in their own words, and what
/// they want to know or delete of it.
fn learning(said: &Said) -> Option<Intent> {
    let learn = |lesson| Some(Intent::Learn(lesson));
    if let Some(name) = said.after_any(&["call me", "my name is", "my name's", "i go by"]) {
        let sensible = (1..=3).contains(&name.low.len())
            && !name.has_any(&[
                "when", "if", "later", "back", "tomorrow", "a", "an", "crazy",
            ]);
        return sensible.then(|| Intent::Learn(Lesson::CallMe(name.text())));
    }
    let answers = said.has_any(&["answers", "answer", "replies", "responses"]);
    if (answers && said.has_any(&["short", "shorter", "brief", "briefer", "concise"]))
        || said.is_any(&[
            "be brief",
            "be concise",
            "keep it short",
            "you talk too much",
        ])
    {
        return learn(Lesson::Brief(true));
    }
    if answers && said.has_any(&["longer", "long", "detailed", "fuller", "more"]) {
        return learn(Lesson::Brief(false));
    }
    if let Some(rest) = said.after_any(&["when i say"]) {
        let (word, app) = rest.split_at_any(&["open", "i mean", "launch", "start", "use"])?;
        return learn(Lesson::Means {
            word: word.text().to_lowercase(),
            app: app.text(),
        });
    }
    if let Some(rest) = said.after_any(&["use", "always use", "i use", "i always use"]) {
        let (app, word) = rest.split_at_any(&["as my", "for my", "as the", "for", "as"])?;
        let word = word.without_article();
        let known = word.has_any(&[
            "browser", "email", "mail", "music", "editor", "terminal", "calendar", "notes", "chat",
            "writing", "photos", "video", "videos",
        ]);
        return (known && word.low.len() <= 3 && app.low.len() <= 3).then(|| {
            Intent::Learn(Lesson::Means {
                word: word.text().to_lowercase(),
                app: app.text(),
            })
        });
    }
    if let Some(note) = said.after_any(&[
        "remember that",
        "remember",
        "keep in mind that",
        "keep in mind",
        "don't forget that",
    ]) {
        let question = note.starts_any(&["when", "what", "how", "me", "that time", "to"]);
        return (!question && note.low.len() >= 2)
            .then(|| Intent::Learn(Lesson::Note(note.text())));
    }
    if said.is_any(&[
        "what do you know about me",
        "what have you learned about me",
        "what have you learned",
        "what do you remember about me",
        "what do you remember",
        "show me what you know about me",
        "what did you learn about me",
    ]) {
        return Some(Intent::WhatYouKnow);
    }
    if let Some(wish) = super::window::understand(&said.text()) {
        return Some(Intent::WhatHeRead(wish));
    }
    if said.is_any(super::frustrated::ASKS) {
        return Some(Intent::WhatFrustratedThem);
    }
    if said.is_any(&[
        "what do you store",
        "what do you store about me",
        "what do you keep",
        "what do you keep about me",
        "what data do you have",
        "what data do you have on me",
        "show me my data",
        "where is my data",
        "where do you keep my data",
        "where is my data stored",
    ]) {
        return Some(Intent::ShowStores);
    }
    if said.is_any(&[
        "nuke",
        "nuke it",
        "nuke everything",
        "nuke my data",
        "forget everything",
        "forget everything we said",
        "forget it all",
        "erase everything you know",
        "erase my data",
        "delete my data",
        "delete all my data",
        "delete everything you know",
        "delete everything you have on me",
        "wipe my data",
        "wipe your memory",
        "erase your memory",
    ]) {
        return Some(Intent::Boxes(Page::Delete));
    }
    if said.is_any(&[
        "export my data",
        "export all my data",
        "export everything you have on me",
        "back up my talkos data",
        "take my data with me",
    ]) {
        return Some(Intent::Boxes(Page::Export));
    }
    if said.is_any(&[
        "forget everything about me",
        "forget all about me",
        "forget me",
        "forget what you know about me",
        "forget everything you know about me",
    ]) {
        return Some(Intent::Forget(String::new()));
    }
    // The town for the weather is a setting, not something they told me.
    if let Some(town) = weather::understand(&said.text()).filter(|ask| ask.keep) {
        return Some(Intent::Weather(town));
    }
    let gone = said.after_any(&["forget that", "forget about", "forget"])?;
    if gone.is_empty() || gone.has_any(&["it", "conversation", "chat"]) || gone.starts("what's in")
    {
        return None;
    }
    Some(Intent::Forget(gone.without_article().text()))
}

/// Reads requests for help with the command line: known jobs, and what a
/// command does.
fn terminal(said: &Said) -> Option<Intent> {
    if let Some(plan) = recipe(&said.low, &said.raw) {
        return Some(Intent::Recipe {
            summary: plan.summary,
            command: plan.commands.join(" && "),
        });
    }
    let command = if let Some(rest) = said.after_any(&["what does", "what would"]) {
        let last = rest.low.last()?.as_str();
        let rest = rest
            // "What does this command do: tar -x" has the command at the end.
            .after_any(&["the command", "this command do", "this command"])
            .unwrap_or(rest.clone());
        if matches!(last, "do" | "mean") && rest.ends(last) {
            rest.slice(0, rest.low.len() - 1)
        } else {
            rest
        }
    } else {
        said.after_any(&[
            "explain the command",
            "explain this command",
            "is it safe to run",
            "teach me",
            "how does the command",
        ])?
    };
    let text = command.text();
    let first = command.low.first()?.as_str();
    let known =
        PROGRAMS.contains(&first) || crate::core::assistant::teach::describe(&text).is_some();
    known.then_some(Intent::DescribeCommand(text))
}

/// Reads what someone wants explained: "explain 2", "explain that", "explain
/// notes.txt", "what does run.sh do".
///
/// "Explain gravity" is a question for the model, so it gives None.
fn explain(said: &Said) -> Option<Intent> {
    if said.is_any(&[
        "what does the terminal say",
        "what does my terminal say",
        "what's in my terminal",
        "what's on my terminal",
        "what's in the terminal",
        "look at my terminal",
        "look at the terminal",
        "read my terminal",
        "explain my terminal",
        "explain the terminal",
        "explain the output",
        "explain that output",
        "explain this output",
        "explain the last output",
        "what does that output mean",
        "what does this output mean",
        "what does the output mean",
        "what did that print",
        "what did that command do",
        "what did that command say",
        "what did the last command do",
        "summarize the output",
        "summarize that output",
    ]) {
        return Some(Intent::Explain(What::Terminal));
    }
    if said.starts("what does") && said.ends("do") && said.low.len() == 4 {
        let name = said.slice(2, 3);
        return name
            .names_files()
            .then(|| Intent::Explain(What::File(name.text())));
    }
    let rest = said.after_any(&[
        "explain",
        "explain to me",
        "walk me through",
        "summarize",
        "tell me about",
    ])?;
    if let [word] = rest.low.as_slice() {
        if let Ok(number) = word.trim_start_matches('#').parse() {
            return Some(Intent::Explain(What::Result(number)));
        }
    }
    if said.starts("explain")
        && rest.is_any(&[
            "that",
            "this",
            "it",
            "what just happened",
            "more",
            "that more",
        ])
    {
        return Some(Intent::Explain(What::Last));
    }
    let names_one = rest
        .low
        .iter()
        .any(|w| has_extension(w) || w.starts_with("~/") || w.starts_with('/'));
    let file = rest.after_any(&["this file", "the file", "my file", "file"]);
    match file {
        Some(file) if !file.is_empty() => Some(Intent::Explain(What::File(file.text()))),
        _ if names_one && rest.low.len() <= 4 => {
            Some(Intent::Explain(What::File(rest.without_article().text())))
        }
        _ => None,
    }
}

/// Reads questions about the last thing that went wrong, and the wish to have
/// it fixed.
fn failure(said: &Said) -> Option<Intent> {
    let fix = [
        "fix it",
        "fix that",
        "fix this",
        "can you fix it",
        "can you fix that",
        "make it work",
        "try to fix it",
        "fix the error",
        "fix the problem",
        "how do i fix it",
        "how do i fix that",
        "how do i fix this",
    ];
    if said.is_any(&fix) {
        return Some(Intent::FixFailure);
    }
    let why = [
        "what went wrong",
        "what happened",
        "what just happened",
        "why did that fail",
        "why did it fail",
        "why did this fail",
        "why didn't that work",
        "why didn't it work",
        "why did that not work",
        "what's wrong",
        "what was the error",
        "explain the error",
        "explain that error",
        "explain this error",
        "what does that error mean",
        "what does this error mean",
        "why is it broken",
        "what broke",
        "that didn't work",
        "it didn't work",
        "it failed",
        "that failed",
    ];
    let last = said.has_any(&["command", "commands"])
        && said.has_any(&["fail", "failed", "error", "wrong", "broke", "break"])
        && said.has_any(&["last", "my", "that", "the", "previous"]);
    (said.is_any(&why) || last).then_some(Intent::ExplainFailure)
}

/// Reads orders for windows that are open: minimize, maximize, close, force to
/// quit, left or right, side by side.
fn windows(said: &Said) -> Option<Intent> {
    let order = |action, which| Some(Intent::Windows(Order::Do(action, which)));
    if said.is_any(&[
        "show the desktop",
        "show my desktop",
        "show desktop",
        "clear the screen of windows",
        "hide all windows",
        "hide everything",
    ]) {
        return order(Move::Minimize, Which::All);
    }
    // "Side by side" has to be looked for before "to the left", because it
    // names two windows.
    if said.ends("side") && said.has_phrase("side by side") {
        let both = said.after_any(&["put", "show", "open", "place", "tile"])?;
        let (left, right) = both.split_at_any(&["and", "next to", "with"])?;
        let right = match right.position("side by side") {
            Some((at, _)) => right.slice(0, at),
            None => right,
        };
        return Some(Intent::Windows(Order::SideBySide(
            left.window_name(),
            right.window_name(),
        )));
    }
    for (side, action) in [("left", Move::Left), ("right", Move::Right)] {
        let ending = [
            format!("to the {side}"),
            format!("on the {side}"),
            format!("on the {side} side"),
            format!("to the {side} side"),
        ];
        let what = said.after_any(&["put", "move", "tile", "snap", "place"]);
        let split = what.and_then(|w| {
            ending
                .iter()
                .find_map(|e| w.position(e).filter(|(_, to)| *to == w.low.len()))
                .map(|(at, _)| w.slice(0, at))
        });
        if let Some(what) = split.filter(|w| {
            // Parts of the desktop are settings, not windows.
            let part = [
                "dock", "taskbar", "clock", "panel", "bar", "buttons", "button", "icons",
            ];
            !w.is_empty() && !w.names_files() && !w.has_any(&part)
        }) {
            return order(action, what.which_window());
        }
    }
    // "Make firefox full screen"
    let whole = [
        "in full screen",
        "full screen",
        "fullscreen",
        "maximized",
        "maximised",
    ];
    // "Get firefox out of full screen", "exit full screen".
    let big = ["full screen", "fullscreen", "full-screen"];
    let leaves = said.has_phrase("out of")
        || said.has_any(&["exit", "leave", "stop", "end", "quit", "undo"])
        || said.has_any(&["unmaximize", "unmaximise"]);
    if leaves && (big.iter().any(|w| said.has_phrase(w)) || said.has("unmaximize")) {
        let what = said.after_any(&["get", "take", "bring", "unmaximize", "unmaximise"]);
        let what = what.map(|w| match w.position("out of") {
            Some((at, _)) => w.slice(0, at),
            None => w,
        });
        let which = what.map_or(Which::This, |w| w.which_window());
        return order(Move::Back, which);
    }
    let what = said.after_any(&["make", "put", "set"]).and_then(|w| {
        let ends = |e: &&str| w.position(e).filter(|(_, to)| *to == w.low.len());
        let (at, _) = whole.iter().find_map(ends)?;
        Some(w.slice(0, at))
    });
    if let Some(what) = what.filter(|w| !w.is_empty() && !w.names_files()) {
        return order(Move::Maximize, what.which_window());
    }
    let force = ["force quit", "force close", "force stop", "kill the app"];
    if let Some(what) = said.after_any(&force).filter(|w| !w.is_empty()) {
        return order(Move::Force, what.which_window());
    }
    let verbs: &[(&[&str], Move)] = &[
        (&["minimize", "minimise", "tuck away"], Move::Minimize),
        (
            &["maximize", "maximise", "full screen", "fullscreen"],
            Move::Maximize,
        ),
        (&["close", "quit", "exit"], Move::Close),
    ];
    let (what, action) = verbs
        .iter()
        .find_map(|(words, action)| Some((said.after_any(words)?, *action)))?;
    // "close the ticket about payments" is about something else.
    let long = what.low.len() > 6 && !what.has_any(&["except", "but"]);
    let files = what.names_files() && !what.is_any(&["files", "the files app", "files window"]);
    if long || files || what.has_any(&["chat", "conversation", "port", "account"]) {
        return None;
    }
    order(action, what.which_window())
}

/// Reads a wish about the size of everything: "everything is tiny now", "it's
/// all way too big". Nothing in particular is meant, so it is the screen.
///
/// Returns None as soon as one word means something in particular.
fn all_of_it(said: &Said) -> Option<Zoom> {
    let all = said.has("everything")
        || said.has("things") && said.has_any(&["are", "look", "make", "all"])
        || said.has("all") && said.has_any(&["it", "it's", "its", "that's", "looks"]);
    let asks = [
        "what", "why", "how", "which", "where", "who", "find", "delete", "move", "is", "are",
    ];
    if !all || said.low.len() > 10 || said.low.first().is_some_and(|w| asks.contains(&w.as_str())) {
        return None;
    }
    // Any other word means something in particular.
    const SMALL: &str = "tiny small little teeny minuscule miniscule microscopic itty right";
    const BIG: &str = "big huge giant enormous gigantic large massive";
    const AROUND: &str =
        "everything things all it it's its that's is are looks look too to so way \
                          very really much now just here on this the my computer desktop screen \
                          make a bit lot got went became become suddenly please can you i can't \
                          read see anything oh no ugh still gone bigger larger smaller and size \
                          fit fits";
    let one_of = |list: &str, word: &str| list.split_whitespace().any(|w| w == word);
    let has = |list: &str| said.low.iter().any(|w| one_of(list, w));
    let known = [SMALL, BIG, AROUND];
    let plain = said
        .low
        .iter()
        .all(|w| known.iter().any(|list| one_of(list, w)));
    if !plain {
        return None;
    }
    if said.has_any(&["bigger", "larger"]) {
        Some(Zoom::More)
    } else if said.has("smaller") || has(BIG) {
        Some(Zoom::Less)
    } else {
        has(SMALL).then_some(Zoom::Suits)
    }
}

/// Reads a wish about how big things on the screen are: "I want the screen
/// bigger", "set the display to 125 percent". Text, brightness and the like
/// have rules of their own.
fn screen_size(said: &Said) -> Option<Zoom> {
    if let Some(zoom) = all_of_it(said) {
        return Some(zoom);
    }
    let other = [
        "text",
        "font",
        "letters",
        "clock",
        "screenshot",
        "keyboard",
        "brightness",
        "reader",
        "bright",
        "brighter",
        "pointer",
        "window",
    ];
    if !said.has_any(&["screen", "display", "monitor"]) || said.has_any(&other) {
        return None;
    }
    // Only from 100 to 300 percent. Any other number is no size for a screen.
    let percent = said.low.iter().find_map(|w| {
        let number: u32 = w.trim_end_matches('%').parse().ok()?;
        (100..=300).contains(&number).then_some(number)
    });
    let sized = ["percent", "%", "scale", "scaling", "zoom"];
    let marked = said.has_any(&sized) || said.low.iter().any(|w| w.ends_with('%'));
    if let Some(percent) = percent.filter(|_| marked) {
        return Some(Zoom::Percent(percent));
    }
    if said.has_any(&["normal", "usual", "original"]) && said.has_any(&["size", "scale"]) {
        return Some(Zoom::Percent(100));
    }
    let small = said.has_phrase("too small") || said.has_phrase("zoom in");
    let big = said.has_phrase("too big") || said.has_phrase("zoom out");
    if small || said.has_any(&["bigger", "larger", "enlarge"]) {
        Some(Zoom::More)
    } else if big || said.has("smaller") {
        Some(Zoom::Less)
    } else {
        None
    }
}

/// Reads questions about old chats. An empty text in the request means no
/// topic, as in "what did we talk about?".
fn chats(said: &Said) -> Option<Intent> {
    let topic = said.after_any(&[
        "what did we say about",
        "what did we decide about",
        "what did we decide on",
        "what did i say about",
        "what did you say about",
        "what did i tell you about",
        "what did you tell me about",
        "what have we said about",
        "when did we talk about",
        "when did we discuss",
        "what did we talk about when",
        "did we talk about",
        "did we ever talk about",
        "have we talked about",
        "search my chats for",
        "search our chats for",
        "search chats for",
        "search the chat for",
        "search chat history for",
        "search my conversations for",
        "look through our chats for",
        "find the chat about",
        "find the chat where we talked about",
        "find the conversation about",
        "do you remember when we talked about",
        "do you remember what i said about",
        "do you remember what we said about",
        "remember when we talked about",
        "what do you remember about",
        "what do you know about my",
    ]);
    if let Some(topic) = topic.filter(|t| !t.is_empty()) {
        return Some(Intent::SearchChats(topic.text()));
    }
    said.is_any(&[
        "what did we talk about",
        "what were we talking about",
        "what did we talk about yesterday",
        "what did we talk about last time",
        "what did we discuss yesterday",
        "where did we leave off",
        "what were we doing",
    ])
    .then(|| Intent::SearchChats(String::new()))
}

// ============================================================================
// Internal Helpers: The Computer
// ============================================================================

/// What may stand for the whole computer in an order such as "restart it".
const COMPUTER: &[&str] = &[
    "computer",
    "pc",
    "laptop",
    "machine",
    "system",
    "everything",
    "it",
    "device",
];

/// Reads orders to shut down, restart, sleep, lock or log out.
///
/// A wrong guess would cost open work. So a question is never an order, and
/// nothing else than the computer may be named: "restart nginx" gives None.
fn power(said: &Said) -> Option<Intent> {
    if said.asks_for_an_explanation() {
        return None;
    }
    let rest = said.after_any(&["restart", "reboot", "restart into", "reboot into"]);
    if let Some(rest) = rest {
        if rest.has_any(&["bios", "uefi", "firmware"]) {
            return Some(Intent::Power(PowerAction::RestartToFirmware));
        }
        if rest.only(COMPUTER) {
            return Some(Intent::Power(PowerAction::Restart));
        }
        return None;
    }
    if said.has_any(&["bios", "uefi"]) && said.starts_any(&["go", "open", "enter", "boot", "take"])
    {
        return Some(Intent::Power(PowerAction::RestartToFirmware));
    }
    let rest = said.after_any(&[
        "shut down",
        "shutdown",
        "power off",
        "power down",
        "turn off",
        "shut off",
        "switch off",
    ]);
    if let Some(rest) = rest {
        // "Turn off" alone could be about anything, but "shut down" can not.
        let bare = rest.is_empty() && !said.starts_any(&["turn off", "switch off", "shut off"]);
        if bare || (!rest.is_empty() && rest.only(COMPUTER)) {
            return Some(Intent::Power(PowerAction::ShutDown));
        }
    }
    if said.starts("turn")
        && said.ends("off")
        && said.low.len() > 2
        && said.slice(1, said.low.len() - 1).only(COMPUTER)
    {
        return Some(Intent::Power(PowerAction::ShutDown));
    }
    if said
        .after_any(&["shut"])
        .is_some_and(|r| r.ends("down") && r.slice(0, r.low.len() - 1).only(COMPUTER))
    {
        return Some(Intent::Power(PowerAction::ShutDown));
    }
    let action = if said.is_any(&[
        "sleep",
        "go to sleep",
        "suspend",
        "put the computer to sleep",
        "sleep the computer",
        "put it to sleep",
        "put my computer to sleep",
        "sleep mode",
    ]) {
        PowerAction::Sleep
    } else if said.is_any(&[
        "lock",
        "lock it",
        "lock the screen",
        "lock screen",
        "lock my screen",
        "lock the computer",
        "lock my computer",
        "lock up",
    ]) {
        PowerAction::Lock
    } else if said.is_any(&["log out", "log me out", "logout", "sign out", "sign me out"]) {
        PowerAction::LogOut
    } else {
        return None;
    };
    Some(Intent::Power(action))
}

/// Reads settings, taking them back, and switching to another window.
fn preference(said: &Said) -> Option<Intent> {
    if said.is_any(&[
        "undo",
        "undo that",
        "undo it",
        "put it back",
        "put that back",
        "change it back",
        "change that back",
        "set it back",
        "go back to how it was",
        "put it back the way it was",
        "put it back how it was",
    ]) {
        return Some(Intent::PutBack(PutBack::Last));
    }
    if said.is_any(&[
        "undo all settings",
        "undo all my settings",
        "undo all the settings",
        "undo all your changes",
        "undo everything you changed",
        "put everything back",
        "put all my settings back",
        "put all the settings back",
        "put my settings back",
    ]) {
        return Some(Intent::PutBack(PutBack::Everything));
    }
    if said.is_any(&[
        "what did you change",
        "what have you changed",
        "what settings did you change",
        "what settings have you changed",
        "which settings did you change",
        "show me what you changed",
        "show what you changed",
    ]) {
        return Some(Intent::WhatYouChanged);
    }
    if said.is_any(&[
        "list open windows",
        "open windows",
        "what's open",
        "what is open",
        "what windows are open",
        "which windows are open",
        "what do i have open",
        "list my windows",
    ]) {
        return Some(Intent::ShowWindows);
    }
    if let Some(what) = said.after_any(&[
        "switch to",
        "switch over to",
        "go to the window",
        "bring up",
        "go back to",
        "show",
    ]) {
        let what = what.without_article();
        let window = what.low.first().is_some_and(|w| w == "window") && what.low.len() == 2;
        if window || (!said.starts("show") && (1..=3).contains(&what.low.len())) {
            return Some(Intent::ToWindow(what.text()));
        }
    }
    if let Some(what) = said.after_any(&["undo the", "undo my", "undo"]) {
        if let Some(name) = preferences::named(&what.low) {
            return Some(Intent::PutBack(PutBack::About(name)));
        }
    }
    if let Some(zoom) = screen_size(said) {
        return Some(Intent::Scale(zoom));
    }
    if let Some(dark) = preferences::understand_dark(&said.low) {
        return Some(Intent::System(SystemAction::DarkMode(dark)));
    }
    preferences::understand(&said.low).map(Intent::Change)
}

/// Reads switches and levels: sound, brightness, dark mode, notifications,
/// Wi-Fi, Bluetooth, screenshots and the music that plays.
fn switches(said: &Said) -> Option<Intent> {
    if said.asks_for_an_explanation() {
        return None;
    }
    // What follows is about the speakers, and about the whole computer.
    if said.has_any(&["mic", "microphone", "mics"]) {
        return None;
    }
    let system = |action| Some(Intent::System(action));
    let direction = said.direction();

    if said.has("unmute") {
        return system(SystemAction::Mute(false));
    }
    if said.has("mute") {
        return system(SystemAction::Mute(true));
    }
    if said.has_any(&["louder"]) {
        return system(SystemAction::Volume(Level::Up));
    }
    if said.has("quieter") || said.is_any(&["too loud", "it's too loud", "that's too loud"]) {
        return system(SystemAction::Volume(Level::Down));
    }
    let sound =
        said.has("volume") || (said.has("sound") && !said.has_any(&["settings", "file", "files"]));
    if sound {
        match direction {
            Some(level) => return system(SystemAction::Volume(level)),
            None if said.has("off") => return system(SystemAction::Mute(true)),
            None if said.has("on") => return system(SystemAction::Mute(false)),
            None => {}
        }
    }
    let screen = said.has_any(&["screen", "display", "monitor"]);
    if said.has("brighter") || (screen && said.is_any(&["it's too dark", "the screen is too dark"]))
    {
        return system(SystemAction::Brightness(Level::Up));
    }
    if said.has("dimmer") || said.starts("dim") || said.is_any(&["the screen is too bright"]) {
        return system(SystemAction::Brightness(
            direction
                .filter(|l| matches!(l, Level::Set(_)))
                .unwrap_or(Level::Down),
        ));
    }
    if said.has("brightness") {
        if let Some(level) = direction {
            return system(SystemAction::Brightness(level));
        }
    }

    // On/off switches. Saying the name alone turns on a mode, but not a radio:
    // "wifi" by itself is more likely to be a question or a settings page.
    let on = said.on_or_off();
    let names_mode = said.low.len() <= 4;
    if said.has_phrase("dark mode") || said.has_phrase("dark theme") {
        return on
            .or(names_mode.then_some(true))
            .and_then(|on| system(SystemAction::DarkMode(on)));
    }
    if said.has_phrase("light mode") || said.has_phrase("light theme") {
        return on
            .or(names_mode.then_some(true))
            .and_then(|on| system(SystemAction::DarkMode(!on)));
    }
    if said.has_phrase("night light") || said.has_phrase("night mode") {
        return on
            .or(names_mode.then_some(true))
            .and_then(|on| system(SystemAction::NightLight(on)));
    }
    if said.has_phrase("do not disturb") || said.is_any(&["leave me alone", "no notifications"]) {
        return on
            .or(names_mode.then_some(true))
            .and_then(|on| system(SystemAction::DoNotDisturb(on)));
    }
    // Those of one app, or in one place, are a smaller wish than all of them.
    let only_some = said.has("from") || said.has_phrase("lock screen");
    if said.has("notifications") && !said.has("settings") && !only_some {
        return on.and_then(|on| system(SystemAction::DoNotDisturb(!on)));
    }
    if let Some(on) = on {
        if said.has_any(&["wifi", "wi-fi"])
            || (said.has("internet") && said.starts_any(&["turn", "switch"]))
        {
            return system(SystemAction::Wifi(on));
        }
        if said.has("bluetooth") {
            return system(SystemAction::Bluetooth(on));
        }
    }

    if said.has_any(&["screenshot", "screenshots"])
        && said.starts_any(&["take", "screenshot", "grab", "make", "capture"])
        || said.is_any(&["capture the screen", "capture my screen"])
    {
        return system(SystemAction::Screenshot);
    }
    let music = said.has_any(&["music", "song", "track", "playback", "audio"]);
    if said.is_any(&["pause"]) || music && said.starts_any(&["pause", "stop"]) {
        return system(SystemAction::Playing(false));
    }
    if said.is_any(&["play", "resume", "keep playing"])
        || (music && said.starts("resume"))
        || said.is_any(&["play music", "play some music", "play the music"])
    {
        return system(SystemAction::Playing(true));
    }
    // "Music back on"
    let only_music = said.low.len() <= 5
        && said.low.iter().all(|w| {
            let small = [
                "the", "my", "turn", "switch", "put", "back", "on", "off", "again",
            ];
            small.contains(&w.as_str()) || ["music", "song", "playback"].contains(&w.as_str())
        });
    if let Some(on) = on.filter(|_| music && only_music) {
        return system(SystemAction::Playing(on));
    }
    if said.is_any(&["next", "skip", "skip it"]) || (music && said.has_any(&["next", "skip"])) {
        return system(SystemAction::NextTrack);
    }
    if music && said.has_any(&["previous", "last"]) && said.starts_any(&["previous", "play", "go"])
    {
        return system(SystemAction::PreviousTrack);
    }
    None
}

/// Reads questions about this computer: the time, the battery, the room on the
/// disk, the memory, its health, the network and the system.
fn facts(said: &Said) -> Option<Intent> {
    // "What is the difference between RAM and disk space" is about computers,
    // not about this one.
    if said.starts_any(&[
        "what is the difference",
        "what's the difference",
        "why does a",
        "why do",
        "how does a",
        "how do computers",
        "what does",
        "what is a",
        "what's a",
        "what is an",
        "what's an",
    ]) && !said.has_any(&["my", "this"])
    {
        return None;
    }
    let fact = |fact| Some(Intent::Fact(fact));
    if said.is_any(&[
        "time",
        "what time is it",
        "what's the time",
        "the time",
        "what is the time",
        "tell me the time",
        "do you know what time it is",
    ]) {
        return fact(Fact::Time);
    }
    if said.is_any(&[
        "date",
        "what's the date",
        "what is the date",
        "what day is it",
        "what's today's date",
        "what is today's date",
        "what day is today",
        "what day is it today",
        "today's date",
        "what's the date today",
    ]) {
        return fact(Fact::Date);
    }
    // The rules below look for single words, so only a sentence that begins
    // like a question or names the thing first gets there.
    if what_runs(said) {
        return fact(Fact::Running);
    }
    let asks = said.starts_any(&[
        "how", "how's", "what", "what's", "show", "check", "is", "am", "do", "tell", "why",
        "battery", "disk", "memory", "ram",
    ]);
    if !asks {
        return None;
    }
    if said.has("battery") && !said.has("settings") {
        return fact(Fact::Battery);
    }
    let room = said.has_phrase("disk space")
        || said.has_phrase("free space")
        || said.has_phrase("storage")
        || said.has_phrase("space left")
        || said.has_phrase("space do i have")
        || said.has_phrase("disk full")
        || said.has_phrase("hard drive")
        || said.has_phrase("space is left");
    let using = said.has_phrase("taking up")
        || said.has_phrase("using up")
        || said.has_phrase("using all")
        || said.has_phrase("disk usage")
        || said.has_phrase("how big is")
        || said.has_phrase("uses the most");
    if (using && !said.has_any(&["memory", "ram", "cpu"]))
        && (said.has_any(&["space", "room", "disk", "folder"]) || said.starts("how big is"))
    {
        let folder = said
            .after_last_any(&["in", "of", "for"])
            .or_else(|| said.after_any(&["how big is"]))
            .and_then(|f| f.folder_name())
            .unwrap_or_else(|| "home".to_string());
        return fact(Fact::FolderSize(folder));
    }
    if room {
        return fact(Fact::DiskSpace);
    }
    let computer = said.has_any(&["computer", "system", "pc", "laptop", "machine"]);
    let health = [
        "anything wrong",
        "something wrong",
        "any problems",
        "any errors",
        "health check",
        "check the health",
        "healthy",
        "everything okay",
        "everything ok",
        "everything alright",
        "doing okay",
        "doing ok",
    ];
    if (computer && health.iter().any(|p| said.has_phrase(p)))
        || said.is_any(&[
            "health check",
            "check my computer",
            "check my system",
            "check the system",
            "how is my computer",
            "how's my computer",
            "how is my computer doing",
            "how's my computer doing",
            "is my computer okay",
            "is my computer ok",
            // A last "ok" is dropped as a filler word.
            "is my computer",
        ])
    {
        return fact(Fact::Health);
    }
    let slow = said.has_phrase("so slow")
        || said.has_phrase("running slow")
        || said.has("slowing")
        || (said.has_phrase("computer slow") && !said.has_phrase("a computer slow"))
        || said.has_phrase("fan so loud");
    let takes = said.has_any(&["using", "eating", "hogging", "taking"]);
    if takes && said.has_any(&["memory", "ram"]) {
        return fact(Fact::Hungry);
    }
    if slow || (takes && said.has_any(&["cpu", "processor"])) {
        return fact(Fact::Busy);
    }
    if said.has_any(&["memory", "ram"])
        && said.has_any(&["much", "free", "left", "usage", "used", "have"])
        && !said.has("you")
    {
        return fact(Fact::Memory);
    }
    let is_it_up = said.low.first().is_some_and(|w| w == "is" || w == "are")
        && said.low.len() <= 7
        && said.has_any(&["internet", "wifi", "wi-fi", "network", "connection"])
        && said.has_any(&["working", "up", "down", "connected", "ok", "okay", "online"]);
    if is_it_up
        || said.has_phrase("ip address")
        || said.has_phrase("my ip")
        || said.is_any(&[
            "am i online",
            "am i connected",
            "is the internet working",
            "do i have internet",
            "what wifi am i on",
            "what network am i on",
            "is my wifi working",
            "is the wifi working",
        ])
    {
        return fact(Fact::Network);
    }
    if said.is_any(&[
        "what computer is this",
        "what system is this",
        "what version is this",
        "what version of ubuntu is this",
        "what version of ubuntu do i have",
        "which ubuntu is this",
        "what ubuntu version is this",
        "what os is this",
        "system info",
        "show system info",
        "what hardware do i have",
        "tell me about this computer",
        "what kernel am i running",
        "what are my specs",
        "what's my computer",
    ]) {
        return fact(Fact::System);
    }
    if said.is_any(&[
        "am i admin",
        "am i an admin",
        "am i the admin",
        "am i root",
        "am i administrator",
        "am i the administrator",
        "am i an administrator",
        "do i have admin rights",
        "can i use sudo",
        "what shell am i using",
        "what shell is this",
        "which shell am i using",
        "what terminal is this",
        "is this a virtual machine",
        "am i in a virtual machine",
        "is this a vm",
        "am i in a container",
        "am i in admin mode",
        "what kind of terminal is this",
    ]) {
        return fact(Fact::Situation);
    }
    None
}

/// Reads a sum, or a question about the weather.
fn calculate(said: &Said) -> Option<Intent> {
    if let Some(ask) = weather::understand(&said.text()) {
        return Some(Intent::Weather(ask));
    }
    let rest = said
        .after_any(&[
            "what's",
            "what is",
            "calculate",
            "how much is",
            "compute",
            "work out",
        ])
        .unwrap_or_else(|| said.clone());
    arithmetic(&rest.low.join(" ")).map(Intent::Calculate)
}

/// Returns the sum for an average, or None if none is asked for.
///
/// "The average of 3, 8 and 22", "average, 6,14,90,30", "88 92 and 79 on
/// average": all of it is figures, and what is wanted of them.
fn average(text: &str) -> Option<String> {
    let here = crate::core::numbers::Marks::here();
    let mut figures = Vec::new();
    let mut wanted = false;
    for word in text.split_whitespace() {
        let word = word.trim_matches([',', ';', ':', '(', ')']);
        match word {
            "average" | "mean" | "avg" => wanted = true,
            "" | "the" | "of" | "and" | "&" | "on" | "for" | "these" | "numbers" => {}
            _ => match here.plain(word) {
                Some(one) => figures.push(one),
                None => {
                    for part in word.split([',', ';']).filter(|part| !part.is_empty()) {
                        figures.push(here.plain(part)?);
                    }
                }
            },
        }
    }
    // "1,200,300" alone is one number for `plain`, and three to whoever asks.
    (wanted && figures.len() > 1).then(|| average_of(&figures))
}

/// Returns the sum that gives the average of these, such as "(3+8+22)/3". A
/// figure below zero gets brackets of its own.
pub(super) fn average_of(figures: &[String]) -> String {
    let each = figures.iter().map(|figure| match figure.starts_with('-') {
        true => format!("({figure})"),
        false => figure.clone(),
    });
    let all = each.collect::<Vec<_>>().join("+");
    format!("({all})/{}", figures.len())
}

/// Turns spoken arithmetic into an expression, or None if it is anything else.
/// "12 times 7" gives "12*7".
fn arithmetic(text: &str) -> Option<String> {
    if let Some(sum) = average(text) {
        return Some(sum);
    }
    let mut text = format!(" {} ", crate::core::numbers::Marks::here().as_typed(text));
    for (words, sign) in [
        ("% of", "*0.01*"),
        (" percent of", "*0.01*"),
        (" plus ", "+"),
        (" minus ", "-"),
        (" times ", "*"),
        (" multiplied by ", "*"),
        (" divided by ", "/"),
        (" over ", "/"),
        (" x ", "*"),
        ("×", "*"),
        ("÷", "/"),
        (" squared", "^2"),
        (" to the power of ", "^"),
        (",", ""),
    ] {
        text = text.replace(words, sign);
    }
    let text = text.replace("square root of ", "sqrt ");
    let text = match text.trim().strip_prefix("sqrt ") {
        Some(n) => format!("sqrt({n})"),
        None => text.trim().to_string(),
    };
    let inner = text.strip_prefix("sqrt").unwrap_or(&text);
    let only_math = inner
        .chars()
        .all(|c| c.is_ascii_digit() || " .+-*/^()".contains(c));
    let has_digits = inner.chars().any(|c| c.is_ascii_digit());
    // A lone number is a pick from a list, and "2026-12-25" is a date.
    let has_sign = text.starts_with("sqrt")
        || inner
            .trim_start_matches('-')
            .contains(['+', '-', '*', '/', '^']);
    let date =
        inner.split('-').count() == 3 && inner.split('-').all(|p| p.len() == 2 || p.len() == 4);
    (only_math && has_digits && has_sign && !date).then_some(text)
}

// ============================================================================
// Internal Helpers: Files
// ============================================================================

/// Reads orders to copy, move, rename, delete or list files, and to make a
/// folder.
///
/// A `?` in here gives up as soon as a part is missing, because half an order
/// about files is no order.
fn file_changes(said: &Said) -> Option<Intent> {
    let change = |change| Some(Intent::Files(change));
    let made = said.after_any(&[
        "make a copy of",
        "create a copy of",
        "make a duplicate of",
        "duplicate",
        "copy",
    ]);
    // `made` is what follows the verb for copying. A name at the end makes it a
    // copy in the same folder.
    if let Some(rest) = &made {
        let named = rest.split_at_last_any(&["called", "named", "under the name"]);
        if let Some((what, name)) = named {
            return change(FileChange::Duplicate {
                from: what.file_name()?,
                name: Some(name.file_name()?),
            });
        }
        let bare = rest
            .split_at_any(&["to", "into", "onto", "in", "as"])
            .is_none();
        if bare && said.after_any(&["copy"]).is_none() {
            return change(FileChange::Duplicate {
                from: rest.file_name()?,
                name: None,
            });
        }
    }
    if let Some(rest) = made.or_else(|| said.after_any(&["back up", "backup"])) {
        let (what, place) = rest.split_at_any(&["to", "into", "onto"])?;
        let (place, except) =
            match place.split_at_any(&["except", "excluding", "without", "but not", "skipping"]) {
                Some((place, except)) => (place, Some(except.without_article().text())),
                None => (place, None),
            };
        // "copy the project folder except target to the usb"
        let (what, except) =
            match what.split_at_any(&["except", "excluding", "without", "but not", "skipping"]) {
                Some((what, early)) => (what, Some(early.without_article().text())),
                None => (what, except),
            };
        return change(FileChange::Copy {
            from: what.file_name()?,
            to: place.file_name()?,
            except,
        });
    }
    if let Some(rest) = said.after_any(&["move", "rename", "change the name of"]) {
        let (what, place) = rest.split_at_any(&["to", "into"])?;
        let trash = ["trash", "bin", "garbage", "trash can", "recycle bin"];
        if said.after_any(&["move"]).is_some() && place.without_article().is_any(&trash) {
            return change(FileChange::Trash {
                what: what.file_name()?,
                folder: None,
                older_than_days: None,
            });
        }
        // Many at once, by their ending: "all the txt files".
        let many = what.has_any(&["all", "every", "each"]) || what.has("files");
        if many && all_of_a_kind(&what.text()).is_none() {
            return None;
        }
        let from = what.file_name()?;
        let to = place.file_name()?;
        if said.after_any(&["move"]).is_none() {
            let whole = Path::new(&to).extension().is_some();
            if !whole && !super::names::reads_like_a_name(&to) {
                return None;
            }
            return change(FileChange::Move { from, to });
        }
        // Windows go to a desktop with a number, and nothing on the disk does.
        if workspaces::is_one(&place.text()) {
            return None;
        }
        // Where something goes is a place that is there, and never a new name.
        // "Move a.txt to b.txt" gives the whole name.
        let is_a_name = to.contains('/') || Path::new(&to).extension().is_some();
        return change(FileChange::Move {
            from,
            to: if is_a_name { to } else { format!("{to}/") },
        });
    }
    // "Put everything older than a week in the trash" deletes it.
    let thrown = said
        .after_any(&["put", "throw", "toss", "send", "drop", "chuck", "dump"])
        .and_then(|rest| rest.split_at_last_any(&["in", "into", "to"]))
        .filter(|(_, place)| {
            place
                .without_article()
                .is_any(&["trash", "bin", "garbage", "trash can", "recycle bin"])
        })
        .map(|(what, _)| what);
    if let Some(what) = &thrown {
        if what.is_any(&["it", "that", "this", "them", "these", "those"]) {
            return None;
        }
    }
    if let Some(rest) = said.after_any(&["put"]).filter(|_| thrown.is_none()) {
        // "put a.txt in the taxes folder", never "put the dock on the left".
        let (what, place) = rest.split_at_any(&["in", "into", "inside"])?;
        let name = what.file_name()?;
        let is_a_file = name
            .rsplit_once('.')
            .is_some_and(|(stem, end)| !stem.is_empty() && (1..=5).contains(&end.len()));
        if !is_a_file {
            return None;
        }
        return change(FileChange::Move {
            from: name,
            // Into a folder that is there, never to a new name.
            to: format!("{}/", place.file_name()?.trim_end_matches('/')),
        });
    }
    let deleted = || said.after_any(&["delete", "remove", "trash", "throw away", "get rid of"]);
    if let Some(rest) = thrown.or_else(deleted) {
        if rest.has_any(&[
            "chat",
            "chats",
            "conversation",
            "memory",
            "line",
            "word",
            "app",
            "program",
            "package",
        ]) {
            return None;
        }
        let (rest, older_than_days) = match rest.split_at_any(&[
            "older than",
            "that are older than",
            "that is older than",
            "that's older than",
            "thats older than",
        ]) {
            Some((rest, age)) => (rest, Some(age.days()?)),
            None => (rest, None),
        };
        let (what, folder) = match rest.split_at_last_any(&["in", "from", "inside"]) {
            Some((what, folder)) => (what, folder.folder_name()),
            None => (rest, None),
        };
        return change(FileChange::Trash {
            what: what.file_name()?,
            folder,
            older_than_days,
        });
    }
    if let Some(rest) = said.after_any(&["create", "make", "new", "add"]) {
        let rest = rest.without_article();
        let name = rest.after_any(&[
            "new folder called",
            "new folder named",
            "folder called",
            "folder named",
            "new folder",
            "folder",
            "directory called",
            "directory",
        ])?;
        // "Called" says that it is a name, and so do quotes.
        let given = rest.has_any(&["called", "named"]) || rest.text().contains('"');
        let (name, folder) = match name.split_at_any(&["called", "named"]) {
            // "A folder for me at home called Money": the place comes first.
            Some((place, name)) => {
                let place = place.after_any(&["for me"]).unwrap_or(place);
                let place = place
                    .after_any(&["in", "inside", "on", "at"])
                    .unwrap_or(place);
                (name, place.folder_name().filter(|p| p != "for me"))
            }
            None => match name.split_at_last_any(&["in", "inside", "on"]) {
                Some((name, folder)) => (name, folder.folder_name()),
                None => (name, None),
            },
        };
        let name = name.after_any(&["called", "named"]).unwrap_or(name);
        let name = super::names::only_the_name(&name.file_name()?);
        if !given && !super::names::reads_like_a_name(&name) {
            return None;
        }
        return change(FileChange::MakeFolder { name, folder });
    }
    let listed = said.after_any(&[
        "what's in",
        "what is in",
        "list",
        "list the files in",
        "show me what's in",
        "what files are in",
        "what do i have in",
        "list files in",
    ]);
    if let Some(folder) =
        listed.and_then(|f| f.after_any(&["the files in", "files in"]).or(Some(f)))
    {
        let known = folder.has_any(&["folder", "directory"]) || folder.names_a_place();
        return known
            .then(|| folder.folder_name())
            .flatten()
            .map(|f| Intent::Files(FileChange::List(f)));
    }
    None
}

/// Reads the wish to find files, by their name, kind, age or size, or by what
/// is written in them.
fn find_files(said: &Said) -> Option<Intent> {
    if let Some(rest) = said.after_any(&[
        "what are my",
        "show me my",
        "show me the",
        "show my",
        "find the",
        "find my",
        "what's my",
    ]) {
        if rest.has_any(&["biggest", "largest"]) {
            return Some(Intent::FindFiles(rest.file_request(true)));
        }
    }
    if said.starts_any(&["biggest", "largest"]) && said.has_any(&["file", "files"]) {
        return Some(Intent::FindFiles(said.file_request(true)));
    }

    let strong = said.after_any(&[
        "find",
        "locate",
        "search for",
        "look for",
        "find me",
        "search my files for",
        "hunt down",
        "where did i put",
        "where did i save",
        "i'm looking for",
        "i can't find",
        "i lost",
    ]);
    let weak = said.after_any(&[
        "where is",
        "where's",
        "where are",
        "show me",
        "show",
        "do i have",
        "do i have any",
        "get me",
        "list",
        "list out",
        "display",
        "give me",
    ]);
    // Many at once are for the screen, and one can be for paper,
    // or is there to be opened.
    let many = |rest: &Said| {
        rest.names_files()
            && (rest.has_any(&["all", "every"])
                || rest.low.last().is_some_and(|word| word.ends_with('s')))
    };
    let weak = weak.or_else(|| {
        said.after_any(&["print out", "print", "pull up"])
            .filter(many)
    });
    // "Find" is mostly about files, so it counts without naming one. With "show
    // me" or "where is", what follows has to be about files.
    let (rest, certain) = match (strong, weak) {
        (Some(rest), _) => (rest, true),
        (None, Some(rest)) => (rest, false),
        _ => return None,
    };
    if rest.is_empty() || rest.has_phrase("out ") || rest.starts_any(&["out", "how"]) {
        return None;
    }
    // What is written in a file, rather than its name.
    let inside = [
        "about",
        "that mention",
        "mentioning",
        "containing",
        "that contain",
        "that say",
        "that talk about",
        "with the word",
        "with the words",
        "which mention",
    ];
    if let Some((what, topic)) = rest.split_at_any(&inside) {
        if what.names_files() || what.has("notes") {
            return Some(Intent::SearchInFiles(topic.without_article().text()));
        }
    }
    let mine =
        rest.starts_any(&["my", "that", "the"]) || rest.names_files() || rest.time_span().is_some();
    // "where is Lisbon" and "find a good recipe" are not about files.
    let general =
        rest.starts_any(&["a", "an", "some", "me a", "me an", "me some"]) && !rest.names_files();
    if general || (!certain && !(rest.names_files() || (rest.starts("my") && said.starts("where"))))
    {
        return None;
    }
    if !mine && rest.low.len() > 5 {
        return None;
    }
    let request = rest.file_request(false);
    let empty = request.words.is_empty() && request.kind.is_none() && request.within.is_none();
    (!empty).then_some(Intent::FindFiles(request))
}

/// Things people want to do, and the kind of application that does it.
const ACTIVITIES: &[(&str, &str)] = &[
    ("browse the internet", "browser"),
    ("browse the web", "browser"),
    ("go online", "browser"),
    ("surf the web", "browser"),
    ("get on the internet", "browser"),
    ("go on the internet", "browser"),
    ("check my email", "email"),
    ("check my mail", "email"),
    ("write a document", "word"),
    ("write a letter", "word"),
    ("type a letter", "word"),
    ("make a spreadsheet", "excel"),
    ("make a presentation", "powerpoint"),
    ("see my files", "files"),
    ("look at my files", "files"),
    ("see my calendar", "calendar"),
    ("check my calendar", "calendar"),
    ("install an app", "app store"),
    ("install a program", "app store"),
];

/// Reads orders to open an app, a file, a folder or a page. What it is gets
/// found out later: the request only has the name.
fn open(said: &Said) -> Option<Intent> {
    if let Some((_, app)) = ACTIVITIES.iter().find(|(words, _)| said.is_any(&[words])) {
        return Some(Intent::Open(app.to_string()));
    }
    let rest = said.after_any(&[
        "open",
        "open up",
        "launch",
        "start",
        "fire up",
        "start up",
        "bring up",
        "pull up",
        "go to",
        "take me to",
        "show me",
        "run",
        "switch to",
        "i need",
        "get me",
    ])?;
    let rest = rest.without_article();
    // Verbs with other everyday meanings only count when what follows is
    // plainly something to open.
    let vague = said.starts_any(&[
        "show me",
        "i need",
        "get me",
        "start",
        "run",
        "go to",
        "take me to",
        "switch to",
    ]);
    let plain = rest.low.len() <= 3
        && !rest.starts_any(&[
            "a", "an", "to", "how", "what", "the way", "me", "help", "some",
        ]);
    if rest.is_empty() || rest.low.len() > 7 || (vague && !plain && !rest.names_a_place()) {
        return None;
    }
    Some(Intent::Open(rest.text()))
}

// ============================================================================
// Internal Helpers: Commands Typed as Commands
// ============================================================================

/// Programs whose names are not everyday verbs, so typing one means running it.
pub(super) const PROGRAMS: &[&str] = &[
    "ls",
    "cd",
    "pwd",
    "cat",
    "grep",
    "rg",
    "ps",
    "df",
    "du",
    "git",
    "cargo",
    "npm",
    "pip",
    "python",
    "python3",
    "node",
    "docker",
    "ssh",
    "curl",
    "wget",
    "tar",
    "chmod",
    "chown",
    "mkdir",
    "rmdir",
    "rm",
    "cp",
    "mv",
    "ln",
    "sudo",
    "apt",
    "snap",
    "systemctl",
    "journalctl",
    "dmesg",
    "ip",
    "ping",
    "uname",
    "whoami",
    "htop",
    "sed",
    "awk",
    "gcc",
    "rustc",
    "nano",
    "vim",
    "echo",
    "lsblk",
    "lsusb",
    "lspci",
    "free",
    "uptime",
    "nmcli",
    "dpkg",
    "flatpak",
    "ollama",
    "talkos",
];

/// Built into Bash, so there is no file by that name.
pub(super) const BUILT_IN: &[&str] = &[
    "cd",
    "echo",
    "export",
    "source",
    ".",
    "[",
    "test",
    "true",
    "false",
    "read",
    "set",
    "unset",
    "alias",
    "exit",
    "printf",
    "type",
    "ulimit",
    "umask",
    "wait",
    "eval",
    "exec",
    "command",
    ":",
    "trap",
    "shopt",
    "builtin",
    "declare",
    "typeset",
    "readonly",
    "pushd",
    "popd",
    "dirs",
    "getopts",
    "mapfile",
    "readarray",
    "disown",
    "unalias",
    "compgen",
    "fc",
];

/// Whether the text is a line of Bash that was copied or typed as it is. `here`
/// has the names of all programs on this computer.
///
/// It needs signs that only Bash has, a beginning unlike a sentence, and
/// programs that are really there.
fn is_line_of_bash(text: &str, here: &BTreeSet<String>) -> bool {
    let line = text.trim();
    let signs = [
        "&&", "||", " | ", "$(", " > ", " >> ", "2>", "<<", "<(", ">|",
    ];
    let is_option = |w: &str| {
        // A dash or two on their own are a pause in a sentence.
        w.strip_prefix("--")
            .or_else(|| w.strip_prefix('-'))
            .is_some_and(|name| name.starts_with(|c: char| c.is_ascii_alphanumeric()))
    };
    // "Sort them; then open them" is a sentence, unless it began with an "if".
    let has_branch = ["if ", "for ", "while ", "until "]
        .iter()
        .any(|word| line.starts_with(word));
    let signed = signs.iter().any(|s| line.contains(s))
        || has_branch && ["; do ", "; then "].iter().any(|s| line.contains(s));
    let has_option = line.split_whitespace().skip(1).any(is_option);
    // "$answer" is a name only Bash gives; "$5" is money.
    let has_name = line
        .split('$')
        .skip(1)
        .any(|after| after.starts_with(|c: char| c.is_ascii_alphabetic() || "_{(".contains(c)));
    let named = has_name
        && (has_option
            || line.contains(['"', '\''])
            || line
                .split_whitespace()
                .nth(1)
                .is_some_and(|w| w.starts_with('$')));
    let signed = signed || named;
    let written = signed || has_option;
    // A sentence starts with a capital letter and ends like one.
    let starts = line.starts_with(|c: char| c.is_ascii_lowercase() || "./~{([$_\\>".contains(c));
    if !written || !starts || line.ends_with(['?', '!']) {
        return false;
    }
    let Ok(script) = lexer::parse(line) else {
        return false;
    };
    let names: Vec<&str> = script.commands.iter().filter_map(|c| c.name()).collect();
    // Most of these are English words too, so alone they need more to go by.
    // "set -e", "command rm -r box": an option right behind it, or a program.
    let second = line.split_whitespace().nth(1).unwrap_or_default();
    let short = second.strip_prefix(['-', '+']).unwrap_or_default();
    let switch = (1..4).contains(&short.len()) && short.chars().all(|c| c.is_ascii_alphabetic());
    let starts_one = ["command", "builtin", "exec", "eval"].contains(names.first().unwrap_or(&""))
        && has_option
        && here.contains(second);
    let certain = signed && (has_option || line.contains(['$', '"', '\'']) || line.contains("<<"))
        || switch
        || starts_one;
    if names.is_empty() || !certain && names.iter().all(|n| BUILT_IN.contains(n)) {
        return false;
    }
    // What a "sudo apt install" in the same line brings along counts too, so
    // one that is missing is no reason to doubt the rest.
    let known = names
        .iter()
        .filter(|n| BUILT_IN.contains(n) || here.contains(**n))
        .count();
    let first = names
        .first()
        .is_some_and(|n| BUILT_IN.contains(n) || here.contains(*n));
    first && (known == names.len() || known * 2 > names.len() && line.contains("&&"))
}

/// Whether the text is meant as a command and not as a sentence. `here` has the
/// names of all programs on this computer.
pub(super) fn looks_like_a_command(text: &str, here: &BTreeSet<String>) -> bool {
    if is_line_of_bash(text, here) {
        return true;
    }
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    if first.starts_with("./") || (first.starts_with('/') && first[1..].contains('/')) {
        return true;
    }
    let second = words.next();
    let option = |w: &str| w.starts_with('-') && !w.trim_matches('-').is_empty();
    let symbols = text.split_whitespace().skip(1).any(option)
        || text.contains(" | ")
        || text.contains(" && ")
        || text.contains(" > ");
    // "cat notes/plan.txt" is a command; "cat pictures" is not.
    let names_file =
        second.is_some_and(|w| w.contains('/') || has_extension(w) || is_an_address(w));
    match first {
        // Also a word people start sentences with.
        "free" | "snap" | "node" | "echo" | "cat" | "talkos" | "python" | "ping" => {
            symbols
                || names_file
                || (second.is_none() && first != "talkos" && first != "cat" && first != "snap")
        }
        "find" | "make" | "sort" | "head" | "tail" | "kill" | "test" | "time" => symbols,
        // "ls the bin": nobody calls a file "the" and leaves it at that.
        _ if PROGRAMS.contains(&first) => {
            const SAID: &[&str] = &["the", "my", "our", "these", "those"];
            symbols
                || first == "grep"
                || !second.is_some_and(|w| SAID.contains(&w))
                || text
                    .split_whitespace()
                    .any(|w| w.contains('/') || has_extension(w))
        }
        // Any other program that is here, with what only a command has. One
        // that is an everyday word too, like "open", needs an option.
        _ => {
            let small = first.starts_with(|c: char| c.is_ascii_lowercase());
            let written = symbols || names_file && !slips::any_everyday_word(first);
            small && written && !text.trim_end().ends_with(['?', '!']) && here.contains(first)
        }
    }
}

/// Whether the word is an address on a network: "127.0.0.1", "example.org",
/// "localhost:8080", "sam@garden".
fn is_an_address(word: &str) -> bool {
    // What stands before an "@" is the name of a person, and what follows a ":"
    // a number.
    let host = word.rsplit('@').next().unwrap_or(word);
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let parts: Vec<&str> = name.split('.').collect();
    let whole = parts.iter().all(|part| {
        !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    let number = !port.is_empty() && port.chars().all(|c| c.is_ascii_digit());
    whole
        && port.chars().all(|c| c.is_ascii_digit())
        && (parts.len() > 1 || number || name == "localhost" || word.contains('@'))
}

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// Stands for all of them, where a folder has a name.
pub(super) const EVERY_FOLDER: &str = "*";

/// Whether someone asks what is running: "what's running", "which programs are
/// running in the background", "show me everything that runs on this computer",
/// and nothing more than that.
fn what_runs(said: &Said) -> bool {
    const AROUND: &[&str] = &[
        "what",
        "what's",
        "whats",
        "which",
        "is",
        "are",
        "all",
        "the",
        "my",
        "me",
        "on",
        "in",
        "right",
        "now",
        "currently",
        "here",
        "this",
        "that",
        "that's",
        "everything",
        "programs",
        "program",
        "apps",
        "app",
        "applications",
        "processes",
        "process",
        "things",
        "stuff",
        "tasks",
        "background",
        "behind",
        "computer",
        "pc",
        "laptop",
        "machine",
        "system",
        "of",
        "a",
        "list",
        "show",
        "see",
        "give",
        "else",
        "do",
        "i",
        "have",
        "at",
        "moment",
    ];
    let runs = |w: &str| ["running", "runs", "run"].contains(&w);
    said.has_any(&["running", "runs"])
        && said.has_any(&[
            "what",
            "what's",
            "whats",
            "which",
            "list",
            "show",
            "see",
            "everything",
        ])
        && said
            .low
            .iter()
            .all(|w| runs(w) || AROUND.contains(&w.as_str()))
}

/// What was said, word by word: as typed, and in lower case for matching.
///
/// Both lists are always equally long, and the same place in them is the same
/// word.
#[derive(Debug, Clone, PartialEq)]
struct Said {
    raw: Vec<String>,
    low: Vec<String>,
}

/// Folders that everyone has, by the names that people use.
const PLACES: &[&str] = &[
    "home",
    "documents",
    "downloads",
    "desktop",
    "pictures",
    "photos",
    "music",
    "videos",
    "movies",
    "trash",
    "public",
    "templates",
];

impl Said {
    /// Splits a text into words and takes the signs around them away. "Whats"
    /// becomes "what's", so the rules need only one form.
    fn new(text: &str) -> Self {
        let mut said = Said {
            raw: Vec::new(),
            low: Vec::new(),
        };
        for word in text.replace(['’', '‘'], "'").split_whitespace() {
            let word = word
                .trim_start_matches(['"', '\'', '(', '“'])
                .trim_end_matches(['"', '\'', ')', '”', '?', '!', ',', ';', ':']);
            // A final full stop ends a sentence; one inside a name belongs.
            let word = word
                .strip_suffix('.')
                .filter(|w| !w.is_empty())
                .unwrap_or(word);
            if !word.is_empty() {
                said.raw.push(word.to_string());
                let low = word.to_lowercase();
                said.low.push(match low.as_str() {
                    "whats" => "what's".into(),
                    "hows" => "how's".into(),
                    "whos" => "who's".into(),
                    "wheres" => "where's".into(),
                    "whens" => "when's".into(),
                    _ => low,
                });
            }
        }
        said
    }

    /// Whether no word is left.
    fn is_empty(&self) -> bool {
        self.low.is_empty()
    }

    /// Returns the words as they were typed, with one space between them.
    fn text(&self) -> String {
        self.raw.join(" ")
    }

    /// Returns the words from place `from` up to, but not with, place `to`.
    fn slice(&self, from: usize, to: usize) -> Said {
        Said {
            raw: self.raw[from..to].to_vec(),
            low: self.low[from..to].to_vec(),
        }
    }

    /// Whether this word is in it.
    fn has(&self, word: &str) -> bool {
        self.low.iter().any(|w| w == word)
    }

    /// Whether at least one of these words is in it.
    fn has_any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.has(w))
    }

    /// Returns where a phrase stands: the place of its first word, and the one
    /// after its last. `None` if it is not there.
    fn position(&self, phrase: &str) -> Option<(usize, usize)> {
        let words: Vec<&str> = phrase.split_whitespace().collect();
        // `checked_sub` gives None when the phrase is longer than the sentence.
        (0..=self.low.len().checked_sub(words.len())?)
            .find(|&i| {
                self.low[i..i + words.len()]
                    .iter()
                    .zip(&words)
                    .all(|(a, b)| a == b)
            })
            .map(|i| (i, i + words.len()))
    }

    /// Whether these words stand in it in this order, with nothing between
    /// them.
    fn has_phrase(&self, phrase: &str) -> bool {
        self.position(phrase).is_some()
    }

    /// Whether it begins with this phrase.
    fn starts(&self, phrase: &str) -> bool {
        self.position(phrase).is_some_and(|(at, _)| at == 0)
    }

    /// Whether it begins with one of these phrases.
    fn starts_any(&self, phrases: &[&str]) -> bool {
        phrases.iter().any(|p| self.starts(p))
    }

    /// Whether this is the last word.
    fn ends(&self, word: &str) -> bool {
        self.low.last().is_some_and(|w| w == word)
    }

    /// Whether the whole of it is one of these phrases, word for word.
    fn is_any(&self, phrases: &[&str]) -> bool {
        let text = self.low.join(" ");
        phrases.contains(&text.as_str())
    }

    /// Returns the rest after the longest of `phrases` that starts the sentence.
    /// `None` if none of them does. The rest can be empty.
    fn after_any(&self, phrases: &[&str]) -> Option<Said> {
        phrases
            .iter()
            .filter_map(|p| self.position(p).filter(|(at, _)| *at == 0))
            .map(|(_, end)| end)
            .max()
            .map(|end| self.slice(end, self.low.len()))
    }

    /// Returns what follows the last of these words, or None.
    fn after_last_any(&self, words: &[&str]) -> Option<Said> {
        self.split_at_last_any(words).map(|(_, after)| after)
    }

    /// Splits around the first of `phrases` that is in it, and returns what stands
    /// before and after. `None` unless there is something on both sides.
    fn split_at_any(&self, phrases: &[&str]) -> Option<(Said, Said)> {
        phrases
            .iter()
            .filter_map(|p| self.position(p))
            .filter(|(from, to)| *from > 0 && *to < self.low.len())
            .min()
            .map(|(from, to)| (self.slice(0, from), self.slice(to, self.low.len())))
    }

    /// The same with the last of these single words.
    fn split_at_last_any(&self, words: &[&str]) -> Option<(Said, Said)> {
        let at = self.low.iter().rposition(|w| words.contains(&w.as_str()))?;
        (at > 0 && at + 1 < self.low.len())
            .then(|| (self.slice(0, at), self.slice(at + 1, self.low.len())))
    }

    /// Whether nothing is left besides `words` and small talk. Also true when there
    /// is no word at all.
    fn only(&self, words: &[&str]) -> bool {
        const FILLER: &[&str] = &[
            "the", "my", "this", "now", "right", "please", "down", "again", "whole",
        ];
        self.low
            .iter()
            .all(|w| words.contains(&w.as_str()) || FILLER.contains(&w.as_str()))
    }

    /// Returns it without a "the", "my" or the like in front.
    fn without_article(&self) -> Said {
        match self.low.first().map(String::as_str) {
            Some("the" | "my" | "a" | "an" | "that" | "this" | "our") => {
                self.slice(1, self.low.len())
            }
            _ => self.clone(),
        }
    }

    /// Returns it without greetings, "could you", "please" and the like at both
    /// ends. The last word that is left always stays.
    fn without_politeness(&self) -> Said {
        const BEFORE: &[&str] = &[
            "hey",
            "hi",
            "ok",
            "okay",
            "yo",
            "so",
            "well",
            "um",
            "uh",
            "alright",
            "please",
            "just",
            "talkos",
            "paco",
            "computer",
            "can you",
            "could you",
            "would you",
            "will you",
            "can u",
            "can we",
            "can i",
            "could i",
            "i want you to",
            "i need you to",
            "i want to",
            "i would like to",
            "i'd like to",
            "i would like you to",
            "i'd like you to",
            "i wanna",
            "i need to",
            "let's",
            "lets",
            "go ahead and",
            "help me",
            "help me to",
            "would you mind",
            "now",
            "then",
            "quickly",
            "actually",
            "maybe",
            "i want",
            "i'd like",
            "try to",
        ];
        const AFTER: &[&str] = &[
            "please",
            "thanks",
            "thank you",
            "for me",
            "now",
            "right now",
            "real quick",
            "ok",
            "okay",
            "paco",
            "bro",
            "man",
            "dude",
            "a bit",
            "a little",
            "a little bit",
            "somewhere",
            "on my computer",
            "on this computer",
            "thx",
            "pls",
            "lol",
            "again",
        ];
        let mut said = self.clone();
        // Again and again until nothing goes any more, because they come in
        // rows: "hey paco, could you please".
        loop {
            let before = said.low.len();
            if let Some(rest) = said.after_any(BEFORE).filter(|rest| !rest.is_empty()) {
                // "computer" and "talkos" are names only when talking to them.
                said = rest;
            }
            for ending in AFTER {
                let n = ending.split_whitespace().count();
                let len = said.low.len();
                if len > n && said.low[len - n..].join(" ") == *ending {
                    said = said.slice(0, len - n);
                }
            }
            if said.low.len() == before {
                return said;
            }
        }
    }

    /// Whether it is a question and not an order, such as "how do I shut down" or
    /// "why did it restart".
    fn asks_for_an_explanation(&self) -> bool {
        self.starts_any(&[
            "how do",
            "how can",
            "how to",
            "how does",
            "how did",
            "why",
            "what does",
            "what is",
            "what's",
            "what happens",
            "explain",
            "tell me about",
            "should i",
            "is it",
            "when",
            "did",
            "does",
            "if",
            "who",
            "is",
            "was",
        ])
    }

    /// Returns true for on and false for off. `None` if neither is said. When
    /// both are, off counts.
    fn on_or_off(&self) -> Option<bool> {
        let off = self.has_any(&[
            "off",
            "disable",
            "kill",
            "stop",
            "disconnect",
            "deactivate",
            "without",
        ]);
        let on = self.has_any(&[
            "on", "enable", "activate", "use", "connect", "start", "back",
        ]) || self.starts_any(&["switch to", "go to", "go"]);
        match (on, off) {
            (_, true) => Some(false),
            (true, false) => Some(true),
            _ => None,
        }
    }

    /// Returns how far to turn something: to a level from 0 to 100, up or down.
    /// `None` if nothing about that is said.
    fn direction(&self) -> Option<Level> {
        let number = self
            .low
            .iter()
            .find_map(|w| w.trim_end_matches('%').parse::<u32>().ok());
        if let Some(number) = number.filter(|n| *n <= 100) {
            return Some(Level::Set(number as u8));
        }
        if self.has_any(&["max", "maximum", "full"]) || self.has_phrase("all the way up") {
            return Some(Level::Set(100));
        }
        if self.has("half") || self.has("halfway") {
            return Some(Level::Set(50));
        }
        if self.has_any(&["min", "minimum", "lowest"]) || self.has_phrase("all the way down") {
            return Some(Level::Set(0));
        }
        if self.has_any(&["up", "increase", "raise", "higher"]) {
            return Some(Level::Up);
        }
        if self.has_any(&["down", "decrease", "lower", "reduce", "less"]) {
            return Some(Level::Down);
        }
        // "Down more" is further down.
        if self.has("more") {
            return Some(Level::Up);
        }
        None
    }

    /// Returns the name of a window without the words around it: "the Firefox
    /// window" is "Firefox".
    fn window_name(&self) -> String {
        let name = self.without_article();
        let small = ["window", "windows", "app", "program"];
        let end = name.low.len();
        let keep = match name.low.last() {
            Some(last) if end > 1 && small.contains(&last.as_str()) => end - 1,
            _ => end,
        };
        name.slice(0, keep).text()
    }

    /// Returns which windows are meant: all, all but one, the one in use, or
    /// one by its name.
    fn which_window(&self) -> Which {
        const ALL: &[&str] = &[
            "everything",
            "all",
            "all windows",
            "all the windows",
            "all my windows",
            "all apps",
            "all my apps",
            "all of them",
            "every window",
        ];
        if let Some((all, but)) = self.split_at_any(&["except for", "except", "but"]) {
            if all.is_any(ALL) {
                return Which::AllBut(but.window_name());
            }
        }
        if self.is_any(ALL) {
            return Which::All;
        }
        let this = [
            "",
            "it",
            "this",
            "that",
            "window",
            "the window",
            "this window",
            "that window",
        ];
        if self.is_empty() || self.is_any(&this) {
            return Which::This;
        }
        // "window 12" is how a list of windows is answered.
        if self.low.len() == 2 && self.low[0] == "window" {
            return Which::Named(self.low.join(" "));
        }
        Which::Named(self.window_name())
    }

    /// Returns a length of time in days, from "a month", "2 weeks" or "90 days". A
    /// month counts as 30 days. `None` if it is no such thing.
    fn days(&self) -> Option<u64> {
        let [count, unit, ..] = self.low.as_slice() else {
            return None;
        };
        let count: u64 = match count.as_str() {
            "a" | "an" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "six" => 6,
            number => number.parse().ok()?,
        };
        let days = match unit.trim_end_matches('s') {
            "day" => 1,
            "week" => 7,
            "month" => 30,
            "year" => 365,
            _ => return None,
        };
        count.checked_mul(days)
    }

    /// Returns how far back a time such as "last week" goes, counted from now.
    /// It is chosen a bit long, so nothing is missed.
    fn time_span(&self) -> Option<Duration> {
        const DAY: u64 = 86_400;
        let days = [
            ("today", 1),
            ("this morning", 1),
            ("yesterday", 2),
            ("this week", 7),
            ("last week", 14),
            ("this month", 31),
            ("last month", 62),
            ("this year", 366),
            ("last year", 731),
            ("recent", 14),
            ("recently", 14),
            ("latest", 14),
            ("newest", 14),
        ];
        days.iter()
            .find(|(words, _)| self.has_phrase(words))
            .map(|(_, days)| Duration::from_secs(days * DAY))
    }

    /// Returns the kind of file that the first fitting word names, or None.
    fn kind(&self) -> Option<Kind> {
        self.low.iter().find_map(|w| kind_of(w))
    }

    /// Whether it is about files: a kind of file, the word itself, or a name
    /// with an ending.
    fn names_files(&self) -> bool {
        self.kind().is_some()
            || self.has_any(&["file", "files", "download", "downloads"])
            || self.low.iter().any(|w| has_extension(w))
    }

    /// Whether it names one of the usual folders or a path.
    fn names_a_place(&self) -> bool {
        self.has_any(PLACES)
            || self
                .low
                .iter()
                .any(|w| w.starts_with("~/") || w.starts_with('/'))
    }

    /// Returns the folder someone means: "my documents folder" is "documents".
    /// `None` if no word is left.
    fn folder_name(&self) -> Option<String> {
        let said = self.without_article();
        let end = match said.low.last().map(String::as_str) {
            Some("folder" | "directory" | "folders") if said.low.len() > 1 => said.low.len() - 1,
            _ => said.low.len(),
        };
        let name = said.slice(0, end).text();
        (!name.is_empty()).then_some(name)
    }

    /// Returns the file or folder someone means, and keeps "all .log files"
    /// recognisable. `None` if no word is left.
    fn file_name(&self) -> Option<String> {
        let said = self.without_article();
        let end = match said.low.last().map(String::as_str) {
            Some("folder" | "directory" | "file") if said.low.len() > 1 => said.low.len() - 1,
            _ => said.low.len(),
        };
        let name = said.slice(0, end).text();
        (!name.is_empty()).then_some(name)
    }

    /// Turns the words into a search for files: the words of the name, the
    /// kind, the age and the folder. `largest_first` puts the biggest on top.
    fn file_request(&self, largest_first: bool) -> FileRequest {
        /// Words that say nothing about the name of a file.
        const SKIP: &[&str] = &[
            "the",
            "my",
            "a",
            "an",
            "any",
            "all",
            "some",
            "that",
            "this",
            "those",
            "these",
            "of",
            "from",
            "in",
            "on",
            "i",
            "me",
            "file",
            "files",
            "called",
            "named",
            "with",
            "for",
            "made",
            "took",
            "saved",
            "downloaded",
            "edited",
            "changed",
            "opened",
            "worked",
            "created",
            "was",
            "is",
            "are",
            "it",
            "biggest",
            "largest",
            "big",
            "folder",
            "directory",
            "today",
            "yesterday",
            "week",
            "month",
            "year",
            "morning",
            "last",
            "recent",
            "recently",
            "latest",
            "newest",
            "to",
            "and",
            "have",
            "inside",
            "about",
            "computer",
            "our",
            "we",
            "at",
        ];
        // "In" only starts a folder when a place follows. "The year in
        // pictures" may be a name.
        let (what, folder) = match self.split_at_last_any(&["in", "from", "inside"]) {
            Some((what, place)) if place.names_a_place() || place.has("folder") => {
                (what, place.folder_name())
            }
            _ => (self.clone(), None),
        };
        let kind = what.kind();
        let words = what
            .low
            .iter()
            .zip(&what.raw)
            .filter(|(low, _)| {
                !SKIP.contains(&low.as_str()) && (kind.is_none() || kind_of(low).is_none())
            })
            .map(|(_, raw)| raw.clone())
            .collect();
        let only_folders = kind.is_none() && self.has("folder") && folder.is_none();
        FileRequest {
            words,
            kind: if only_folders {
                Some(Kind::Folder)
            } else {
                kind
            },
            within: self.time_span(),
            folder,
            largest_first,
        }
    }
}

/// Reads "all my old videos": every file of a kind, and whether only old ones.
/// `None` when it could be the name of one file, as in "holiday videos".
pub(super) fn all_of_a_kind(what: &str) -> Option<(Kind, bool)> {
    let said = Said::new(what);
    let (kinds, rest): (Vec<_>, Vec<_>) = said.low.iter().partition(|w| kind_of(w).is_some());
    let [kind] = kinds.as_slice() else {
        return None;
    };
    // One of them has a name; many of them have an "s".
    let many = kind.ends_with('s') || kind.as_str() == "music";
    let small = [
        "all", "my", "the", "of", "every", "old", "older", "any", "file", "files", "those",
    ];
    (many && !rest.is_empty() && rest.iter().all(|w| small.contains(&w.as_str()))).then(|| {
        (
            kind_of(kind).unwrap_or(Kind::Document),
            said.has_any(&["old", "older"]),
        )
    })
}

/// Returns the kind of file that one word in small letters names, or None.
pub(super) fn kind_of(word: &str) -> Option<Kind> {
    Some(match word {
        "picture" | "pictures" | "photo" | "photos" | "image" | "images" | "pics"
        | "screenshots" | "screenshot" | "pic" => Kind::Picture,
        "video" | "videos" | "movie" | "movies" | "clips" | "clip" | "film" | "films" => {
            Kind::Video
        }
        "song" | "songs" | "music" | "recording" | "recordings" | "mp3" | "mp3s" => Kind::Audio,
        "document" | "documents" | "docs" | "doc" => Kind::Document,
        "spreadsheet" | "spreadsheets" => Kind::Spreadsheet,
        "presentation" | "presentations" | "slides" => Kind::Presentation,
        "pdf" | "pdfs" => Kind::Pdf,
        "zip" | "zips" | "archive" | "archives" => Kind::Archive,
        "folders" => Kind::Folder,
        _ => return None,
    })
}

/// Whether the word looks like the name of a file: a point, and one to five
/// letters or figures behind it with at least one letter.
pub(super) fn has_extension(word: &str) -> bool {
    word.rsplit_once('.').is_some_and(|(stem, ext)| {
        (stem.is_empty() || stem.chars().any(char::is_alphanumeric))
            && (1..=5).contains(&ext.len())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
            && ext.chars().any(|c| c.is_ascii_alphabetic())
    })
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Short for `understand`.
    fn u(text: &str) -> Option<Intent> {
        understand(text)
    }

    /// Checks that this text opens `target`.
    fn opens(text: &str, target: &str) {
        assert_eq!(u(text), Some(Intent::Open(target.into())), "{text}");
    }

    /// Checks that this text does `action` to the computer.
    fn system(text: &str, action: SystemAction) {
        assert_eq!(u(text), Some(Intent::System(action)), "{text}");
    }

    /// Checks that this text means `action`, such as shutting down.
    fn powers(text: &str, action: PowerAction) {
        assert_eq!(u(text), Some(Intent::Power(action)), "{text}");
    }

    /// A "never ... without asking" does not give a permission, and a plain
    /// "you can" does.
    #[test]
    fn never_without_asking_is_no_permission() {
        let read = |text: &str| understand(text);
        for text in [
            "never delete anything without asking",
            "don't delete files without asking me",
            "you may not change files without asking",
            "never do what can't be undone without asking",
            "stop deleting things without asking",
        ] {
            assert!(
                !matches!(read(text), Some(Intent::Approve(_, true))),
                "{text}"
            );
        }
        for text in [
            "you can delete files without asking",
            "always approve changes",
        ] {
            assert!(
                matches!(read(text), Some(Intent::Approve(_, true))),
                "{text}"
            );
        }
    }

    /// Apps, folders, pages and files are opened by what they are called, also
    /// in a polite sentence.
    #[test]
    fn opening_things() {
        opens("open firefox", "firefox");
        opens("Can you open up Firefox please?", "Firefox");
        opens("hey talkos, launch the calculator", "calculator");
        opens("i want to browse the internet", "browser");
        opens("take me to my downloads", "downloads");
        opens("open github.com", "github.com");
        opens("pull up spotify", "spotify");
        opens("I want to check my email", "email");
        opens("run blender for me", "blender");
        opens(
            "open the Budget 2026 spreadsheet",
            "Budget 2026 spreadsheet",
        );
    }

    /// Sound and brightness go up, down or to a level.
    #[test]
    fn volume_and_brightness() {
        use SystemAction::*;
        system("turn it up louder", Volume(Level::Up));
        system("volume up", Volume(Level::Up));
        system("turn the volume down a bit", Volume(Level::Down));
        system("volume down more", Volume(Level::Down));
        system("set the volume to 30%", Volume(Level::Set(30)));
        system("volume 45", Volume(Level::Set(45)));
        system("put the sound at half", Volume(Level::Set(50)));
        system("mute", Mute(true));
        system("unmute the sound", Mute(false));
        system("make the screen brighter", Brightness(Level::Up));
        system("dim the screen", Brightness(Level::Down));
        system("brightness 70", Brightness(Level::Set(70)));
    }

    /// Switches and the music that plays are understood in several forms.
    #[test]
    fn switches_and_media() {
        use SystemAction::*;
        system("turn off the wifi", Wifi(false));
        system("turn bluetooth on", Bluetooth(true));
        system("dark mode", DarkMode(true));
        system("switch to light mode", DarkMode(false));
        system("turn off dark mode", DarkMode(false));
        system("do not disturb", DoNotDisturb(true));
        system("turn off notifications", DoNotDisturb(true));
        system("take a screenshot", Screenshot);
        system("pause the music", Playing(false));
        system("resume the music", Playing(true));
        system("turn the music back on", Playing(true));
        system("music off", Playing(false));
        system("skip this song", NextTrack);
    }

    /// Clear orders are followed. Questions, a no and other things to turn off
    /// never switch the computer off.
    #[test]
    fn power_needs_a_clear_order() {
        powers("shut down", PowerAction::ShutDown);
        powers("shutdown the computer", PowerAction::ShutDown);
        powers("turn off my laptop", PowerAction::ShutDown);
        powers("turn the computer off", PowerAction::ShutDown);
        powers("reboot", PowerAction::Restart);
        powers("please restart my pc now", PowerAction::Restart);
        powers("restart into the bios", PowerAction::RestartToFirmware);
        powers("lock my screen", PowerAction::Lock);
        powers("go to sleep", PowerAction::Sleep);
        for not_an_order in [
            "how do i shut down the computer",
            "don't shut down",
            "why did my computer restart yesterday",
            "what happens if i restart",
            "i can't sleep",
            "turn off",
            "turn off the lights",
            "restart nginx",
        ] {
            assert!(
                !matches!(u(not_an_order), Some(Intent::Power(_))),
                "{not_an_order}"
            );
        }
        assert_eq!(u("restart talkos"), Some(Intent::RestartTalkos));
    }

    /// A search keeps the words of the name and knows the kind, the time and
    /// the folder.
    #[test]
    fn finding_files() {
        let find = |text: &str| match u(text) {
            Some(Intent::FindFiles(request)) => request,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(find("find my resume").words, ["resume"]);
        assert_eq!(
            find("where did I put the tax return pdf").words,
            ["tax", "return"]
        );
        assert_eq!(
            find("where did I put the tax return pdf").kind,
            Some(Kind::Pdf)
        );
        assert_eq!(find("where is my budget").words, ["budget"]);
        let photos = find("show me photos from last week");
        assert_eq!(photos.kind, Some(Kind::Picture));
        assert!(photos.words.is_empty() && photos.within.is_some());
        let in_folder = find("find invoice files in my documents folder");
        assert_eq!(in_folder.folder.as_deref(), Some("documents"));
        assert_eq!(in_folder.words, ["invoice"]);
        assert!(find("what are my biggest files").largest_first);
        assert_eq!(find("find notes.txt").words, ["notes.txt"]);
        assert_eq!(
            u("find documents about the Lisbon trip"),
            Some(Intent::SearchInFiles("Lisbon trip".into()))
        );
    }

    /// Questions and small talk are no requests. "Go to hell" is the one that
    /// may be read as something to open.
    #[test]
    fn ordinary_talk_is_left_to_the_model() {
        for text in [
            "where is Lisbon",
            "find a good recipe for bread",
            "tell me a story about a fox",
            "what is the capital of france",
            "how are you doing today",
            "i need to get better at rust",
            "why is the sky blue",
            "write a poem about winter",
            "show me how to tie a tie",
            "start with the basics of physics",
            "who won the world cup in 1998",
            "make me laugh",
            "what do you think about open source",
            "go to hell",
            "i love music",
            "what is love",
            "remove the word very from this sentence",
            "",
        ] {
            let got = u(text);
            let harmless =
                got.is_none() || matches!(got, Some(Intent::Open(_)) if text == "go to hell");
            assert!(harmless, "{text}: {got:?}");
        }
    }

    /// Questions about old chats, about failures and about Paco's own code are
    /// told apart, and a new version is no change to his code.
    #[test]
    fn remembers_and_explains() {
        assert_eq!(
            u("what did we decide about the hotkey?"),
            Some(Intent::SearchChats("the hotkey".into()))
        );
        assert_eq!(
            u("what were we talking about"),
            Some(Intent::SearchChats(String::new()))
        );
        for text in [
            "what went wrong?",
            "why did my last command fail",
            "why didn't that work",
        ] {
            assert_eq!(u(text), Some(Intent::ExplainFailure), "{text}");
        }
        assert_eq!(u("fix it"), Some(Intent::FixFailure));
        assert!(matches!(
            u("check your logs for errors"),
            Some(Intent::InspectSelf(_))
        ));
        assert!(matches!(
            u("how does your code handle volume"),
            Some(Intent::InspectSelf(_))
        ));
        assert!(matches!(
            u("fix yourself, the greeting is wrong"),
            Some(Intent::ImproveSelf(_))
        ));
        assert!(matches!(
            u("change your code so the hello is shorter"),
            Some(Intent::ImproveSelf(_))
        ));
        for text in [
            "update talkos to the newest version in the share folder",
            "update talkos",
            "make talkos bigger",
            "add talkos to the dock",
            "fix talkos by installing the latest version",
        ] {
            assert!(!matches!(u(text), Some(Intent::ImproveSelf(_))), "{text}");
        }
        assert_eq!(u("undo your last change"), Some(Intent::UndoSelfChange));
    }

    /// Names, notes and favorite apps are learned, and sentences that only
    /// sound like it are not.
    #[test]
    fn learns_what_it_is_told() {
        let learns = |text: &str, lesson: Lesson| {
            assert_eq!(u(text), Some(Intent::Learn(lesson)), "{text}");
        };
        learns("call me Sam", Lesson::CallMe("Sam".into()));
        learns("keep your answers short please", Lesson::Brief(true));
        let means = |word: &str, app: &str| Lesson::Means {
            word: word.into(),
            app: app.into(),
        };
        learns("use Firefox as my browser", means("browser", "Firefox"));
        learns("when I say tunes open Spotify", means("tunes", "Spotify"));
        learns(
            "remember that my desk is number 12",
            Lesson::Note("my desk is number 12".into()),
        );
        assert_eq!(u("what do you know about me?"), Some(Intent::WhatYouKnow));
        assert_eq!(u("forget my name"), Some(Intent::Forget("name".into())));
        let whole = Some(Intent::Forget("kettle now".into()));
        assert_eq!(u("forget \"kettle now\""), whole);
        assert_eq!(
            u("forget everything you know about me"),
            Some(Intent::Forget(String::new()))
        );
        for text in [
            "call me when it's done",
            "remember when we went to Rome",
            "forget it",
        ] {
            assert!(
                !matches!(u(text), Some(Intent::Learn(_) | Intent::Forget(_))),
                "{text}"
            );
        }
    }

    /// A number, "that" and a file are explained here. A subject from the world
    /// is not.
    #[test]
    fn explaining_is_about_something_at_hand() {
        assert_eq!(u("explain 2"), Some(Intent::Explain(What::Result(2))));
        assert_eq!(u("explain that"), Some(Intent::Explain(What::Last)));
        assert_eq!(
            u("explain the file run.sh"),
            Some(Intent::Explain(What::File("run.sh".into())))
        );
        assert_eq!(
            u("what does backup.py do?"),
            Some(Intent::Explain(What::File("backup.py".into())))
        );
        assert_eq!(u("explain gravity"), None);
        assert_eq!(u("tell me about rust"), None);
    }

    /// Wishes about the size of everything are found, and those about text or
    /// brightness are left alone.
    #[test]
    fn a_bigger_screen() {
        for (text, zoom) in [
            ("i want the screen bigger", Some(Zoom::More)),
            ("make my screen smaller", Some(Zoom::Less)),
            ("set the display to 125 percent", Some(Zoom::Percent(125))),
            ("scale my screen to 150%", Some(Zoom::Percent(150))),
            ("everything on the screen is too small", Some(Zoom::Suits)),
            ("it's all too tiny now", Some(Zoom::Suits)),
            ("its all to tiny now", Some(Zoom::Suits)),
            ("everything got so small", Some(Zoom::Suits)),
            ("make everything the right size", Some(Zoom::Suits)),
            ("is it all right", None),
            ("everything is way too big", Some(Zoom::Less)),
            ("make everything a bit bigger", Some(Zoom::More)),
            ("is it all too much", None),
            ("delete all small files", None),
            ("it's too small", None),
            ("make the text on the screen bigger", None),
            ("make the screen brighter", None),
        ] {
            let found = match understand(text) {
                Some(Intent::Scale(zoom)) => Some(zoom),
                _ => None,
            };
            assert_eq!(found, zoom, "{text}");
        }
    }

    /// Windows are found by name, "it" and "everything", and a file is no
    /// window.
    #[test]
    fn windows_by_name() {
        let order = |action, which| Some(Intent::Windows(Order::Do(action, which)));
        let named = |name: &str| Which::Named(name.to_string());
        for (text, wanted) in [
            ("minimize firefox", order(Move::Minimize, named("firefox"))),
            ("minimize everything", order(Move::Minimize, Which::All)),
            (
                "close the calculator",
                order(Move::Close, named("calculator")),
            ),
            ("please close this window", order(Move::Close, Which::This)),
            ("close window 12", order(Move::Close, named("window 12"))),
            (
                "close everything but Firefox",
                order(Move::Close, Which::AllBut("Firefox".into())),
            ),
            ("maximize it", order(Move::Maximize, Which::This)),
            ("make it full screen", order(Move::Maximize, Which::This)),
            (
                "put the browser on the left",
                order(Move::Left, named("browser")),
            ),
            (
                "force quit the text editor",
                order(Move::Force, named("text editor")),
            ),
            (
                "put files and firefox side by side",
                Some(Intent::Windows(Order::SideBySide(
                    "files".into(),
                    "firefox".into(),
                ))),
            ),
        ] {
            assert_eq!(understand(text), wanted, "{text}");
        }
        assert!(!matches!(
            understand("move notes.txt to documents"),
            Some(Intent::Windows(_))
        ));
    }

    /// Each question about this computer gets its own kind of answer.
    #[test]
    fn facts_from_the_system() {
        for (text, fact) in [
            ("what time is it?", Fact::Time),
            ("am I in admin mode?", Fact::Situation),
            ("what shell am i using", Fact::Situation),
            ("what day is it", Fact::Date),
            ("how much battery do i have", Fact::Battery),
            ("how much disk space do i have left", Fact::DiskSpace),
            ("why is my computer so slow", Fact::Busy),
            ("is anything wrong with my system", Fact::Health),
            ("how's my computer doing?", Fact::Health),
            ("what's using all my memory", Fact::Hungry),
            ("what's running?", Fact::Running),
            (
                "which programs are running in the background",
                Fact::Running,
            ),
            (
                "show me everything that runs on this computer",
                Fact::Running,
            ),
            ("how much ram do i have", Fact::Memory),
            ("what's my ip address", Fact::Network),
            (
                "what's taking up space in my downloads folder",
                Fact::FolderSize("downloads".into()),
            ),
        ] {
            assert_eq!(u(text), Some(Intent::Fact(fact)), "{text}");
        }
    }

    /// Sums and averages are read. Dates, lone numbers and words with a sign in
    /// them are no sums.
    #[test]
    fn arithmetic_only_when_it_is() {
        assert_eq!(
            u("what's 15% of 80"),
            Some(Intent::Calculate("15*0.01* 80".into()))
        );
        assert_eq!(u("12 times 7"), Some(Intent::Calculate("12*7".into())));
        for (text, sum) in [
            ("what is the average of 3, 8 and 22", "(3+8+22)/3"),
            ("average 5,7,9", "(5+7+9)/3"),
            ("what's the mean of 1,500 and 2,000.5", "(1500+2000.5)/2"),
            ("what is -4 and 10 on average", "((-4)+10)/2"),
        ] {
            assert_eq!(u(text), Some(Intent::Calculate(sum.into())), "{text}");
        }
        for text in ["what is the average", "average price of 2 homes", "mean"] {
            assert!(!matches!(u(text), Some(Intent::Calculate(_))), "{text}");
        }
        assert!(matches!(u("(2+3)*4"), Some(Intent::Calculate(_))));
        assert!(matches!(
            u("square root of 144"),
            Some(Intent::Calculate(_))
        ));
        for text in ["2", "2026-12-25", "and/or", "well-known", "24/7 support"] {
            assert!(!matches!(u(text), Some(Intent::Calculate(_))), "{text}");
        }
    }

    /// Deleting and copying are also understood without the words "delete" and
    /// "copy".
    #[test]
    fn files_are_thrown_away_and_doubled_in_other_words() {
        let trash = |what: &str, folder: Option<&str>, days| {
            Some(Intent::Files(FileChange::Trash {
                what: what.into(),
                folder: folder.map(str::to_string),
                older_than_days: days,
            }))
        };
        for (text, wanted) in [
            (
                "put everything from downloads thats older than a week in the trash",
                trash("everything", Some("downloads"), Some(7)),
            ),
            (
                "throw notes.txt in the trash",
                trash("notes.txt", None, None),
            ),
        ] {
            assert_eq!(u(text), wanted, "{text}");
        }
        let double = |from: &str, name: Option<&str>| {
            Some(Intent::Files(FileChange::Duplicate {
                from: from.into(),
                name: name.map(str::to_string),
            }))
        };
        for (text, wanted) in [
            (
                "make a copy of the lake pictures called lake backup",
                double("lake pictures", Some("lake backup")),
            ),
            ("duplicate notes.txt", double("notes.txt", None)),
        ] {
            assert_eq!(u(text), wanted, "{text}");
        }
        assert_eq!(u("put it in the trash"), None);
        assert!(!matches!(u("copy that"), Some(Intent::Files(_))));
    }

    /// Copying, deleting, making and listing are read with their places, names
    /// and ages.
    #[test]
    fn changing_files() {
        assert_eq!(
            u("copy my project folder to /media/backup except target"),
            Some(Intent::Files(FileChange::Copy {
                from: "project".into(),
                to: "/media/backup".into(),
                except: Some("target".into()),
            }))
        );
        assert_eq!(
            u("delete all .log files in downloads"),
            Some(Intent::Files(FileChange::Trash {
                what: "all .log files".into(),
                folder: Some("downloads".into()),
                older_than_days: None,
            }))
        );
        assert_eq!(
            u("delete my videos in downloads older than 2 months"),
            Some(Intent::Files(FileChange::Trash {
                what: "videos".into(),
                folder: Some("downloads".into()),
                older_than_days: Some(60),
            }))
        );
        assert_eq!(
            all_of_a_kind("all my old videos"),
            Some((Kind::Video, true))
        );
        assert_eq!(all_of_a_kind("holiday videos"), None);
        assert_eq!(all_of_a_kind("my video"), None);
        assert_eq!(u("build me a folder"), None);
        for said in [
            "make a folder for me at home called Money",
            "make a folder in my home folder called Money",
            "make a new folder at home named Money",
        ] {
            assert_eq!(
                u(said),
                Some(Intent::Files(FileChange::MakeFolder {
                    name: "Money".into(),
                    folder: Some("home".into()),
                })),
                "{said}"
            );
        }
        assert_eq!(
            u("make a folder for me called Money"),
            Some(Intent::Files(FileChange::MakeFolder {
                name: "Money".into(),
                folder: None,
            }))
        );
        assert_eq!(
            u("make a new folder called Taxes 2026 in documents"),
            Some(Intent::Files(FileChange::MakeFolder {
                name: "Taxes 2026".into(),
                folder: Some("documents".into()),
            }))
        );
        assert_eq!(
            u("what's in my downloads folder?"),
            Some(Intent::Files(FileChange::List("downloads".into())))
        );
    }

    /// Real commands are run as they are, and sentences with a dash or a money
    /// sign are not taken for one.
    #[test]
    fn commands_can_still_be_typed() {
        assert!(!matches!(u("cat pictures"), Some(Intent::Command(_))));
        for text in [
            "ls -la",
            "cat Documents/plan.txt",
            "git status",
            "./run.sh",
            "sudo apt update",
            "ps aux | grep fire",
        ] {
            assert_eq!(u(text), Some(Intent::Command(text.into())), "{text}");
        }
        // Copied from somewhere, with a program first that is on no list.
        for text in [
            "mountpoint -q /mnt/x || { sudo mkdir -p /mnt/x; }; cp -v /mnt/x/a.* /tmp/a.deb && \
             sudo apt install /tmp/a.deb && pkill thing",
            "mountpoint -q /mnt",
            "sort -u names.txt | head -5",
            "test -e x && echo yes",
            "read -p \"Go on? \" answer; echo \"it heard $answer\"",
            "for f in *; do echo $f; done",
            "echo $HOME",
        ] {
            assert_eq!(u(text), Some(Intent::Command(text.into())), "{text}");
        }
        for text in [
            "find my files and sort them",
            "test my microphone",
            "make a folder - and call it x",
            "sort my downloads; then open them",
            "cut the volume in half",
            "time to go -- see you",
            "who is on -call this week?",
            "read \"dune\" to me",
            "set aside $5 for lunch",
            "read the file and explain what $HOME means",
        ] {
            assert!(!matches!(u(text), Some(Intent::Command(_))), "{text}");
        }
        assert_eq!(u("$ uptime"), Some(Intent::Command("uptime".into())));
        assert_eq!(u("!make test"), Some(Intent::Command("make test".into())));
    }

    /// A known job becomes a command, and a command inside a question is
    /// described.
    #[test]
    fn help_with_the_command_line() {
        assert!(
            matches!(u("can you install vlc please"), Some(Intent::Recipe { command, .. }) if command == "sudo apt-get install -y vlc")
        );
        for text in [
            "what does tar -xzf photos.tgz do?",
            "what does this command do: tar -xzf photos.tgz",
            "explain the command tar -xzf photos.tgz",
        ] {
            assert_eq!(
                u(text),
                Some(Intent::DescribeCommand("tar -xzf photos.tgz".into())),
                "{text}"
            );
        }
        assert_eq!(u("what does love mean"), None);
    }

    /// Two orders joined by "and" are both done, and an "and" in a name does
    /// not split it.
    #[test]
    fn several_requests_in_one_sentence() {
        assert_eq!(
            u("open firefox and turn the volume up"),
            Some(Intent::Several(vec![
                Intent::Open("firefox".into()),
                Intent::System(SystemAction::Volume(Level::Up)),
            ]))
        );
        assert!(matches!(
            u("find pictures of cats and dogs"),
            Some(Intent::FindFiles(_))
        ));
    }

    /// Small typing mistakes are repaired, but names keep the spelling that was
    /// typed.
    #[test]
    fn slips_of_the_finger_are_forgiven() {
        powers("shutdwon the computre", PowerAction::ShutDown);
        system("turn the voluem up", SystemAction::Volume(Level::Up));
        assert_eq!(u("waht went worng"), Some(Intent::ExplainFailure));
        assert!(matches!(u("fidn my resume"), Some(Intent::FindFiles(_))));
        opens("oepn firefox", "firefox");
        // Names keep the spelling that was typed.
        opens("luanch Obsidain", "Obsidain");
    }

    /// Where Paco thinks, his voice, the microphone and the folders that he
    /// reads are set by words.
    #[test]
    fn modes_and_folders() {
        assert_eq!(u("use the cloud"), Some(Intent::SetMode(AiMode::Cloud)));
        assert_eq!(u("go local"), Some(Intent::SetMode(AiMode::Local)));
        assert_eq!(u("be quiet"), Some(Intent::Speak(false)));
        assert_eq!(u("talk to me"), Some(Intent::Speak(true)));
        assert_eq!(
            u("turn off the microphone please"),
            Some(Intent::Listen(false))
        );
        assert_eq!(
            u("what have you sent to the cloud"),
            Some(Intent::WhatWasSent)
        );
        assert_eq!(
            u("read my documents folder"),
            Some(Intent::ReadFolder("documents".into()))
        );
        assert_eq!(
            u("stop reading my documents"),
            Some(Intent::ForgetFolder("documents".into()))
        );
    }

    /// A new chat is asked for in many ways, and other orders about chats are
    /// left alone.
    #[test]
    fn a_new_chat_in_many_words() {
        for text in [
            "new chat",
            "could i ask you to begin a fresh chat?",
            "let's start a clean conversation",
            "open another chat please",
            "i want a new thread",
        ] {
            assert_eq!(understand(text), Some(Intent::NewChat), "{text}");
        }
        for text in [
            "delete the new chat",
            "rename this chat to fresh",
            "a different chat about cars",
            "show my other chats",
        ] {
            assert_ne!(understand(text), Some(Intent::NewChat), "{text}");
        }
    }

    /// What a model picks has to be a known request with a usable value.
    /// Commands are not on the list.
    #[test]
    fn a_model_can_only_pick_from_the_list() {
        assert_eq!(
            Intent::from_model("volume", "40%"),
            Some(Intent::System(SystemAction::Volume(Level::Set(40))))
        );
        assert_eq!(Intent::from_model("power", "explode"), None);
        assert_eq!(Intent::from_model("command", "rm -rf /"), None);
        assert_eq!(Intent::from_model("format_disk", "/dev/sda"), None);
        assert_eq!(Intent::from_model("open", " "), None);
        assert_eq!(Intent::from_model("chat", "hello"), None);
    }
}

// END OF FILE
