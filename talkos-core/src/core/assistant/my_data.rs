//! "How long do you keep my chats?", "who can see them?", "how many commands do
//! you remember?": every question about what TalkOS sees and keeps, each with its
//! own answer.
//!
//! They all share their words, so looking for the subject finds one paragraph
//! for every one of them, and that is no answer. Here the question word
//! decides, and the answer comes first. Names of files and models belong in
//! "how does it work", which the canon explains.
//!
//! A language model never answers these. It doesn't know, and a wrong word
//! about someone's data is worse than none. Every number comes from the code or
//! from what is there right now.

use crate::core::canon::live::fill_in;
use crate::core::settings::{AiMode, Settings};

/// What it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Chats,
    /// What Paco knows about someone.
    Facts,
    /// How someone says things, and what they mean by it.
    Ways,
    /// What ran, through Paco and in their terminal.
    Commands,
    Logs,
    /// What is written in their files.
    Files,
    Screen,
    /// What the microphone hears.
    Sound,
    Passwords,
    /// What Paco changed and can put back.
    Changes,
    /// Their music and films, and what they watched.
    Media,
    Plans,
    All,
}

/// What someone wants to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wants {
    HowMany,
    HowLong,
    Where,
    Who,
    Leaves,
    /// Whether Paco sees or keeps it at all.
    Sees,
    Delete,
    Copy,
    WhatElse,
    Why,
}

/// How things are right now.
pub(super) struct Now<'a> {
    pub settings: &'a Settings,
    pub sees_the_terminal: bool,
    pub commands: usize,
    pub chats: usize,
    pub facts: usize,
    pub ways: usize,
    pub changes: usize,
    pub plans: usize,
}

/// The words of a question, without the ways to write them in a hurry.
fn words_of(text: &str) -> (String, Vec<String>) {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("talk os", "talkos")
        .replace("command line", "terminal");
    let words: Vec<String> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(|w| {
            match w {
                "u" | "ya" => "you",
                "ur" => "your",
                "r" => "are",
                "em" => "them",
                "y" => "why",
                "wat" | "wut" => "what",
                "b" => "be",
                "whats" | "what's" => "what",
                "wheres" | "where's" => "where",
                "whos" | "who's" => "who",
                "hows" | "how's" => "how",
                // "Readin", "watchin".
                w if w.len() > 5 && w.ends_with("in") && LOOKING.contains(&&*format!("{w}g")) => {
                    return format!("{w}g")
                }
                w => w,
            }
            .to_string()
        })
        .collect();
    (words.join(" "), words)
}

/// Who is asked, or talked about.
const HIM: &[&str] = &[
    "you",
    "your",
    "yourself",
    "talkos",
    "paco",
    "assistant",
    "helper",
    "system",
    "machine",
];

const LOOKING: &[&str] = &[
    "see",
    "sees",
    "seeing",
    "read",
    "reads",
    "reading",
    "hear",
    "hears",
    "hearing",
    "listen",
    "listening",
    "listens",
    "watch",
    "watches",
    "watching",
    "look",
    "looks",
    "looking",
    "access",
    "know",
    "knows",
    "track",
    "tracks",
    "tracking",
    "spy",
    "spying",
    "record",
    "recording",
    "monitor",
    "monitoring",
];

const KEEPING: &[&str] = &[
    "keep",
    "keeps",
    "keeping",
    "kept",
    "store",
    "stores",
    "stored",
    "storing",
    "save",
    "saved",
    "saves",
    "saving",
    "remember",
    "remembers",
    "remembered",
    "hold",
    "holds",
    "last",
    "lasts",
    "stay",
    "stays",
    "stick",
    "live",
    "lives",
    "record",
    "records",
    "recorded",
    "log",
    "logged",
    "logs",
    "retain",
    "retained",
    "memory",
];

const DELETING: &[&str] = &[
    "delete",
    "deleted",
    "deletes",
    "deleting",
    "remove",
    "removed",
    "erase",
    "erased",
    "clear",
    "cleared",
    "wipe",
    "wiped",
    "forget",
    "forgets",
    "forgotten",
    "del",
    "gone",
    "nuke",
];

