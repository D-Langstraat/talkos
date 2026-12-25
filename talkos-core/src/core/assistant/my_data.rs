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
use crate::core::lang;
use crate::core::settings::{AiMode, Settings};
use crate::t;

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
    whole.chain(short).flat_map(|(ask, what, wants)| {
        let others = lang::other_ways(&ask).iter().cloned();
        let all = std::iter::once(ask).chain(others);
        all.map(move |ask| (ask, what, wants))
    })
}

/// "Can my boss read our chats?" asks about someone else, not about Paco.
pub(super) fn is_about_others(text: &str) -> bool {
    let (_, words) = words_of(text);
    let someone = [
        "my", "the", "other", "others", "another", "anyone", "anybody", "someone", "somebody",
        "people", "every", "everyone", "he", "she", "they", "his", "her",
    ];
    let starts = [
        "can", "could", "does", "do", "will", "would", "is", "are", "if", "may",
    ];
    !words.iter().any(|w| HIM.contains(&w.as_str()))
        && words
            .windows(2)
            .any(|two| starts.contains(&two[0].as_str()) && someone.contains(&two[1].as_str()))
}

/// Whether it asks what TalkOS sees, keeps or passes on, in words that
/// `understand` can't place.
pub(super) fn asks_about_keeping(text: &str) -> bool {
    let (low, words) = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let hands_on = has(&[
        "send", "sends", "share", "shares", "sell", "sells", "upload", "uploads", "collect", "leak",
    ]);
    // "Did you save my file?" is about one thing that was to be done.
    let one_thing = has(&["did", "have"])
        && has(&[
            "file", "document", "picture", "photo", "note", "letter", "page", "work", "changes",
        ]);
    has(HIM)
        && !one_thing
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
        ])
        || is_about_others(text))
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

