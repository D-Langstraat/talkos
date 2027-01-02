// ============================================================================
// File: talkos-core/src/core/assistant/just_happened.rs
// Module: Just Happened (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What a question means that comes right after something: "which one is
// full?", "why did it do that?". It is answered from what a command printed.
//
//   - What the model sees: the newest output nearly whole and right above the
//     question. When an older one is asked for, the ones before it come too,
//     in a few lines or in one line each. What came last counts the most.
//   - Way out: the model can say that the answer isn't in there, and then the
//     question is read like any other.
// ============================================================================

use super::brain::{Carries, NoAnswer, Question, Task};
use super::engine::{last_lines, tokens, Assistant, OnProgress, Session, LOOK};
use super::explain::Evidence;
use super::gate::Personal;
use super::how_full;
use super::intent::Intent;
use super::reply::{Progress, Reply};
use super::understand::understand;
use crate::core::ai_router::LlmChatMessage;
use crate::core::exec::journal::{redact, Record};
use crate::core::text::shorten;
use crate::t;

/// For how long something still counts as "just now" when nobody points to it.
/// In seconds.
const STILL_NEW: i64 = 10 * 60;
/// The same when somebody does point to it.
const POINTED_AT: i64 = 60 * 60;
/// So many outputs before the newest one are looked at.
const OLDER: usize = 3;

/// The model's word for "that isn't what it's about".
pub(super) const NOT_THERE: &str = "NOT THERE";
/// The newest output is read before anything else is tried.
const TO_READ_IT: &str = "Someone looks at what a command just printed on this computer and asks \
    about it. It has been looked up already: it's all here. Answer from it in one short sentence, \
    with the names and numbers that are in there. \"The second one\" is the second thing in it, and \
    \"it\" is what it is about. When they ask why, give the cause that stands in there: what was \
    wrong, not how it ended.";

// ============================================================================
// Internal Helpers: Reading the Question
// ============================================================================

/// Returns whether a text points to something that was there before it. Very
/// short ones like "why?" do so without a word for it.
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

/// Returns whether one of the words means the output of a command. "What did it
/// print?" is about that, even when the talk went on since.
fn names_the_output(words: &[&str]) -> bool {
    const OUTPUT: &[&str] = &[
        "output", "outputs", "command", "commands", "printed", "print", "prints", "terminal",
        "result", "results", "error", "errors", "failed", "ran", "run",
    ];
    words.iter().any(|w| OUTPUT.contains(w))
}

/// Returns whether a text asks for an answer, and not for something to be done.
fn asks_something(text: &str) -> bool {
    const ASKS: &[&str] = &[
        "what", "what's", "whats", "which", "who", "who's", "whose", "when", "where", "why", "how",
        "is", "are", "was", "were", "did", "does", "do", "has", "have", "so", "and",
    ];
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let first = low.split_whitespace().next().unwrap_or_default();
    // "Can you delete that?" is a wish.
    const WISHES: &[&str] = &["can", "could", "would", "will", "please", "may"];
    !WISHES.contains(&first) && (low.ends_with('?') || ASKS.contains(&first))
}

/// Returns whether someone wants to know what an output means: "what does that
/// mean?", "is this bad?". What a log says stands in it, and what it means
/// doesn't.
fn wants_it_explained(text: &str) -> bool {
    const EXPLAINED: &[&str] = &[
        "mean",
        "means",
        "meant",
        "meaning",
        "explain",
        "bad",
        "normal",
        "serious",
        "worry",
        "worried",
        "dangerous",
        "harmless",
    ];
    let low = text.to_lowercase();
    low.split(|c: char| !c.is_alphanumeric())
        .any(|w| EXPLAINED.contains(&w))
}

/// Returns whether a text speaks of something that was printed, by a word that
/// both have: "what gate do I need?" after a list of gates.
fn shares_a_word(text: &str, printed: &str) -> bool {
    let words = |of: &str| -> Vec<String> {
        of.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() > 2)
            .map(|w| w.trim_end_matches('s').to_string())
            .collect()
    };
    // Words that say nothing. Some lost their "s" above, so "does" stands here
    // as "doe" and "was" as "wa".
    const SAY_NOTHING: &[&str] = &[
        "what", "which", "when", "where", "that", "this", "with", "from", "have", "doe", "wa",
        "there", "they", "them", "your", "about", "will", "would", "could", "should", "need",
        "the", "and", "you", "are", "did", "ha", "had", "can", "how", "who", "why", "not", "for",
        "all", "any", "one", "it", "out", "get", "got", "now", "see", "say", "ran", "run", "few",
        "new", "old", "two", "too", "ye", "but", "let", "may", "just", "then", "than", "some",
        "more", "most", "much", "many", "print", "printed", "command", "output",
    ];
    let printed = words(printed);
    words(text)
        .iter()
        .any(|w| !SAY_NOTHING.contains(&w.as_str()) && printed.contains(w))
}