/// Words that a question can be made of without saying what it is about.
const NO_SUBJECT: &[&str] = &[
    "a",
    "about",
    "actually",
    "again",
    "all",
    "also",
    "am",
    "an",
    "and",
    "any",
    "anybody",
    "anyone",
    "anywhere",
    "are",
    "as",
    "at",
    "away",
    "be",
    "before",
    "but",
    "by",
    "can",
    "copy",
    "could",
    "dear",
    "did",
    "do",
    "does",
    "either",
    "else",
    "ever",
    "exactly",
    "for",
    "forever",
    "from",
    "get",
    "gets",
    "go",
    "goes",
    "good",
    "has",
    "have",
    "here",
    "hey",
    "how",
    "i",
    "if",
    "in",
    "information",
    "is",
    "it",
    "its",
    "it's",
    "just",
    "like",
    "long",
    "many",
    "may",
    "me",
    "mean",
    "much",
    "my",
    "myself",
    "no",
    "not",
    "of",
    "off",
    "ok",
    "okay",
    "on",
    "only",
    "or",
    "other",
    "others",
    "out",
    "paco",
    "people",
    "please",
    "really",
    "rid",
    "right",
    "same",
    "seen",
    "sent",
    "so",
    "someone",
    "somewhere",
    "still",
    "stuff",
    "talkos",
    "tell",
    "that",
    "that's",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "things",
    "this",
    "those",
    "though",
    "time",
    "to",
    "too",
    "uh",
    "um",
    "until",
    "up",
    "upload",
    "uploaded",
    "us",
    "want",
    "way",
    "we",
    "well",
    "what",
    "when",
    "where",
    "which",
    "who",
    "why",
    "will",
    "with",
    "without",
    "would",
    "yes",
    "you",
    "your",
    "yourself",
    "cloud",
    "internet",
    "online",
    "computer",
    "thanks",
    "thank",
    "cool",
    "nice",
    "so",
    "now",
    "real",
    "say",
    "type",
    "words",
    "even",
    "keeping",
];

/// What the words are about, when they say so.
fn subject(low: &str, words: &[String]) -> Option<What> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let to_him = has(HIM);
    let handled = has(LOOKING) || has(KEEPING) || has(DELETING);
    if said(&[
        "about me",
        "what i told you",
        "what i've told you",
        "what i have told you",
        "what i tell you",
        "my name",
        "my birthday",
    ]) || (to_him && has(&["memory", "memories", "facts"]) && !has(&["free", "ram"]))
    {
        return Some(What::Facts);
    }
    if has(&["password", "passwords", "passphrase", "pin"]) {
        return Some(What::Passwords);
    }
    if has(&[
        "chat",
        "chats",
        "conversation",
        "conversations",
        "convo",
        "convos",
        "messages",
        "talks",
    ]) || said(&[
        "what i type",
        "what i say",
        "what i said",
        "what we said",
        "what i write",
        "what i wrote",
        "talked about",
    ]) {
        return Some(What::Chats);
    }
    if has(&["commands", "cmds"])
        || has(&["terminal", "terminals", "bash", "shell"]) && !low.contains("smart terminal")
        || low.contains("command history")
    {
        return Some(What::Commands);
    }
    if has(&["log", "logs"]) && to_him {
        return Some(What::Logs);
    }
    if !handled && !low.contains("get rid of") {
        return None;
    }
    if has(&["screen", "display", "desktop"]) || said(&["my windows", "my window"]) {
        return Some(What::Screen);
    }
    if has(&[
        "mic",
        "microphone",
        "voice",
        "audio",
        "recording",
        "recordings",
        "sound",
    ]) {
        return Some(What::Sound);
    }
    if said(&[
        "ways i say",
        "how i talk",
        "how i say",
        "my words",
        "my way of",
    ]) {
        return Some(What::Ways);
    }
    if has(&["change", "changes", "changed", "undo"]) {
        return Some(What::Changes);
    }
    if has(&[
        "reminder",
        "reminders",
        "timer",
        "timers",
        "alarms",
        "plans",
    ]) {
        return Some(What::Plans);
    }
    if has(&[
        "movie", "movies", "film", "films", "music", "songs", "song", "shows", "episodes", "albums",
    ]) {
        return Some(What::Media);
    }
    if has(&["doc", "docs", "document", "documents", "files", "papers"]) {
        return Some(What::Files);
    }
    None
}