/// The answer to a question that `understand` read.
pub(super) fn answer((what, wants): (What, Wants), now: &Now) -> String {
    let settings = now.settings;
    let local = settings.ai.mode == AiMode::Local && !settings.voice.cloud;
    if let Some(answer) = of_its_own(what, wants, now) {
        return fill_in(&answer, settings);
    }
    let says = match (wants, what) {
        (Wants::HowLong, What::Chats) => {
            t!("my_data.until_you_delete_them_they_stay")
        }
        (Wants::HowLong, What::Facts | What::Ways) => {
            t!("my_data.until_you_tell_me_to_forget")
        }
        (Wants::HowLong, _) => {
            t!("my_data.until_you_delete_it_nothing_is")
        }
        (Wants::Where, _) => {
            t!("my_data.on_this_computer_in_one_folder")
        }
        (Wants::Who, _) if local => {
            t!("my_data.only_you_it_stays_on_this")
        }
        (Wants::Who, _) => {
            "You, and a service in the cloud for the parts you let it have. {leaves} \
             {cloud_voice} Other accounts on this computer can't open my folder, unless they \
             are an administrator."
        }
        (Wants::Leaves, _) if local => "No. {leaves}",
        (Wants::Leaves, _) => "Some of it can. {leaves} {cloud_voice}",
        (Wants::Delete, What::Chats) => {
            t!("my_data.say_delete_this_chat_or_press")
        }
        (Wants::Delete, What::Facts | What::Ways) => {
            t!("my_data.say_forget_and_the_thing_like")
        }
        (Wants::Delete, _) => {
            t!("my_data.say_nuke_everything_it_deletes_every")
        }
        (Wants::Copy, _) => {
            t!("my_data.yes_by_copying_one_folder_local")
        }
        (Wants::WhatElse, _) => {
            t!("my_data.what_youve_told_me_about_yourself")
        }
        (Wants::Why, _) => {
            t!("my_data.so_we_can_go_on_where")
        }
        // Those have answers of their own.
        (Wants::HowMany | Wants::Sees, _) => {
            t!("my_data.what_do_you_store_shows_what")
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
        false => t!("my_data.thats_only_what_runs_through_me"),
    };
    let on = |on: bool| {
        if on {
            t!("my_data.yes_because_you_turned_it_on")
        } else {
            t!("my_data.no_thats_off")
        }
    };
    Some(match (what, wants) {
        (What::Commands, Wants::HowMany) => t!(
            "my_data.and_my_list_has_right_now",
            imit = if keep == crate::core::settings::Keep::NoLimit {
                t!("my_data.no_limit")
            } else {
                ""
            },
            keep = keep,
            commands = t!("counted.commands", count = now.commands),
            elsewhere = elsewhere
        ),
        (What::Commands, Wants::HowLong) => match keep {
            crate::core::settings::Keep::Newest(n) => t!(
                "my_data.until_newer_ones_push_them_out",
                count = n,
                elsewhere = elsewhere
            ),
            crate::core::settings::Keep::NoLimit => t!(
                "my_data.until_you_delete_them_delete_my",
                elsewhere = elsewhere
            ),
        },
        (What::Commands, Wants::Sees) => match now.sees_the_terminal {
            true => t!("my_data.yes_because_you_said_so_i", keep = keep),
            false => t!("my_data.no_i_only_know_the_commands").into(),
        },
        (What::Commands, Wants::Delete) => t!("my_data.say_delete_my_command_history_and").into(),
        (What::Commands, Wants::Why) => t!("my_data.so_that_when_something_goes_wrong").into(),
        (What::Chats, Wants::HowMany) => t!(
            "my_data.all_of_them_so_far_nothing",
            chats = t!("counted.chats", count = now.chats)
        ),
        (What::Chats, Wants::Sees) => t!("my_data.yes_every_one_that_isnt_private").into(),
        (What::Facts | What::Ways, Wants::HowMany) => t!(
            "my_data.i_know_about_you_and_of",
            facts = t!("counted.things", count = now.facts),
            ways = t!("counted.ways", count = now.ways),
            most = MOST_WAYS
        ),
        (What::Facts | What::Ways, Wants::Sees) => t!("my_data.yes_what_you_tell_me_about").into(),
        (What::Changes, Wants::HowMany) => t!(
            "my_data.the_last_changes_i_made_for",
            most = CHANGES,
            changes = t!("counted.changes", count = now.changes)
        ),
        (What::Changes, Wants::HowLong) => {
            t!("my_data.until_newer_ones_push_them_out_2", count = CHANGES)
        }
        (What::Changes, Wants::Sees) => t!("my_data.only_what_i_changed_for_you").into(),
        (What::Files, Wants::Sees | Wants::HowMany) => {
            "I can find any file by its name. {folders} \"Read my documents folder\" allows one."
                .into()
        }
        (What::Files, Wants::HowLong | Wants::Delete) => {
            "What I read there stays until you take the folder back: \"stop reading my documents\" \
             deletes all I have from it. Your files themselves stay as they are. {folders}"
                .into()
        }
        (What::Screen, Wants::Sees) => t!(
            "my_data.when_you_ask_about_it_i",
            look = on(now.settings.screen.look)
        ),
        (What::Screen, Wants::Who | Wants::Leaves) => {
            "Nobody through me. I take no pictures of it and keep nothing of it. {leaves}".into()
        }
        (What::Screen, _) => t!("my_data.i_keep_nothing_of_your_screen").into(),
        (What::Sound, Wants::Sees) => format!(
            "{}. {}",
            on(now.settings.voice.listen),
            match now.settings.voice.listen {
                true => t!("my_data.microphone_off_ends_it"),
                false => t!("my_data.i_hear_nothing"),
            }
        ),
        (What::Sound, _) => {
            "I keep no sound. While the microphone is on, what you say turns into words on this \
             computer and the sound is gone. The words are in our chat, like anything you type. \
             The microphone is {mic} now."
                .into()
        }
        (What::Passwords, _) => t!("my_data.i_keep_no_password_and_nobody").into(),
        (What::Media, Wants::Sees | Wants::HowMany) => t!("my_data.i_keep_a_list_of_where").into(),
        (What::Plans, Wants::HowMany) => t!(
            "my_data.you_have_whats_planned_shows_them",
            plans = t!("counted.plans", count = now.plans)
        ),
        (What::Plans, Wants::HowLong) => t!("my_data.until_theyre_done_or_until_you").into(),
        (What::Plans, Wants::Sees) => t!("my_data.yes_the_ones_you_gave_me").into(),
        (What::Plans, Wants::Delete) => t!("my_data.say_cancel_all_my_reminders_or").into(),
        (What::All | What::Logs, Wants::HowMany) => t!(
            "my_data.about_you_and_the_last_changes",
            chats = match now.chats {
                1 => t!("my_data.one_chat").to_string(),
                n => t!("my_data.all_chats", count = n),
            },
            facts = t!("counted.things", count = now.facts),
            commands = keep,
            changes = CHANGES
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

    #[test]
    fn someone_else_is_not_him() {
        for others in [
            "can my boss read our chats",
            "could anyone see what i typed?",
            "does the landlord get my letters",
            "can other people on this pc open my chats",
        ] {
            assert!(is_about_others(others), "{others}");
        }
        for him in [
            "can you read my chats",
            "does the assistant see my screen",
            "can u read em?",
            "can it read it?",
            "do you let my boss read this",
        ] {
            assert!(!is_about_others(him), "{him}");
        }
    }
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