/// Returns whether the question needs an older output beside the newest: "is
/// that more than before?"
fn asks_for_an_older(text: &str) -> bool {
    const OLDER: &[&str] = &[
        "before",
        "earlier",
        "previous",
        "previously",
        "both",
        "than",
        "difference",
        "differ",
        "changed",
        "compare",
        "compared",
        "other",
        "again",
        "same",
        "first",
        "still",
        "older",
    ];
    // "The first one" is in the newest, "the first time" isn't.
    let low = text.to_lowercase().replace("first one", "");
    low.split(|c: char| !c.is_alphanumeric())
        .any(|w| OLDER.contains(&w))
}

// ============================================================================
// Internal Helpers: Showing an Output
// ============================================================================

/// Returns how long ago something was, in words for the model.
fn ago(seconds: i64) -> String {
    match seconds / 60 {
        i64::MIN..=0 => "Just now".into(),
        1 => "1 minute ago".into(),
        minutes @ 2..=59 => format!("{minutes} minutes ago"),
        _ => "Over an hour ago".into(),
    }
}

/// Returns a text with at most `lines` lines and about `room` tokens.
///
/// A quarter of a long one is from its start, where the names of the columns
/// are, and the rest from its end. While it is still too long, fewer lines are
/// kept, but never less than about four.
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

/// Returns all that is kept of what a command printed, errors at the end.
fn printed_by(record: &Record) -> String {
    [record.stdout_tail.trim(), record.stderr_tail.trim()].join("\n")
}

