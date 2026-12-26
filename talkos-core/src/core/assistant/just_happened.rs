//! What a question means that comes right after something: "which one is
//! full?", "why did it do that?". The newest output is there nearly whole and
//! right above the question, the one before it in a few lines, and older ones
//! in a line each. What came last counts the most.

use super::engine::{last_lines, tokens, Assistant};
use super::explain::Evidence;
use crate::core::exec::journal::Record;
use crate::core::text::shorten;

/// For how long something still counts as "just now" when nobody points to it.
const STILL_NEW: i64 = 10 * 60;
/// And when somebody does.
const POINTED_AT: i64 = 60 * 60;
const OLDER: usize = 3;

/// What there is to read, and whether the question is about it.
pub(super) struct JustHappened {
    pub text: String,
    pub is_meant: bool,
}

/// Words for something that was there before the question.
fn points_back(text: &str) -> bool {
    const BACK: &[&str] = &[
        "it", "its", "it's", "that", "that's", "this", "those", "these", "them", "they", "there",
        "above", "one", "ones", "which", "first", "second", "third", "last", "line", "lines",
        "row", "rows", "column", "list", "next", "both", "all", "none", "any", "other", "others",
    ];
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    names_the_output(&words) || words.iter().any(|w| BACK.contains(w)) || words.len() < 4
}

/// "What did it print?" is about a command, even when the talk went on since.
fn names_the_output(words: &[&str]) -> bool {
    const OUTPUT: &[&str] = &[
        "output", "outputs", "command", "commands", "printed", "print", "prints", "terminal",
        "result", "results", "error", "errors", "failed", "ran", "run",
    ];
    words.iter().any(|w| OUTPUT.contains(w))
}

fn ago(seconds: i64) -> String {
    match seconds / 60 {
        i64::MIN..=0 => "Just now".into(),
        1 => "1 minute ago".into(),
        minutes @ 2..=59 => format!("{minutes} minutes ago"),
        _ => "Over an hour ago".into(),
    }
}

/// A long one keeps its first lines, where the names of the columns are.
fn nearly_whole(text: &str, lines: usize, room: usize) -> String {
    let all: Vec<&str> = text.trim_end().lines().collect();
    let mut keep = lines.min(all.len());
    loop {
        let shown = if keep == all.len() {
            all.join("\n")
        } else {
            let top = keep / 4;
            let end = all.len() - (keep - top);
            format!(
                "{}\n[{} lines left out]\n{}",
                all[..top].join("\n"),
                end - top,
                all[end..].join("\n")
            )
        };
        if tokens(&shown) <= room || keep <= 4 {
            return shown;
        }
        keep = keep * 3 / 4;
    }
}

fn in_a_line(record: &Record) -> String {
    let how = match record.failed() {
        false => "worked".to_string(),
        true => {
            let why = record.stderr_tail.lines().rfind(|l| !l.trim().is_empty());
            format!("failed: {}", shorten(why.unwrap_or("no reason given"), 80))
        }
    };
    format!("$ {} ({how})", shorten(&record.command, 80))
}

impl Assistant {
    /// `room` is how many tokens it may take.
    pub(super) fn just_happened(&self, text: &str, room: usize) -> Option<JustHappened> {
        let now = chrono::Utc::now().timestamp();
        let low = text.to_lowercase();
        let words: Vec<&str> = low
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let named = names_the_output(&words);
        let points = points_back(text);
        let far = if points { POINTED_AT } else { STILL_NEW };
        let at = |record: &Record| record.time_utc_ms / 1000;
        let mut ran = self.commands_that_ran();
        ran.retain(|record| (0..=far).contains(&(now - at(record)).max(0)));
        // The question itself is the last thing they said, so the one before
        // it says what the last exchange was about.
        let mut said = self.turns.iter().rev().filter(|turn| turn.role == "user");
        let before = said.nth(1).map_or(0, |turn| turn.at);
        // Since then there was only talk.
        let talk_is_newer = ran.last().is_none_or(|record| at(record) < before);
        let shown = self
            .last_answer
            .as_ref()
            .and_then(|(said, shown)| Some((said, shown.as_deref()?)))
            .filter(|(_, shown)| talk_is_newer && !shown.trim().is_empty());
        if ran.is_empty() && shown.is_none() {
            return None;
        }

        let newest = ran.pop();
        let mut parts: Vec<String> = Vec::new();
        let from = ran.len().saturating_sub(OLDER);
        for (i, record) in ran.iter().enumerate().skip(from) {
            let when = ago(now - at(record));
            // The one before the last still has a few lines.
            let printed = record.stdout_tail.trim();
            parts.push(
                match i + 1 == ran.len() && !talk_is_newer && !printed.is_empty() {
                    true => format!("{when}: {}\n{}", in_a_line(record), last_lines(printed, 5)),
                    false => format!("{when}: {}", in_a_line(record)),
                },
            );
        }
        if let Some(record) = &newest {
            let whole = Evidence::command(record).text;
            let (lines, share) = match (talk_is_newer && !named, points) {
                (true, _) => (16, room / 3),
                (false, true) => (60, room),
                (false, false) => (16, room / 2),
            };
            let when = ago(now - at(record));
            parts.push(format!("{when}:\n{}", nearly_whole(&whole, lines, share)));
        }
        if let Some((said, shown)) = shown {
            parts.push(format!(
                "Just now you said \"{}\" and showed them this:\n{}",
                shorten(said, 200),
                nearly_whole(shown, 40, room * 2 / 3)
            ));
        }
        let how = match points {
            true => {
                "\"It\", \"that\", \"which one\" and a question that doesn't say about what are \
                 about the newest one. Answer from it, in a sentence or two."
            }
            false => "Use it only when the question is about it.",
        };
        let text = format!(
            "What happened here last, the newest at the end. {how}\n{}\n[End of what happened]\n",
            parts.join("\n")
        );
        Some(JustHappened {
            text,
            is_meant: points && (!talk_is_newer || shown.is_some() || named),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_points_back_is_known() {
        for (text, wanted) in [
            ("which one is full?", true),
            ("what does that mean?", true),
            ("why?", true),
            ("what was in the output of the scan", true),
            ("tell me a story about a dragon", false),
            ("how do people make cheese at home", false),
        ] {
            assert_eq!(points_back(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_long_output_keeps_its_head_and_its_end() {
        let long: Vec<String> = (0..200).map(|n| format!("row {n}")).collect();
        let short = nearly_whole(&long.join("\n"), 40, 10_000);
        assert!(short.starts_with("row 0\n") && short.ends_with("row 199"));
        assert!(short.contains("[160 lines left out]"), "{short}");
        assert!(tokens(&nearly_whole(&long.join("\n"), 60, 50)) <= 60);
        assert_eq!(nearly_whole("a\nb", 40, 100), "a\nb");
    }
}