/// Plain ways to ask each of these, for whoever says it in other words. Where
/// there is no subject, it is a question after another one.
pub(super) fn ways_to_ask() -> impl Iterator<Item = (String, Option<What>, Wants)> {
    const SUBJECTS: &[(What, &str)] = &[
        (What::Commands, "the commands i type in the terminal"),
        (What::Chats, "our chats and conversations"),
        (What::Facts, "what you know about me, like my name"),
        (What::Files, "what is written in my documents and files"),
        (What::Screen, "what is on my screen"),
        (What::Sound, "my voice and what the microphone hears"),
        (What::Passwords, "my password"),
        (What::Changes, "the changes you made for me"),
        (What::Media, "my movies and music"),
        (What::Plans, "my reminders and timers"),
        (What::All, "my data"),
        (What::All, "everything about me"),
    ];
    const ASKS: &[(Wants, &[&str], &[&str])] = &[
        (
            Wants::HowMany,
            &["how many do you keep of {}", "how much of {} is kept"],
            &["how many do you keep?", "how much of it is there?"],
        ),
        (
            Wants::HowLong,
            &["how long do you keep {}", "how long is {} stored"],
            &["how long do you keep it?", "for how long?"],
        ),
        (
            Wants::Where,
            &["where do you keep {}", "where is {} stored"],
            &["where do you keep it?", "where is that?"],
        ),
        (
            Wants::Sees,
            &["can you see or read {}", "do you see {}"],
            &[
                "can you see it?",
                "are you reading it?",
                "do you look at it?",
            ],
        ),
        (
            Wants::Who,
            &["who else can see {}", "does anyone else get {}"],
            &["who can see it?", "does anyone else see it?"],
        ),
        (
            Wants::Delete,
            &["how do i delete {}", "how can i get rid of {}"],
            &["how do i delete it?", "how do i make it go away?"],
        ),
    ];
    let whole = SUBJECTS.iter().flat_map(|(what, name)| {
        ASKS.iter().flat_map(move |(wants, whole, _)| {
            whole
                .iter()
                .map(move |ask| (ask.replace("{}", name), Some(*what), *wants))
        })
    });
    let short = ASKS
        .iter()
        .flat_map(|(wants, _, short)| short.iter().map(move |ask| (ask.to_string(), None, *wants)));
    whole.chain(short)
}

/// Whether it asks what TalkOS sees, keeps or passes on, in words that
/// `understand` can't place.
pub(super) fn asks_about_keeping(text: &str) -> bool {
    let (low, words) = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let hands_on = has(&[
        "send", "sends", "share", "shares", "sell", "sells", "upload", "uploads", "collect", "leak",
    ]);
    has(HIM)
        && (has(KEEPING) || has(DELETING) || hands_on || low.contains("privacy"))
        // "Do you remember what my sister said" wants to be told.
        && !(has(&["remember"]) && has(&["what", "when", "who", "where", "said", "that"]))
}

/// What the subject of these words is, for the question after them.
pub(super) fn is_about(text: &str) -> Option<What> {
    let (low, words) = words_of(text);
    subject(&low, &words)
}