/// Returns a command in one line, with how it went.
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

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Answers a question right after something was printed from that output. None
    /// means that the question is about something else or the answer isn't in
    /// there, and leaves it to everything else.
    pub(super) fn about_what_just_happened(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if !asks_something(text) || text.split_whitespace().count() > 24 {
            return None;
        }
        // "What does that mean?" and "why did it fail?" have ways of their own,
        // which know what a log and an exit code say.
        if matches!(understand(text), Some(Intent::Explain(_))) || wants_it_explained(text) {
            return None;
        }
        let newest = self.commands_that_ran().pop()?;
        let now = chrono::Utc::now().timestamp();
        let printed = printed_by(&newest);
        if printed.trim().is_empty() || now - newest.time_utc_ms / 1000 > STILL_NEW {
            return None;
        }
        // Between then and now, only talk about that same output. Within one
        // second, what they said last has to be what ran it: the command, or a
        // yes to it.
        let mut said = self.turns.iter().rev().filter(|turn| turn.role == "user");
        let ran_at = newest.time_utc_ms / 1000;
        let fresh = self.still_on_it()
            || said.nth(1).is_none_or(|before| {
                let words = before.text.split_whitespace().count();
                let ran_it = before.text.contains(&newest.command) || words < 4;
                ran_at > before.at || ran_at == before.at && ran_it
            });
        if !fresh || !(points_back(text) || shares_a_word(text, &printed)) {
            return None;
        }
        let room = (self.brain.prompt_budget() / 2).min(2400);
        // Nothing older is there to mix it up with, unless that is asked for.
        let named = |one: &Record| {
            let printed = printed_by(one);
            shares_a_word(text, &printed)
        };
        let ran = self.commands_that_ran();
        let an_older = !named(&newest) && ran.iter().rev().skip(1).take(OLDER).any(named);
        let last = match an_older || asks_for_an_older(text) {
            true => self.just_happened(text, room)?,
            false => nearly_whole(&Evidence::command(&newest).text, 60, room),
        };
        progress(Progress::Doing(t!("engine.reading_what_it_printed").into()));
        let cloud = self.brain.asks_the_cloud();
        // "And the youngest?" goes on where the last question ended.
        let mut said = self.turns.iter().rev();
        said.next();
        let so_far = match (self.still_on_it(), said.next(), said.next()) {
            (true, Some(answer), Some(question)) => format!(
                "They asked before: {}\nYou said: {}\n",
                shorten(&question.text, 200),
                shorten(&answer.text, 300)
            ),
            _ => String::new(),
        };
        let mut asked = format!(
            "{TO_READ_IT}\n\n{}\n{so_far}Their question: {text}\n",
            redact(&last)
        );
        // Over there it goes after a yes, and then an answer is due.
        asked.push_str(&match cloud {
            true => "If the answer isn't in there, say so in a few words.".to_string(),
            false => format!("If it asks for something else than this, write only {NOT_THERE}."),
        });
        let question = Question {
            task: Task::Chat,
            messages: vec![
                // The same beginning as in a talk. The model has read that one
                // already, and another would push it out.
                LlmChatMessage::new("system", self.how_to_talk()),
                LlmChatMessage::new("user", asked),
            ],
            max_tokens: Some(160),
            ..Question::with(Carries::Theirs(vec![Personal(
                t!("engine.what_just_ran").into(),
            )]))
        };
        let answer = match self.brain.ask(&question, false, &mut |_| {}) {
            Ok(answer) => answer,
            Err(NoAnswer::NeedsConsent(items)) => {
                return Some(self.ask_to_send(session, question, items))
            }
            Err(NoAnswer::Unavailable(_)) => return None,
        };
        let says = answer.text.trim();
        if says.is_empty() || says.to_uppercase().contains(NOT_THERE) || says.starts_with(LOOK) {
            return None;
        }
        self.on_the_output = Some(self.asked_so_far);
        // The newest one, unless the words of the answer stand in an older.
        let mut from = Evidence::command(&newest).origin;
        if !shares_a_word(says, &printed) {
            let ran = self.commands_that_ran();
            let mut older = ran.iter().rev().skip(1).take(OLDER);
            if let Some(one) = older.find(|one| shares_a_word(says, &printed_by(one))) {
                from = Evidence::command(one).origin;
            }
        }
        Some(
            Reply {
                source: answer.source,
                took_ms: answer.took_ms,
                ..Reply::say(says)
            }
            .evidence(vec![from]),
        )
    }

    /// Answers "why did it give up?" from the newest output, when that command
    /// ran well and said so. An older failure is not what that is about, unless
    /// they say so, and then this gives None.
    pub(super) fn why_from_a_newer_output(
        &mut self,
        session: &mut Session,
        progress: OnProgress,
    ) -> Option<Reply> {
        const A_FAILURE: &[&str] = &["fail", "wrong", "error", "broke", "didn't work", "not work"];
        let said = self.turns.iter().rev().find(|turn| turn.role == "user");
        let said = said.map(|turn| turn.text.clone())?;
        let low = said.to_lowercase();
        let ran = self.commands_that_ran();
        let went_well = ran.last().is_some_and(|newest| !newest.failed());
        if !went_well || A_FAILURE.iter().any(|word| low.contains(word)) {
            return None;
        }
        self.about_what_just_happened(session, &said, progress)
    }

    /// Returns whether the answer before this one came from an output too.
    fn still_on_it(&self) -> bool {
        self.on_the_output
            .is_some_and(|at| at + 1 == self.asked_so_far)
    }

    /// Builds the text about what happened here last, for the model.
    ///
    /// `text` is the question, and `room` is how many tokens it may take. None
    /// when nothing happened lately.
    pub(super) fn just_happened(&self, text: &str, room: usize) -> Option<String> {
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
        // Asked for by a word that only an older one printed.
        let mut older = false;
        for (i, record) in ran.iter().enumerate().skip(from) {
            let mut when = ago(now - at(record));
            // The one before the last still has a few lines, and one that
            // they ask for by a word that only it printed has more.
            let printed = record.stdout_tail.trim();
            let by_name = shares_a_word(text, printed)
                && !newest
                    .as_ref()
                    .is_some_and(|n| shares_a_word(text, &printed_by(n)));
            if by_name {
                older = true;
                when = format!("What they ask about, {}", when.to_lowercase());
            }
            let lines = match (by_name, i + 1 == ran.len() && !talk_is_newer) {
                (true, _) => 25,
                (false, true) => 5,
                (false, false) => 0,
            };
            parts.push(match lines > 0 && !printed.is_empty() {
                true => format!(
                    "{when}: {}\n{}",
                    in_a_line(record),
                    last_lines(printed, lines)
                ),
                false => format!("{when}: {}", in_a_line(record)),
            });
        }
        if let Some(record) = &newest {
            let whole = Evidence::command(record).text;
            let (lines, share) = match (talk_is_newer && !named && !self.still_on_it(), points) {
                (true, _) => (16, room / 3),
                (false, true) => (60, room),
                (false, false) => (16, room / 2),
            };
            let when = ago(now - at(record));
            parts.push(format!("{when}:\n{}", nearly_whole(&whole, lines, share)));
            parts.extend(how_full::what_it_comes_to(&record.stdout_tail));
        }
        if let Some((said, shown)) = shown {
            parts.push(format!(
                "Just now you said \"{}\" and showed them this:\n{}",
                shorten(said, 200),
                nearly_whole(shown, 40, room * 2 / 3)
            ));
        }
        let how = match points {
            _ if older => "Answer from the one marked as what they ask about.",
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
        Some(text)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that small words in both don't count as a word that both have.
    #[test]
    fn a_word_that_both_have_is_no_small_one() {
        assert!(shares_a_word(
            "what did it say about the key?",
            "the key is under it"
        ));
        assert!(!shares_a_word(
            "what did you print there",
            "you print what was there"
        ));
    }

    /// Proves that "the first time" asks for an older output and "the first
    /// one" doesn't.
    #[test]
    fn an_older_output_is_only_there_when_asked_for() {
        assert!(asks_for_an_older("is that more than before?"));
        assert!(asks_for_an_older("what changed since the first time?"));
        for text in [
            "what's the second one?",
            "which is the first one",
            "how many was that?",
        ] {
            assert!(!asks_for_an_older(text), "{text}");
        }
    }

    /// Proves which questions point to something before them.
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

    /// Proves that a long output is cut in the middle, fits the room, and that
    /// a short one stays whole.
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

// END OF FILE
