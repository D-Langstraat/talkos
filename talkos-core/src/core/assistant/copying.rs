//! "Copy that", and which end of the window is the new one.
//!
//! What to copy is worked out here. The window puts it on the clipboard,
//! because only a window can.

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// The last answer.
    Answer,
    /// Only the command in it.
    Command,
    /// All of this chat.
    Chat,
}

fn plain(text: &str) -> String {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !["please", "paco", "hey", "just"].contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = plain(text);
    let what = [
        "copy ",
        "put ",
        "can you copy ",
        "could you copy ",
        "let me copy ",
        "i want to copy ",
    ]
    .iter()
    .find_map(|start| low.strip_prefix(start))
    .or_else(|| (low == "copy").then_some("that"))?;
    let to_clipboard = [
        " to the clipboard",
        " to my clipboard",
        " to clipboard",
        " on the clipboard",
        " on my clipboard",
    ];
    let short = to_clipboard.iter().find_map(|end| what.strip_suffix(end));
    if low.starts_with("put ") && short.is_none() {
        return None;
    }
    match short.unwrap_or(what) {
        "that" | "this" | "it" | "the answer" | "your answer" | "the last answer"
        | "your last answer" | "last answer" | "that answer" | "this answer" | "the reply"
        | "the last reply" | "what you said" | "what you just said" | "the text" | "that text"
        | "the output" | "the result" | "the last message" => Some(Wish::Answer),
        "the command" | "that command" | "this command" | "the last command" => Some(Wish::Command),
        "this chat"
        | "the chat"
        | "the whole chat"
        | "our chat"
        | "this conversation"
        | "the conversation"
        | "our conversation"
        | "the whole conversation"
        | "everything"
        | "all of it"
        | "all of this"
        | "everything we said" => Some(Wish::Chat),
        _ => None,
    }
}

/// "Put the newest at the bottom": whether the newest goes to the top.
pub(super) fn newest_on_top(text: &str) -> Option<bool> {
    let low = plain(text);
    let words: Vec<&str> = low.split(' ').collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 16 || has(&["file", "files", "folder", "download", "downloads", "photo"]) {
        return None;
    }
    let top = has(&["top", "up", "above", "first"]);
    let bottom = has(&["bottom", "down", "below", "last", "underneath"]);
    let of_the_chat = has(&[
        "message",
        "messages",
        "answer",
        "answers",
        "chat",
        "chats",
        "conversation",
        "input",
        "reply",
        "replies",
        "history",
        "prompt",
    ]);
    let newest = has(&["newest", "new", "latest", "recent"]);
    let oldest = has(&["oldest", "old", "older"]);
    // "Put the line I type in at the bottom."
    let input = low.contains("input") || low.contains("where i type") || low.contains("prompt");
    let moves = has(&[
        "put", "show", "keep", "start", "want", "move", "order", "sort", "have", "with", "at",
        "make", "turn", "flip", "reverse",
    ]);
    if has(&["flip", "reverse"]) && of_the_chat && has(&["order", "chat", "conversation"]) {
        return None;
    }
    let fits = moves && ((newest || oldest) && (of_the_chat || words.len() <= 7) || input);
    if !fits || top == bottom {
        return None;
    }
    // The oldest at the top is the newest at the bottom.
    Some(top != (oldest && !newest))
}

/// The commands in what an answer shows, without the sign in front of them.
pub(super) fn commands_in(details: &str) -> Option<String> {
    let lines: Vec<&str> = details
        .lines()
        .filter_map(|line| line.strip_prefix("$ "))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

impl Assistant {
    pub(super) fn copy(&mut self, wish: Wish) -> Reply {
        let last = self.last_answer.as_ref();
        let (text, says) = match wish {
            Wish::Answer => (
                last.map(|(text, details)| match details {
                    Some(details) => format!("{text}\n\n{details}"),
                    None => text.clone(),
                }),
                t!("copying.copied"),
            ),
            Wish::Command => (
                last.and_then(|(_, details)| {
                    let details = details.as_deref()?;
                    Some(commands_in(details).unwrap_or_else(|| details.to_string()))
                }),
                t!("copying.copied_only_the_command"),
            ),
            Wish::Chat => {
                let name = self.learned.name().unwrap_or("Me").to_string();
                let all: Vec<String> = self
                    .this_chat()
                    .into_iter()
                    .map(|said| match said.asked.is_empty() {
                        true => t!("copying.paco", answer = said.answer),
                        false => t!(
                            "copying.paco_2",
                            name = name,
                            asked = said.asked,
                            answer = said.answer
                        ),
                    })
                    .collect();
                (
                    (!all.is_empty()).then(|| all.join("\n\n")),
                    t!("copying.copied_all_of_this_chat"),
                )
            }
        };
        match text {
            Some(text) => Reply {
                copy: Some(text),
                ..Reply::say(says).for_anyone()
            },
            None => Reply::sorry(t!("copying.theres_nothing_to_copy_yet")),
        }
    }

    pub(super) fn put_newest(&mut self, on_top: bool) -> Reply {
        self.settings.window.newest_at_bottom = !on_top;
        if let Err(e) = self.settings.save() {
            return Reply::sorry(t!("copying.i_couldnt_keep_that", e = e));
        }
        let (says, label, other) = match on_top {
            true => (
                t!("copying.the_newest_is_at_the_top"),
                t!("copying.newest_at_the_bottom"),
                "put the newest messages at the bottom",
            ),
            false => (
                t!("copying.the_newest_is_at_the_bottom"),
                t!("copying.newest_at_the_top"),
                "put the newest messages at the top",
            ),
        };
        Reply::say(says).choice(label, other).for_anyone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copying_is_asked_for_in_many_ways() {
        for (text, wish) in [
            ("copy that", Some(Wish::Answer)),
            ("Copy the last answer, please.", Some(Wish::Answer)),
            ("copy what you said to the clipboard", Some(Wish::Answer)),
            ("copy that command", Some(Wish::Command)),
            ("copy this chat", Some(Wish::Chat)),
            ("put that on the clipboard", Some(Wish::Answer)),
            // A file.
            ("copy that file to documents", None),
            ("copy notes.txt to my desktop", None),
            ("put that away", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
    }

    #[test]
    fn the_new_end_can_be_either() {
        for (text, top) in [
            ("put the newest at the bottom", Some(false)),
            ("show new messages at the bottom", Some(false)),
            ("I want the latest answers at the top", Some(true)),
            ("newest at the top", Some(true)),
            ("put the oldest messages at the top", Some(false)),
            ("move the input to the bottom", Some(false)),
            ("put the newest file at the top", None),
            ("what's new", None),
            ("put the dock at the bottom", None),
        ] {
            assert_eq!(newest_on_top(text), top, "{text}");
        }
    }

    #[test]
    fn only_the_command_without_its_sign() {
        assert_eq!(
            commands_in("$ ls -la\ntotal 4\n$ df -h").as_deref(),
            Some("ls -la\ndf -h")
        );
        assert_eq!(commands_in("total 4"), None);
    }
}