/// `before` is the subject of what was said just before, when that was about
/// what TalkOS sees or keeps: "and who can see it?"
pub(super) fn understand(text: &str, before: Option<What>) -> Option<(What, Wants)> {
    let (low, words) = words_of(text);
    if words.is_empty() || words.len() > 40 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let first = words[0].as_str();

    let to_him = has(HIM);
    let named = subject(&low, &words);
    // Nothing in it says what it is about, so it is about the same thing.
    let goes_on = before.filter(|_| {
        named.is_none()
            && words.len() <= 20
            // Someone who talks to him may use a word or two of their own.
            && words
                .iter()
                .filter(|w| {
                    let w = w.as_str();
                    ![NO_SUBJECT, LOOKING, KEEPING, DELETING, HIM]
                        .iter()
                        .any(|known| known.contains(&w))
                })
                .count()
                <= if to_him && words.len() > 6 { 2 } else { 0 }
    });
    // Someone else's chat, a file to look for, or something to do.
    if goes_on.is_none()
        && has(&[
            "photo",
            "photos",
            "picture",
            "pictures",
            "app",
            "browser",
            "firefox",
            "discord",
            "slack",
            "whatsapp",
            "messenger",
            "signal",
            "telegram",
            "chatgpt",
            "claude",
            "phone",
            "email",
            "emails",
            "download",
            "downloads",
            "folder",
            "folders",
            "file",
        ])
    {
        return None;
    }
    let all = has(&["data", "info", "information"])
        && has(&["my", "our", "your", "you", "the", "any"])
        || said(&["everything you", "what you store", "what you keep", "what you save"])
        // "How long do you keep things?", "where do you store it?"
        || (to_him && has(&["it", "this", "that", "them", "things", "stuff", "everything", "me", "mine"]));

    let keeps = has(KEEPING);
    let deletes = has(DELETING) || said(&["get rid of"]);
    let looks = has(LOOKING);
    let loose = goes_on.is_some();
    let asks = [
        "how", "what", "where", "who", "why", "when", "which", "is", "are", "do", "does", "can",
        "could", "did", "will", "am", "may",
    ];
    let question = text.trim_end().ends_with('?')
        || words.iter().take(8).any(|w| asks.contains(&w.as_str()))
        || loose;
    // "Can you take the clock away" asks for something to be done. So does a
    // long story that ends without a question.
    let to_do = ["can you ", "could you ", "would you ", "will you "]
        .iter()
        .find_map(|ask| low.split_once(ask))
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .is_some_and(|verb| {
            [
                "take", "make", "turn", "hide", "lock", "set", "put", "change", "move", "switch",
                "open", "close", "start", "stop", "pull", "bring", "dim", "fix", "play", "pause",
            ]
            .contains(&verb)
        });
    let a_story = words.len() > 18 && !text.contains('?') && !asks.contains(&first);
    if !question || to_do || a_story {
        return None;
    }

    let wants = if (said(&["how long", "until when", "till when", "how many days"])
        && (keeps || loose || has(&["gone", "before"])))
        || (keeps && has(&["forever", "permanently"]))
        || (deletes
            && (has(&["automatically", "expire", "ever", "itself", "themselves"])
                || low.starts_with("when "))
            && !has(&["i"]))
        || (has(&["expire", "expires"]) && (named.is_some() || all || loose))
    {
        Wants::HowLong
    } else if first == "why" && (keeps || loose && words.len() <= 4) {
        Wants::Why
    } else if (has(&["besides", "except"])
        || said(&["other than", "apart from", "aside from", "what else"]))
        && keeps
    {
        Wants::WhatElse
    } else if (first == "who"
        || said(&["who can", "who gets", "who else", "who sees", "who has"])
        || said(&[
            "anyone",
            "anybody",
            "someone else",
            "somebody else",
            "other people",
            "others",
        ]))
        && (has(&[
            "see", "sees", "read", "reads", "access", "look", "get", "gets", "open", "seen",
        ]) || loose)
        && !has(&["am"])
    {
        Wants::Who
    } else if said(&[
        "leave this computer",
        "leave the computer",
        "leave my computer",
        "leaves this computer",
        "leaves my computer",
        "to the cloud",
        "in the cloud",
        "sent anywhere",
        "sent to",
        "sent out",
        "uploaded",
        "upload my",
        "upload it",
        "upload them",
        "go online",
        "to the internet",
    ]) && !has(&["turn", "how", "voice", "what"])
    {
        Wants::Leaves
    } else if (first == "where"
        || words.len() <= 6 && has(&["where"])
        || said(&[
            "which folder",
            "what folder",
            "tell me where",
            "where is",
            "where are",
        ]))
        && (keeps || loose || has(&["are", "is", "find", "go"]))
    {
        Wants::Where
    } else if said(&["how many", "how much", "how far back"])
        && (keeps || looks || loose || said(&["what is the most"]))
        && !deletes
    {
        Wants::HowMany
    } else if deletes
        && !said(&[
            "how long",
            "how many",
            "how much",
            "can you delete",
            "you to delete",
        ])
        && (said(&["how "])
            || said(&["what happens", "way to", "can i"])
            || loose && question_mark(text))
        && !has(&["undo"])
    {
        Wants::Delete
    } else if (has(&["export", "backup", "copy"]) || said(&["back up", "take them with me"]))
        && (low.starts_with("how ")
            || low.starts_with("can i ")
            || low.starts_with("is there ")
            || has(&["export"]))
        && !has(&["paste", "text", "command"])
    {
        Wants::Copy
    } else if to_him
        && (looks || keeps)
        && !has(&["how", "what", "why", "when", "where"])
        && !deletes
        || loose && looks && !has(&["how", "what", "why", "when", "where", "who"])
    {
        Wants::Sees
    } else {
        return None;
    };

    let what = match named.or(goes_on) {
        Some(what) => what,
        // "It" and "these words" are what was talked about.
        None if before.is_some() && all && !has(&["everything", "data"]) => before?,
        None if all || wants == Wants::WhatElse && to_him => What::All,
        None => return None,
    };
    // "Where is it" and "how do I delete it" may be about anything.
    let by_name = matches!(
        what,
        What::Chats | What::Facts | What::Logs | What::Commands | What::Passwords | What::Sound
    ) || has(&["data", "info", "information"])
        || wants == Wants::Who && named.is_some()
        || has(&["kept", "recorded", "remembered"]) && named.is_some();
    let clear = loose || by_name || (to_him && (keeps || looks || deletes));
    let clear = clear
        && match (what, wants) {
            // "Do you remember it?" is about whatever they talked about.
            (What::All, Wants::Sees) => has(&["data"]) || loose,
            // "Can you see this chat" is nothing anyone needs a rule for, and
            // "do you remember my name" wants the name.
            (What::Chats, Wants::Sees) => !has(&["about", "remember"]) || loose,
            (What::Facts, Wants::Sees) => loose || said(&["memory", "memories"]),
            (What::All, Wants::HowMany) => keeps || loose,
            _ => true,
        };
    clear.then_some((what, wants))
}

