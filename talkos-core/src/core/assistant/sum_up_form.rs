// ============================================================================
// File: talkos-core/src/core/assistant/sum_up_form.rs
// Module: Sum-Up Form
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What leaves a long chat is told in short first, and this is the form for it:
// the lines of the person stand there already, each with a number, and whoever
// answered writes his own side under the same numbers.
//
//   - Why a form: asked to sum up freely, a small model goes round in circles
//     once there is more than a handful of subjects. It tells the same three
//     things again and again and never gets to the last ones. With a number for
//     each line it writes that line and goes on.
//   - Why their lines are kept as they are: they are short, they cost no time to
//     write, and nobody can get them wrong. What an answer said and why has to
//     be written, because its beginning alone says little.
//   - How it fits in: `reserved.rs` hands in the lines, `conversation.rs` asks
//     the model, and what comes out stands in front of the chat from then on.
//   - A small model sometimes pours all the answers into its first line and
//     stops. That line is cut then, and it is asked to go on with the next one.
//   - A number that was left out all the same gets the beginning of the answer
//     instead, so one slip doesn't cost the rest.
// ============================================================================

use crate::core::text::shorten;
use crate::t;

/// The longest that a line of theirs is kept, in letters.
const OF_THEIRS: usize = 220;
/// In the list that a model gets, it only has to know which line is meant.
const TO_KNOW_IT_BY: usize = 90;
/// So much of an answer stands in for a line that wasn't written.
const OF_AN_ANSWER: usize = 170;
/// The words that one answer may have in short.
const WORDS: usize = 30;
/// A few more are fine. Beyond this a line has run away and is cut.
const RUN_AWAY: usize = 40;

// ============================================================================
// Core Structures
// ============================================================================

/// One line of theirs, and the answer that it got.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    theirs: String,
    answer: String,
}

/// The lines that leave a chat together, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Form {
    rows: Vec<Row>,
}

// ============================================================================
// Core Implementation
// ============================================================================

impl Form {
    /// The first words of what comes back. A model on this computer finds them
    /// there and can only go on with the first line.
    pub(super) const BEGINS: &'static str = "1.";

    /// From lines and answers, each without line breaks.
    pub(super) fn new(said: impl Iterator<Item = (String, String)>) -> Self {
        let rows = said.map(|(theirs, answer)| Row { theirs, answer });
        Self {
            rows: rows.collect(),
        }
    }

    /// The note that asks for it.
    pub(super) fn asks(&self) -> String {
        let lines = (1..).zip(&self.rows);
        let lines: Vec<String> = lines
            .map(|(nth, row)| format!("{nth}. {}", shorten(&row.theirs, TO_KNOW_IT_BY)))
            .collect();
        t!(
            "reserved.fill_it_in",
            most = WORDS,
            lines = lines.join("\n")
        )
    }

    /// More than this isn't written, in pieces of words.
    pub(super) fn longest(&self) -> u32 {
        /// Names and numbers weigh more than one piece.
        const PIECES: usize = 3;
        (self.rows.len() * WORDS * PIECES + 60) as u32
    }

    /// After the last line comes nothing more, whatever a model thinks.
    pub(super) fn stops_at(&self) -> Vec<String> {
        vec![format!("\n{}.", self.rows.len() + 1)]
    }

    /// If it stopped before the last line: what is there so far, up to the next
    /// number. The model finds it as its own words and goes on from there.
    pub(super) fn goes_on(&self, written: &str) -> Option<String> {
        let written = self.by_number(written);
        let last = written.iter().rposition(|text| !text.is_empty())?;
        let next = last + 1;
        if next == self.rows.len() {
            return None;
        }
        let lines = (1..).zip(&written[..next]);
        let lines: String = lines
            .filter(|(_, text)| !text.is_empty())
            .map(|(nth, text)| format!("{nth}. {text}\n"))
            .collect();
        Some(format!("{lines}{}.", next + 1))
    }

