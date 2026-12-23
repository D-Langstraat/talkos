//! "How long do you keep my chats?", "who can see them?", "how do I get a
//! copy?": every question about what TalkOS keeps, each with its own answer.
//!
//! They all share their words, so looking for the subject finds one paragraph
//! for every one of them, and that is no answer. Here the question word
//! decides, and the answer comes first. Names of files and models belong in
//! "how does it work", which the canon explains.

use crate::core::canon::live::fill_in;
use crate::core::settings::{AiMode, Settings};

/// What it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Chats,
    /// What Paco knows about someone.
    Facts,
    Logs,
    All,
}

/// What someone wants to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wants {
    HowLong,
    Where,
    Who,
    Leaves,
    Delete,
    Copy,
    WhatElse,
    Why,
}

fn understand(text: &str) -> Option<(What, Wants)> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("talk os", "talkos");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));

    let to_him = has(&["you", "your", "talkos", "paco"]);
    let chats = has(&[
        "chat",
        "chats",
        "conversation",
        "conversations",
        "messages",
        "talks",
    ]) || said(&[
        "what i type",
        "what i say",
        "what i said",
        "what we said",
        "what i write",
    ]);
    let facts = said(&[
        "about me",
        "what i told you",
        "what i've told you",
        "what i tell you",
    ]) || (to_him && has(&["memory", "memories", "facts"]));
    let logs = has(&["log", "logs"]) && to_him;
    let all = has(&["data", "info", "information"]) && has(&["my", "our", "your", "you", "the"])
        || said(&["everything you", "what you store", "what you keep", "what you save"])
        // "How long do you keep things?", "where do you store it?"
        || (to_him && has(&["it", "this", "that", "them", "things", "stuff", "everything"]));
    // Someone else's chat, or a file about one.
    if has(&[
        "file",
        "files",
        "folder",
        "folders",
        "document",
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
        "voice",
    ]) {
        return None;
    }

    let keeps = has(&[
        "keep",
        "keeps",
        "kept",
        "store",
        "stores",
        "stored",
        "save",
        "saved",
        "saves",
        "remember",
        "remembered",
        "hold",
        "last",
        "stay",
        "stays",
        "live",
        "lives",
        "record",
        "recorded",
    ]);
    let deletes = has(&[
        "delete", "deleted", "remove", "removed", "erase", "erased", "clear", "wipe", "forget",
    ]) || said(&["get rid of"]);

    let wants = if (said(&["how long", "until when", "till when", "how many days"]) && keeps)
        || (keeps && has(&["forever", "permanently"]))
        || (deletes
            && (has(&["automatically", "expire", "ever", "itself", "themselves"])
                || low.starts_with("when "))
            && !has(&["i"]))
        || (has(&["expire", "expires"]) && (chats || facts || all))
    {
        Wants::HowLong
    } else if words[0] == "why" && keeps {
        Wants::Why
    } else if (has(&["besides", "except"])
        || said(&["other than", "apart from", "aside from", "what else"]))
        && keeps
    {
        Wants::WhatElse
    } else if (words[0] == "who"
        || said(&[
            "anyone",
            "anybody",
            "someone else",
            "somebody else",
            "other people",
            "others",
        ]))
        && has(&[
            "see", "sees", "read", "reads", "access", "look", "get", "gets", "open",
        ])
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
        "uploaded",
        "upload my",
        "go online",
        "sent out",
    ]) && !has(&["turn", "how", "voice", "what"])
    {
        Wants::Leaves
    } else if (words[0] == "where" || said(&["which folder", "what folder"]))
        && (keeps || has(&["are", "is", "find", "go"]))
    {
        Wants::Where
    } else if deletes
        && !said(&["how long", "how many", "how much"])
        && (low.starts_with("how ") || said(&["what happens", "way to"]))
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
    } else {
        return None;
    };

    let what = if facts {
        What::Facts
    } else if chats {
        What::Chats
    } else if logs {
        What::Logs
    } else if all || wants == Wants::WhatElse && to_him {
        What::All
    } else {
        return None;
    };
    // "Where is it" and "how do I delete it" may be about anything.
    let by_name = chats || facts || logs || has(&["data", "info", "information"]);
    let clear = by_name || (to_him && keeps);
    clear.then_some((what, wants))
}

/// The answer, or `None` when it is about something else.
pub fn answer(text: &str, settings: &Settings) -> Option<String> {
    let (what, wants) = understand(text)?;
    let local = settings.ai.mode == AiMode::Local && !settings.voice.cloud;
    let says = match (wants, what) {
        (Wants::HowLong, What::Chats) => {
            "Until you delete them. They stay on this computer, and nothing is removed on its \
             own. \"Delete this chat\" removes one, and \"delete all my chats\" removes them all."
        }
        (Wants::HowLong, What::Facts) => {
            "Until you tell me to forget it. When something changes, the new fact counts and \
             the old one stays as history. \"What do you know about me\" shows it all."
        }
        (Wants::HowLong, What::Logs | What::All) => {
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
        (Wants::Delete, What::Facts) => {
            "Say \"forget\" and the thing, like \"forget my birthday\". \"What do you know about \
             me\" shows what there is."
        }
        (Wants::Delete, What::Logs | What::All) => {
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
    };
    Some(fill_in(says, settings))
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
            assert_eq!(understand(text), Some(want), "{text}");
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
            assert_eq!(understand(text), None, "{text}");
        }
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