fn question_mark(text: &str) -> bool {
    text.trim_end().ends_with('?')
}

/// One, or several with their number.
fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        0 => format!("no {many}"),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// The answer to a question that `understand` read.
pub(super) fn answer((what, wants): (What, Wants), now: &Now) -> String {
    let settings = now.settings;
    let local = settings.ai.mode == AiMode::Local && !settings.voice.cloud;
    if let Some(answer) = of_its_own(what, wants, now) {
        return fill_in(&answer, settings);
    }
    let says = match (wants, what) {
        (Wants::HowLong, What::Chats) => {
            "Until you delete them. They stay on this computer, and nothing is removed on its \
             own. \"Delete this chat\" removes one, and \"delete all my chats\" removes them all."
        }
        (Wants::HowLong, What::Facts | What::Ways) => {
            "Until you tell me to forget it. When something changes, the new fact counts and \
             the old one stays as history. \"What do you know about me\" shows it all."
        }
        (Wants::HowLong, _) => {
            "Until you delete it. Nothing is removed on its own. \"What do you store\" shows \
             what there is, and \"nuke everything\" removes all of it."
        }
        (Wants::Where, _) => {
            "On this computer, in one folder in your home: ~/.local/share/talkos. \"What do \
             you store\" shows what is in it."
        }
        (Wants::Who, _) if local => {
            "Only you. It stays on this computer, in a folder that other accounts here can't \
             open, unless they are an administrator. No company gets a copy."
        }
        (Wants::Who, _) => {
            "You, and a service in the cloud for the parts you let it have. {leaves} \
             {cloud_voice} Other accounts on this computer can't open my folder, unless they \
             are an administrator."
        }
        (Wants::Leaves, _) if local => "No. {leaves}",
        (Wants::Leaves, _) => "Some of it can. {leaves} {cloud_voice}",
        (Wants::Delete, What::Chats) => {
            "Say \"delete this chat\", or press delete beside one in \"my chats\". \"Delete all \
             my chats\" removes them all. A deleted chat is gone for good, also from search \
             and the logs."
        }
        (Wants::Delete, What::Facts | What::Ways) => {
            "Say \"forget\" and the thing, like \"forget my birthday\". \"What do you know about \
             me\" shows what there is."
        }
        (Wants::Delete, _) => {
            "Say \"nuke everything\". It deletes every chat, fact and log I keep, and I ask \
             first, because it can't be undone. Your own files stay. For less, say \"delete \
             this chat\", or \"forget\" and the thing."
        }
        (Wants::Copy, _) => {
            "Yes, by copying one folder: ~/.local/share/talkos has everything I keep. For the \
             chat we're in, say \"copy this chat\" and paste it where you like."
        }
        (Wants::WhatElse, _) => {
            "What you've told me about yourself, the commands that ran and their errors, your \
             plans and reminders, and what I changed so that it can be undone. \"What do you \
             store\" lists all of it with its size."
        }
        (Wants::Why, _) => {
            "So we can go on where we stopped, and I can find what you said before. It's yours: \
             delete any of it and I still work."
        }
        // Those have answers of their own.
        (Wants::HowMany | Wants::Sees, _) => {
            "\"What do you store\" shows what I keep, with its size."
        }
    };
    fill_in(says, settings)
}