    /// Each line of theirs with what was written for it. None if there is
    /// nothing in it that belongs to a number.
    pub(super) fn filled_in(&self, written: &str) -> Option<String> {
        let written = self.by_number(written);
        if written.iter().all(String::is_empty) {
            return None;
        }
        let mut all = Vec::new();
        for (row, written) in self.rows.iter().zip(written) {
            if !row.theirs.is_empty() {
                let theirs = shorten(&row.theirs, OF_THEIRS);
                all.push(t!("reserved.they_said", text = theirs));
            }
            let answer = match written.is_empty() {
                true => shorten(&row.answer, OF_AN_ANSWER),
                false => written,
            };
            if !answer.is_empty() {
                all.push(t!("reserved.you_said", text = answer));
            }
        }
        Some(all.join("\n"))
    }

    /// What stands under each number. The numbers only go up, so a figure at the
    /// beginning of a line isn't taken for one.
    fn by_number(&self, written: &str) -> Vec<String> {
        let mut rows = vec![String::new(); self.rows.len()];
        let mut now: Option<usize> = None;
        for line in written.lines().map(str::trim) {
            let next = now.map_or(0, |at| at + 1);
            let begins = (next..rows.len())
                .find_map(|at| Some((at, line.strip_prefix(&format!("{}.", at + 1))?)));
            let text = match begins {
                Some((at, rest)) => {
                    now = Some(at);
                    rest
                }
                None => line,
            };
            if let Some(row) = now.map(|at| &mut rows[at]) {
                *row = [row.as_str(), text.trim()].join(" ").trim().to_string();
            }
        }
        for row in &mut rows {
            if row.split_whitespace().count() > RUN_AWAY {
                let words: Vec<&str> = row.split_whitespace().take(WORDS).collect();
                *row = format!("{}...", words.join(" ").trim_end_matches([',', ';', '.']));
            }
        }
        rows
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        let said = [
            ("what keeps moths out", "Cedar and clean wool. Lavender..."),
            ("and in the attic", "Close the gaps first, then..."),
            ("thanks", "Any time."),
        ];
        Form::new(
            said.into_iter()
                .map(|(a, b)| (a.to_string(), b.to_string())),
        )
    }

    #[test]
    fn their_words_stay_and_the_answers_are_written() {
        let filled = form().filled_in(
            "1. Cedar, because moths avoid the oil.\n2. Close gaps\nfirst.\n3. Said bye.",
        );
        let filled = filled.unwrap();
        let lines: Vec<&str> = filled.lines().collect();
        assert_eq!(lines.len(), 6, "{filled}");
        assert!(lines[0].ends_with("what keeps moths out"));
        assert!(lines[1].ends_with("Cedar, because moths avoid the oil."));
        assert!(lines[3].ends_with("Close gaps first."));
        assert!(lines[5].ends_with("Said bye."));
    }

    #[test]
    fn a_number_that_is_missing_gets_the_beginning_of_the_answer() {
        let filled = form().filled_in("1. Cedar.\n3. Said bye.").unwrap();
        assert!(filled.contains("Close the gaps first"), "{filled}");
        assert!(filled.contains("Said bye."), "{filled}");
        // Figures in an answer aren't the next number.
        let filled = form().filled_in("1. 3. or 4. shelf.\n2. Gaps.").unwrap();
        assert!(filled.contains("3. or 4. shelf."), "{filled}");
        assert_eq!(form().filled_in("I'd rather not."), None);
        assert_eq!(form().filled_in(""), None);
    }

    #[test]
    fn a_line_that_ran_away_is_cut_and_the_next_one_is_asked_for() {
        let form = form();
        let ran = format!("1. Cedar, {}", "wool, ".repeat(60));
        let on = form.goes_on(&ran).unwrap();
        assert!(on.starts_with("1. Cedar, wool"), "{on}");
        assert!(on.ends_with("wool...\n2."), "{on}");
        assert!(on.split_whitespace().count() < 35, "{on}");
        assert_eq!(form.goes_on("1. Cedar.\n3. Said bye."), None);
        assert_eq!(form.goes_on(""), None);
    }

    #[test]
    fn it_asks_for_one_line_each_and_ends_after_the_last() {
        let form = form();
        assert!(form.asks().contains("2. and in the attic"));
        assert_eq!(form.stops_at(), ["\n4."]);
        assert!(form.longest() < 400);
    }
}

// END OF FILE
