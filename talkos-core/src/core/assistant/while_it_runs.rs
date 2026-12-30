// ============================================================================
// File: talkos-core/src/core/assistant/while_it_runs.rs
// Module: While It Runs (questions about the running command)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A question about the command that runs right now: "how far is it?", "did
// the reader get updated?". The answer comes from what it has printed so far,
// and not after it is over.
//
//   - What a program prints is only something to read. It never decides what
//     happens next.
//   - When nothing runs, or the sentence is about something else, there is no
//     answer here, and the sentence goes its usual way.
// ============================================================================

use super::reply::Reply;
use crate::core::exec::packages;
use crate::core::exec::runner::{self, Live};
use crate::t;

/// What someone wants to know about the running command.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asks {
    /// "How far is it?"
    HowFar,
    /// The thing it is about, as they call it.
    About(String),
}

/// Words that name nothing. What is left without them is the thing that a
/// question is about.
const AROUND: &[&str] = &[
    "did",
    "does",
    "do",
    "is",
    "was",
    "has",
    "have",
    "the",
    "a",
    "an",
    "my",
    "get",
    "got",
    "gets",
    "updated",
    "update",
    "updates",
    "upgraded",
    "installed",
    "install",
    "removed",
    "copied",
    "downloaded",
    "done",
    "finished",
    "already",
    "yet",
    "so",
    "far",
    "now",
    "it",
    "been",
    "too",
    "through",
    "come",
    "came",
    "in",
    "there",
    "paco",
    "hey",
    "app",
    "package",
    "program",
    "of",
    "still",
    "and",
    "newer",
    "newest",
    "version",
    "with",
    "ready",
];

/// Returns what is asked, or None if this is no question about something that
/// runs.
fn understand(text: &str) -> Option<Asks> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-.".contains(c)))
        .map(|w| w.trim_matches(['.', '-', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 12 {
        return None;
    }
    let part = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let how_far = part(&[
        "how far",
        "how long",
        "how much longer",
        "how much is left",
        "how many are left",
        "how's it going",
        "how is it going",
        "how's it coming",
        "what's it doing",
        "what is it doing",
        "what's happening",
        "what is happening",
        "what are you doing",
        "what's going on",
        "what is going on",
        "still running",
        "still going",
        "still working",
        "still at it",
        "is it stuck",
        "is it done",
        "is that done",
        "is it finished",
        "are you done",
        "are we there yet",
        "any progress",
        "what's the progress",
        "is it frozen",
    ]) || ["progress", "done yet", "finished yet", "status"]
        .contains(&low.trim_matches(|c: char| !c.is_alphanumeric()));
    if how_far {
        return Some(Asks::HowFar);
    }
    // "Did firefox get updated", "is the kernel done yet".
    let asks = ["did", "is", "was", "has"].contains(&words[0]);
    let done = words.iter().any(|w| {
        [
            "updated",
            "upgraded",
            "installed",
            "removed",
            "copied",
            "downloaded",
            "done",
            "finished",
            "through",
        ]
        .contains(w)
    }) || low.contains("get update");
    let mut left = words.iter().filter(|w| !AROUND.contains(w));
    // There has to be exactly one word left. Two could be anything.
    let (Some(one), None) = (left.next(), left.next()) else {
        return None;
    };
    (asks && done).then(|| Asks::About((*one).to_string()))
}

/// Returns what to say to it, when something runs and this is a question about
/// that. Otherwise None.
pub fn answer(text: &str) -> Option<Reply> {
    let asks = understand(text)?;
    let live = runner::live()?;
    Some(says(&asks, &live, &runner::printed_so_far()))
}

/// Makes the reply. `live` is what the command shows right now, and `all`
/// everything it has printed so far.
fn says(asks: &Asks, live: &Live, all: &str) -> Reply {
    match asks {
        Asks::HowFar => Reply::say(match (live.share, live.line.trim()) {
            (Some(share), "") => t!("while_it_runs.so_far", percent = percent(share)),
            (Some(share), line) => t!(
                "while_it_runs.so_far_at",
                line = line.trim_end_matches(['.', ':']),
                percent = percent(share)
            ),
            (None, "") => t!("while_it_runs.nothing_yet").to_string(),
            (None, _) => t!("while_it_runs.its_last_line").to_string(),
        })
        .details(match live.share {
            // The bar and the count say it.
            Some(_) => String::new(),
            None => live.line.clone(),
        }),
        Asks::About(name) => match packages::how_it_went(all, name) {
            Some((true, line)) => Reply::say(t!("while_it_runs.yes", name = name)).details(line),
            Some((false, line)) => {
                Reply::say(t!("while_it_runs.on_its_way", name = name)).details(line)
            }
            None => Reply::say(t!("while_it_runs.not_so_far", name = name)),
        },
    }
}

/// Turns a share from 0 to 1 into whole percent.
fn percent(share: f32) -> u32 {
    (share * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Questions about progress are found, and orders or other questions are
    /// not.
    #[test]
    fn a_question_about_what_runs_is_told_from_any_other() {
        let about = |name: &str| Some(Asks::About(name.into()));
        for (text, asks) in [
            ("how far is it?", Some(Asks::HowFar)),
            ("what's it doing right now", Some(Asks::HowFar)),
            ("is it stuck?", Some(Asks::HowFar)),
            ("done yet?", Some(Asks::HowFar)),
            ("did firefox get updated?", about("firefox")),
            ("is the kernel done already", about("kernel")),
            ("has libreoffice been updated yet", about("libreoffice")),
            ("open firefox", None),
            ("update firefox", None),
            ("how tall is the tower of vell", None),
            ("did i pay the rent and the water bill", None),
        ] {
            assert_eq!(understand(text), asks, "{text}");
        }
    }

    /// The percentage, the last line and the state of one package come from the
    /// output.
    #[test]
    fn the_answer_comes_from_what_it_printed() {
        let live = |line: &str, share| Live {
            line: line.into(),
            share,
            ..Live::default()
        };
        let far = says(&Asks::HowFar, &live("Setting up 3 of 12", Some(0.75)), "");
        assert_eq!(far.text, "Setting up 3 of 12, about 75% done.");
        let far = says(&Asks::HowFar, &live("copying kites.iso", None), "");
        assert!(far.details.unwrap().contains("kites.iso"));
        let all = "Unpacking reader (2) over (1) ...\nUnpacking kites (2) over (1) ...\n\
                   Setting up reader (2) ...\ntides 3 from Vell** refreshed\n";
        for (name, starts) in [
            ("reader", "Yes"),
            ("tides", "Yes"),
            ("kites", "Not all the way"),
            ("lantern", "Not so far"),
        ] {
            let reply = says(&Asks::About(name.into()), &live("", None), all);
            assert!(reply.text.starts_with(starts), "{name}: {reply:?}");
        }
    }
}

// END OF FILE