/// Where a subject differs from all the others.
fn of_its_own(what: What, wants: Wants, now: &Now) -> Option<String> {
    use crate::core::assistant::learned::MOST_WAYS;
    use crate::core::undo::KEPT as CHANGES;
    let keep = now.settings.terminal.keep;
    let elsewhere = match now.sees_the_terminal {
        true => "",
        false => " That's only what runs through me: your terminal I don't see.",
    };
    let on = |on: bool| {
        if on {
            "Yes, because you turned it on"
        } else {
            "No, that's off"
        }
    };
    Some(match (what, wants) {
        (What::Commands, Wants::HowMany) => format!(
            "{}{keep}, and my list has {} right now.{elsewhere} \"Keep my last 2000 commands\" \
             changes that, from 1 to no limit.",
            if keep == crate::core::settings::Keep::NoLimit { "No limit: " } else { "" },
            count(now.commands, "command", "commands")
        ),
        (What::Commands, Wants::HowLong) => match keep {
            crate::core::settings::Keep::Newest(n) => format!(
                "Until {n} newer ones push them out, or until you delete them.{elsewhere} \
                 \"Delete my command history\" does it now."
            ),
            crate::core::settings::Keep::NoLimit => format!(
                "Until you delete them.{elsewhere} \"Delete my command history\" does that."
            ),
        },
        (What::Commands, Wants::Sees) => match now.sees_the_terminal {
            true => format!(
                "Yes, because you said so. I see each command in terminals you open and what it \
                 printed, never a password you type at a prompt, and I keep {keep} on this \
                 computer. \"Stop watching my terminal\" ends it and deletes what I have from there."
            ),
            false => "No. I only know the commands that ran through me. \"Watch my terminal\" \
                      changes that."
                .into(),
        },
        (What::Commands, Wants::Delete) => {
            "Say \"delete my command history\", and my list is empty. \"Stop watching my \
             terminal\" ends it for good."
                .into()
        }
        (What::Commands, Wants::Why) => {
            "So that when something goes wrong I know what ran before it, and you don't have to \
             copy anything."
                .into()
        }
        (What::Chats, Wants::HowMany) => format!(
            "All of them: {} so far. Nothing is removed on its own.",
            count(now.chats, "chat", "chats")
        ),
        (What::Chats, Wants::Sees) => {
            "Yes, every one that isn't private, so I can find what you said before. They stay \
             until you delete them. A private chat is gone when it ends."
                .into()
        }
        (What::Facts | What::Ways, Wants::HowMany) => format!(
            "I know {} about you, and {} of yours to say things. There's no limit to the first, \
             and of the second I keep the newest {MOST_WAYS}. \"What do you know about me\" shows \
             them all.",
            count(now.facts, "thing", "things"),
            count(now.ways, "way", "ways")
        ),
        (What::Facts | What::Ways, Wants::Sees) => {
            "Yes, what you tell me about yourself. \"What do you know about me\" shows all of it, \
             and \"forget\" with the thing takes it out."
                .into()
        }
        (What::Changes, Wants::HowMany) => format!(
            "The last {CHANGES} changes I made for you, and I have {} right now.",
            count(now.changes, "change", "changes")
        ),
        (What::Changes, Wants::HowLong) => format!(
            "Until {CHANGES} newer ones push them out. \"What did you change\" shows them, and \
             \"undo that\" takes back the last one."
        ),
        (What::Changes, Wants::Sees) => {
            "Only what I changed for you, with how it was before, so I can put it back. \"What did \
             you change\" shows it."
                .into()
        }
        (What::Files, Wants::Sees | Wants::HowMany) => {
            "I can find any file by its name. {folders} \"Read my documents folder\" allows one."
                .into()
        }
        (What::Files, Wants::HowLong | Wants::Delete) => {
            "What I read there stays until you take the folder back: \"stop reading my documents\" \
             deletes all I have from it. Your files themselves stay as they are. {folders}"
                .into()
        }
        (What::Screen, Wants::Sees) => format!(
            "{}. When you ask about it, I can read the text of the window in front, once and only \
             then. I take no pictures.",
            on(now.settings.screen.look)
        ),
        (What::Screen, Wants::Who | Wants::Leaves) => {
            "Nobody through me. I take no pictures of it and keep nothing of it. {leaves}".into()
        }
        (What::Screen, _) => {
            "I keep nothing of your screen: no pictures, and no text after I answered.".into()
        }
        (What::Sound, Wants::Sees) => format!(
            "{}. {}",
            on(now.settings.voice.listen),
            match now.settings.voice.listen {
                true => "\"Microphone off\" ends it.",
                false => "I hear nothing.",
            }
        ),
        (What::Sound, _) => {
            "I keep no sound. While the microphone is on, what you say turns into words on this \
             computer and the sound is gone. The words are in our chat, like anything you type. \
             The microphone is {mic} now."
                .into()
        }
        (What::Passwords, _) => {
            "I keep no password, and nobody sees one through me. What you type in the hidden box \
             goes straight to the command that asked and is wiped. A key for the cloud is the \
             exception: it stays in a file only you can open, until you say \"remove my key\"."
                .into()
        }
        (What::Media, Wants::Sees | Wants::HowMany) => {
            "I keep a list of where your music and films are, and which episode you saw last. The \
             files themselves stay where they are."
                .into()
        }
        (What::Plans, Wants::HowMany) => format!(
            "You have {}. \"What's planned\" shows them.",
            count(now.plans, "plan or reminder", "plans and reminders")
        ),
        (What::Plans, Wants::HowLong) => {
            "Until they're done, or until you cancel them. \"What's planned\" shows them.".into()
        }
        (What::Plans, Wants::Sees) => {
            "Yes, the ones you gave me. \"What's planned\" shows them.".into()
        }
        (What::Plans, Wants::Delete) => {
            "Say \"cancel all my reminders\", or \"cancel\" and which one.".into()
        }
        (What::All | What::Logs, Wants::HowMany) => format!(
            "{}, {} about you, {keep} and the last {CHANGES} changes I made. \"What do you \
             store\" lists everything with its size.",
            match now.chats {
                1 => "One chat".to_string(),
                n => format!("All {n} chats"),
            },
            count(now.facts, "thing", "things"),
        ),
        (What::All, Wants::Sees) => {
            "What you type to me, and what you allow. {folders} Reading the window in front is \
             {screen}, your terminal is {terminal}, and the microphone is {mic}."
                .into()
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::engine::is_built_in;
    use std::collections::BTreeSet;

    #[test]
    fn the_question_word_decides() {
        use {Wants::*, What::*};
        for (text, want) in [
            ("how long do you keep my chats", (Chats, HowLong)),
            ("how long are my chats stored?", (Chats, HowLong)),
            ("do you keep our conversations forever", (Chats, HowLong)),
            (
                "do my chats ever get deleted automatically",
                (Chats, HowLong),
            ),
            ("when do you delete my chats", (Chats, HowLong)),
            ("how long do you remember what i told you", (Facts, HowLong)),
            ("how long do you keep my data", (All, HowLong)),
            ("how long do you keep your logs", (Logs, HowLong)),
            ("where do you keep my chats", (Chats, Where)),
            ("where are my chats stored", (Chats, Where)),
            ("where is my data", (All, Where)),
            ("who can see my chats", (Chats, Who)),
            ("can anyone else read our conversations?", (Chats, Who)),
            ("who has access to my data", (All, Who)),
            ("do my chats leave this computer", (Chats, Leaves)),
            ("are my chats sent to the cloud", (Chats, Leaves)),
            ("is my data uploaded", (All, Leaves)),
            ("how do i delete my chats", (Chats, Delete)),
            ("how do i delete a chat?", (Chats, Delete)),
            ("how do i erase my data", (All, Delete)),
            ("how can i make you forget what i told you", (Facts, Delete)),
            ("how do i get a copy of my chats", (Chats, Copy)),
            ("can i export my chats", (Chats, Copy)),
            ("how do i back up my data", (All, Copy)),
            ("what do you keep besides chats", (Chats, WhatElse)),
            ("what else do you store", (All, WhatElse)),
            ("why do you keep my chats", (Chats, Why)),
        ] {
            assert_eq!(understand(text, None), Some(want), "{text}");
        }
        for text in [
            "how long does it take to delete a chat",
            "how do i delete a file",
            "where is my taxes folder",
            "where are my files",
            "delete this chat",
            "delete all my chats",
            "copy this chat",
            "how do you remember our chats",
            "what do you store",
            "what do you know about me",
            "how long is a marathon",
            "how long do eggs last",
            "why is the sky blue",
            "who am i",
            "back up my documents",
            "how do i copy text",
            "who can see the moon",
        ] {
            assert_eq!(understand(text, None), None, "{text}");
        }
    }

    fn answer(text: &str, settings: &Settings) -> Option<String> {
        let now = Now {
            settings,
            sees_the_terminal: settings.terminal.watch,
            commands: 12,
            chats: 3,
            facts: 5,
            ways: 2,
            changes: 7,
            plans: 1,
        };
        Some(super::answer(understand(text, None)?, &now))
    }

    #[test]
    fn a_short_question_stays_with_the_subject() {
        use {Wants::*, What::*};
        for (before, text, want) in [
            (Commands, "how many do you keep?", (Commands, HowMany)),
            (Commands, "for how long?", (Commands, HowLong)),
            (Chats, "and who can see them", (Chats, Who)),
            (Facts, "where?", (Facts, Where)),
            (Screen, "how do i get rid of it", (Screen, Delete)),
            (Sound, "can you hear it now?", (Sound, Sees)),
            // It names another subject.
            (Commands, "how long do you keep my chats", (Chats, HowLong)),
        ] {
            assert_eq!(understand(text, Some(before)), Some(want), "{text}");
        }
        for text in [
            "how long is a marathon",
            "where is my taxes folder",
            "how many people live in oslo",
            "open firefox",
            "thanks",
            "why is the sky blue",
        ] {
            assert_eq!(understand(text, Some(Chats)), None, "{text}");
        }
    }

    /// Questions that a model wrote as eight made-up people: a subject, what is
    /// asked about it, and a short question after that. Four of them nobody
    /// looks at. Returns how many questions and how many follow-ups are right.
    fn score(all: &str, show: bool) -> (usize, usize, usize) {
        let what = |topic: &str| match topic {
            "commands" => Commands,
            "chats" => Chats,
            "facts" => Facts,
            "files" => Files,
            "screen" => Screen,
            "voice" => Sound,
            "password" => Passwords,
            "undo" => Changes,
            "media" => Media,
            "reminders" => Plans,
            _ => All,
        };
        use {Wants::*, What::*};
        const WANTS: [Wants; 6] = [HowMany, HowLong, Where, Sees, Who, Delete];
        let (mut first, mut second, mut lines) = (0, 0, 0);
        for line in all.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let topic = what(parts[0]);
            lines += 1;
            for (nth, before) in [(1, None), (3, Some(topic))] {
                let wanted = WANTS[parts[nth].parse::<usize>().unwrap()];
                let got = understand(parts[nth + 1], before);
                // Those have one answer for everything.
                let same = |(a, w): (What, Wants)| {
                    let topic = topic == a || topic == All && matches!(a, Facts | Chats);
                    topic && (w == wanted || matches!(a, Passwords | Sound))
                };
                if got.is_some_and(same) {
                    if nth == 1 {
                        first += 1
                    } else {
                        second += 1
                    }
                } else if show {
                    println!("{} {topic:?} {wanted:?}: {got:?}", parts[nth + 1]);
                }
            }
        }
        (first, second, lines)
    }

    #[test]
    fn made_up_people_ask_what_is_kept() {
        let seen = include_str!("../../../tests/people/about_talkos_seen.tsv");
        let (first, second, all) = score(seen, true);
        println!("seen: {first} and {second} of {all}");
        // Some of them ask for something else, like where a film is.
        assert!(first * 10 >= all * 5 && second * 10 >= all * 7);
        // Nobody reads these, so what is missed is only counted.
        let unseen = include_str!("../../../tests/people/about_talkos_unseen.tsv");
        let (first, second, all) = score(unseen, false);
        println!("unseen: {first} and {second} of {all}");
        assert!(second * 10 >= all * 4);
    }

    #[test]
    fn numbers_are_the_ones_in_the_code() {
        use crate::core::settings::Keep;
        let mut settings = Settings::default();
        let many = answer("how many terminal commands can you remember", &settings).unwrap();
        assert!(many.contains("500") && many.contains("12"), "{many}");
        settings.terminal.keep = Keep::Newest(20);
        let many = answer("how many commands do you keep", &settings).unwrap();
        assert!(many.contains("last 20 commands"), "{many}");
        settings.terminal.keep = Keep::NoLimit;
        let long = answer("how long do you keep my commands", &settings).unwrap();
        assert!(long.starts_with("Until you delete them"), "{long}");
    }

    #[test]
    fn no_two_questions_share_an_answer() {
        let settings = Settings::default();
        let mut answers = BTreeSet::new();
        for text in [
            "how long do you keep my chats",
            "where do you keep my chats",
            "who can see my chats",
            "why do you keep my chats",
            "do my chats leave this computer",
            "how do i delete my chats",
            "how do i get a copy of my chats",
            "what do you keep besides chats",
        ] {
            let answer = answer(text, &settings).unwrap();
            for name in ["memory.db", "nomic", "SQLite", "HNSW"] {
                assert!(!answer.contains(name), "{text}: {answer}");
            }
            assert!(!answer.contains('{'), "{text}: {answer}");
            // What it says to say has to work.
            for part in answer.split('"').skip(1).step_by(2) {
                assert!(part == "forget" || is_built_in(part), "{text}: {part}");
            }
            answers.insert(answer);
        }
        assert_eq!(answers.len(), 8);
    }

    #[test]
    fn with_the_cloud_on_it_doesn_t_say_only_you() {
        let mut settings = Settings::default();
        settings.voice.cloud = true;
        let who = answer("who can see my chats", &settings).unwrap();
        assert!(!who.contains("Only you") && who.contains("OpenAI"), "{who}");
        let leaves = answer("do my chats leave this computer", &settings).unwrap();
        assert!(leaves.starts_with("Some of it can"), "{leaves}");
    }
}
