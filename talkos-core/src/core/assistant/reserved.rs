// ============================================================================
// File: talkos-core/src/core/assistant/reserved.rs
// Module: Assistant, the room for a chat
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shares out how much a model can read at once, so that a chat never loses its
// thread. A model has a fixed room. The rules, the skills and the answer take
// their part of it, and what is left is shared like this:
//
// - The chat has a place of its own: what they said and what was answered, word
//   for word. No web page, no file and no result of a skill can push it out.
// - Everything older has a place too, in short. It is there before a line
//   leaves the chat, never after.
// - The rest is for pages, files and results. When it gets tight, the oldest of
//   those go first.
//
// It is the same for every model, on this computer and in the cloud. Only the
// sizes differ, because they are parts of the room that the model has. So with
// a big one the short version begins much later.
//
// How the short version comes about: whoever answers writes it, with the whole
// chat still in front of it, and no line leaves the chat before that is done.
// - Mostly that happens while they read the last answer (`sum_up_long_chat`).
// - Somebody who types quickly waits for it, and sees what the wait is for
//   (`writes_down_before_it_leaves`). A minute is better than a chat that has
//   lost its beginning.
// - Only when no model can write it, the code here tells the lines that have to
//   go in short: theirs, and how each answer began. That is a poor stand-in,
//   because the reasons that were given are gone from it.
// ============================================================================

use super::brain::weighs;
use super::engine::{Assistant, OnProgress, Turn};
use super::read_here::{weight, Block};
use super::reply::Progress;
use super::sum_up_form::Form;
use crate::core::ai_router::LlmChatMessage;
use crate::core::text::shorten;
use crate::t;
use std::cell::Cell;

// ============================================================================
// Types
// ============================================================================

/// Who reads the chat. Each of them has a room of its own size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reads {
    /// A model on this computer.
    Here,
    /// One in the cloud.
    There,
}

/// What a model still gets of something that was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Stays {
    /// With all that it rests on: pages, files, results.
    #[default]
    Whole,
    /// What was said, word for word.
    Words,
    /// Told in short, together with all that is older.
    InShort,
}

/// The same for each of the two. A `Cell` can be changed by somebody who only
/// looks at the turn, and building a question is only looking.
#[derive(Debug, Default)]
pub(super) struct Kept {
    here: Cell<Stays>,
    there: Cell<Stays>,
}

impl Kept {
    /// How much of it `reads` still gets.
    pub(super) fn of(&self, reads: Reads) -> Stays {
        self.cell(reads).get()
    }

    /// From now on `reads` gets this much of it.
    pub(super) fn set(&self, reads: Reads, stays: Stays) {
        self.cell(reads).set(stays);
    }

    fn cell(&self, reads: Reads) -> &Cell<Stays> {
        match reads {
            Reads::Here => &self.here,
            Reads::There => &self.there,
        }
    }
}

/// The parts of the room beside the rules, the skills and the answer. All of it
/// is counted in pieces of words, as a model counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Room {
    pub(super) all: usize,
    /// The chat never has less than this, whatever else is read.
    pub(super) chat: usize,
    /// For everything older, in short.
    pub(super) in_short: usize,
}

impl Room {
    /// Shares out `all`. The limits keep a small model able to follow, and a
    /// big one from paying for a novel with every question.
    pub(super) fn of(all: usize) -> Self {
        const LEAST_CHAT: usize = 900;
        const MOST_CHAT: usize = 16_000;
        const LEAST_IN_SHORT: usize = 250;
        const MOST_IN_SHORT: usize = 2_000;
        Self {
            all,
            chat: (all * 2 / 5).clamp(LEAST_CHAT.min(all), MOST_CHAT),
            in_short: (all / 10).clamp(LEAST_IN_SHORT.min(all / 3), MOST_IN_SHORT),
        }
    }

    /// More than this of a single line isn't kept word for word, or one long
    /// text that somebody pasted would push out the rest of the talk.
    pub(super) fn one_line(&self) -> usize {
        self.chat / 2
    }

    /// Once the chat is this long, the short version gets written.
    fn soon_full(&self) -> usize {
        self.chat * 3 / 4
    }

    /// When lines have to leave, so many go at once that this much stays. One
    /// by one would make a model read the whole chat anew with each question.
    fn after_it_was_full(&self) -> usize {
        self.chat / 2
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Decides what of each exchange stays. `taken` is what the question itself
/// weighs, with the steps that were made for it, and `older` what stands there
/// in short already.
///
/// The words come first and the pages get what is left, not the other way
/// around. That is the whole point of it.
///
/// With `all_words` no line leaves, however many there are. That is for writing
/// the short version, which has to see what it tells.
pub(super) fn share_out(
    blocks: &[Block],
    reads: Reads,
    room: &Room,
    older: usize,
    taken: usize,
    all_words: bool,
) {
    let words_of = |block: &Block| block.words.iter().map(weight).sum::<usize>();
    let more_of = |block: &Block| {
        let whole: usize = block.whole.iter().map(weight).sum();
        whole.saturating_sub(words_of(block))
    };
    let stays = |block: &Block| block.turns[0].kept.of(reads);
    let becomes = |block: &Block, stays: Stays| {
        for turn in &block.turns {
            turn.kept.set(reads, stays);
        }
    };
    // The newest exchange always stays, whatever it weighs.
    let before_the_last = blocks.len().saturating_sub(1);
    let mut words: usize = blocks.iter().map(words_of).sum();
    let mut in_short = older;
    if words > room.chat && !all_words {
        for block in &blocks[..before_the_last] {
            if words <= room.after_it_was_full() {
                break;
            }
            words -= words_of(block);
            becomes(block, Stays::InShort);
            in_short = older.max(room.in_short);
        }
    }
    let left = room.all.saturating_sub(words + in_short + taken);
    let whole: Vec<&Block> = blocks
        .iter()
        .filter(|one| stays(one) == Stays::Whole)
        .collect();
    let mut more: usize = whole.iter().map(|one| more_of(one)).sum();
    if more <= left {
        return;
    }
    for (nth, block) in whole.iter().enumerate() {
        let of_this = more_of(block);
        let is_the_last = nth + 1 == whole.len();
        if more <= left / 2 || is_the_last && of_this <= left {
            break;
        }
        more -= of_this;
        becomes(block, Stays::Words);
    }
}

/// A few exchanges in short, the oldest first: what they said, and how the
/// answer began. When there are too many for `room`, the answers of the oldest
/// go first and then their lines, so the newest are told best.
fn told_in_short(turns: &[&Turn], room: usize) -> String {
    const OF_THEIRS: usize = 220;
    const OF_AN_ANSWER: usize = 170;
    let mut left = room;
    let mut lines: Vec<String> = Vec::new();
    // Their lines are what a later question goes back to, so they come first.
    let theirs = |turn: &&&Turn| turn.role == "user";
    let mut has_room = vec![false; turns.len()];
    for of_them in [true, false] {
        for (at, turn) in turns.iter().enumerate().rev() {
            if theirs(&turn) != of_them {
                continue;
            }
            let long = if of_them { OF_THEIRS } else { OF_AN_ANSWER };
            let cost = weighs(&shorten(&in_one_line(&turn.text), long)) + 4;
            if cost > left {
                break;
            }
            left -= cost;
            has_room[at] = true;
        }
    }
    for (turn, _) in turns.iter().zip(&has_room).filter(|(_, has)| **has) {
        lines.push(match turn.role {
            "user" => t!(
                "reserved.they_said",
                text = shorten(&in_one_line(&turn.text), OF_THEIRS)
            ),
            _ => t!(
                "reserved.you_said",
                text = shorten(&in_one_line(&turn.text), OF_AN_ANSWER)
            ),
        });
    }
    lines.join("\n")
}

/// As much of a short version as weighs no more than `most`. First the oldest
/// answers go and then the oldest lines of theirs, one at a time.
fn without_the_oldest(text: &str, most: usize) -> String {
    let answer = t!("reserved.you_said", text = "");
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    while weighs(&lines.join("\n")) > most && lines.len() > 1 {
        let oldest = lines
            .iter()
            .position(|line| line.starts_with(answer.trim_end()));
        // The newest answers stay, whatever else has to go.
        let oldest = oldest.filter(|at| at * 2 < lines.len());
        lines.remove(oldest.unwrap_or(0));
    }
    lines.join("\n")
}

/// Without line breaks, so that one line of a list stays one line.
pub(super) fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ============================================================================
// Integration Points: The Chat for the Next Question
// ============================================================================

impl Assistant {
    /// Who answers the next question.
    pub(super) fn who_reads(&self) -> Reads {
        match self.has_tools_here() {
            true => Reads::Here,
            false => Reads::There,
        }
    }

    /// The chat as `reads` gets it, with what is older in front of it.
    /// `taken` is what stands in the same room besides.
    pub(super) fn chat_for(&self, reads: Reads, rules: &str, taken: usize) -> Vec<LlmChatMessage> {
        self.chat_with(reads, rules, taken, None)
    }

    /// Only the oldest `exchanges`, every line of them word for word, for
    /// whoever writes the short version. It ends where they end, so nothing is
    /// told that stays, and a model on this computer has read just that before.
    pub(super) fn chat_to_sum_up(
        &self,
        reads: Reads,
        rules: &str,
        taken: usize,
        exchanges: usize,
    ) -> Vec<LlmChatMessage> {
        self.chat_with(reads, rules, taken, Some(exchanges))
    }

    fn chat_with(
        &self,
        reads: Reads,
        rules: &str,
        taken: usize,
        only: Option<usize>,
    ) -> Vec<LlmChatMessage> {
        let room = self.room_for(reads, rules);
        let blocks = self.in_blocks(reads, &room);
        let older = match self.has_older(reads) {
            true => room.in_short.max(self.what_the_summary_weighs(reads)),
            false => 0,
        };
        share_out(&blocks, reads, &room, older, taken, only.is_some());
        let chat = self.in_blocks(reads, &room).into_iter();
        let chat = chat.take(only.unwrap_or(usize::MAX));
        self.the_older_part(reads, &room)
            .into_iter()
            .chain(chat.flat_map(|block| block.whole))
            .collect()
    }

    fn what_the_summary_weighs(&self, reads: Reads) -> usize {
        self.turns
            .iter()
            .filter(|turn| turn.role == "summary" && self.may_read(reads, turn))
            .map(|turn| weighs(&turn.text))
            .sum()
    }

    /// Everything older than the chat that is still there word for word.
    fn the_older_part(&self, reads: Reads, room: &Room) -> Option<LlmChatMessage> {
        let written: Vec<&str> = self
            .turns
            .iter()
            .filter(|turn| turn.role == "summary" && self.may_read(reads, turn))
            .map(|turn| turn.text.as_str())
            .collect();
        let mut text = written.join("\n");
        let gone: Vec<&Turn> = self
            .turns
            .iter()
            .filter(|turn| is_in_short(turn, reads) && self.may_read(reads, turn))
            .collect();
        let left = room.in_short.saturating_sub(weighs(&text));
        let told = told_in_short(&gone, left);
        if !told.is_empty() {
            text = match text.is_empty() {
                true => told,
                false => [text.as_str(), &told].join("\n"),
            };
        }
        // Even where nothing of it may be read, whoever answers knows that the
        // chat didn't begin here.
        match (text.is_empty(), self.has_older(reads)) {
            (true, false) => None,
            (true, true) => Some(super::with_tools::more_before_this()),
            (false, _) => Some(LlmChatMessage::new(
                "system",
                t!("reserved.older", text = text),
            )),
        }
    }

    /// Whether something of this chat isn't there word for word any more.
    fn has_older(&self, reads: Reads) -> bool {
        self.turns
            .iter()
            .any(|turn| turn.role == "summary" || is_in_short(turn, reads))
    }

    /// Many steps for one question fill the room up. First goes what older
    /// questions had found, then what the first steps of this one have shown.
    /// What was said stays.
    pub(super) fn give_way_to_steps(
        &self,
        reads: Reads,
        messages: &mut Vec<LlmChatMessage>,
        begins: &mut usize,
    ) {
        /// Results of this question that stay, however full it gets.
        const NEWEST: usize = 2;
        let rules = messages.first().map_or("", |first| first.content.as_str());
        let room = self.room_for(reads, rules);
        let all = |messages: &[LlmChatMessage]| messages[1..].iter().map(weight).sum::<usize>();
        if all(messages) <= room.all {
            return;
        }
        let taken: usize = messages[*begins..].iter().map(weight).sum();
        let chat = self.chat_for(reads, rules, taken);
        let before = std::mem::replace(begins, 1 + chat.len());
        messages.splice(1..before, chat);
        let results: Vec<usize> = (*begins..messages.len())
            .filter(|at| messages[*at].role == "tool")
            .collect();
        for at in &results[..results.len().saturating_sub(NEWEST)] {
            if all(messages) <= room.all * 4 / 5 {
                return;
            }
            messages[*at].content = t!("tools.let_go_of").to_string();
        }
    }

    // ============================================================================
    // Integration Points: The Short Version
    // ============================================================================

    /// What a summary costs in the cloud is only spent without a question when
    /// they don't want to be asked each time.
    pub(super) fn may_sum_up(&self, reads: Reads) -> bool {
        let asks_first = self.brain.thinks_there() && self.brain.waits_for_a_yes();
        reads == Reads::Here || !asks_first
    }

    /// Whether the short version should be written in the next moment that
    /// nobody waits for an answer, because the chat is nearly full.
    pub fn has_a_chat_to_write_down(&self) -> bool {
        self.may_sum_up(self.who_reads()) && self.old_enough_to_sum_up().is_some()
    }

    /// Has the short version written now, if lines would leave the chat with the
    /// next answer and nobody has told them in short yet. They see what they are
    /// waiting for.
    pub(super) fn writes_down_before_it_leaves(&mut self, progress: OnProgress) {
        let reads = self.who_reads();
        let room = self.room_for(reads, &self.who_he_is());
        let words: usize = self
            .in_blocks(reads, &room)
            .iter()
            .flat_map(|block| block.words.iter().map(weight))
            .sum();
        if words <= room.chat || !self.may_sum_up(reads) {
            return;
        }
        progress(Progress::Doing(t!("reserved.writing_it_down").into()));
        let began = std::time::Instant::now();
        self.sum_up_long_chat();
        let took = began.elapsed().as_secs();
        self.log(
            "INFO",
            &format!("the chat was told in short first, {took} s"),
        );
    }

    /// What the model should tell in short now, or none.
    ///
    /// That is before they have to leave, so that the short version is ready
    /// by then. It counts for whoever answers in this chat.
    pub(super) fn old_enough_to_sum_up(&self) -> Option<Oldest> {
        let reads = self.who_reads();
        let room = self.room_for(reads, &self.who_he_is());
        let blocks = self.in_blocks(reads, &room);
        let words_of = |block: &Block| block.words.iter().map(weight).sum::<usize>();
        let mut words: usize = blocks.iter().map(words_of).sum();
        let gone = self.turns.iter().any(|turn| is_in_short(turn, reads));
        if words <= room.soon_full() && !gone {
            return None;
        }
        let mut stay = blocks.len();
        for block in &blocks[..blocks.len().saturating_sub(1)] {
            if words <= room.after_it_was_full() {
                break;
            }
            words -= words_of(block);
            stay -= 1;
        }
        let kept: usize = blocks[blocks.len() - stay..]
            .iter()
            .map(|block| block.turns.len())
            .sum();
        // A question that isn't answered yet stands after the last block.
        let open = usize::from(self.turns.last().is_some_and(|turn| turn.role == "user"));
        let old = self.turns.len().saturating_sub(kept + open);
        // Nothing but the short version from before is nothing new.
        let is_new = self.turns[..old].iter().any(|turn| turn.role != "summary");
        is_new.then_some(Oldest {
            turns: old,
            exchanges: blocks.len() - stay,
        })
    }

    /// The lines that leave, for whoever fills in his own side of them.
    pub(super) fn form_to_fill_in(&self, reads: Reads, rules: &str, old: &Oldest) -> Form {
        let room = self.room_for(reads, rules);
        let blocks = self.in_blocks(reads, &room);
        let said = |block: &Block, theirs: bool| {
            let some = block.words.iter().filter(|m| (m.role == "user") == theirs);
            let all: Vec<&str> = some.map(|m| m.content.as_str()).collect();
            in_one_line(&all.join(" "))
        };
        let lines = blocks[..old.exchanges.min(blocks.len())].iter();
        Form::new(lines.map(|block| (said(block, true), said(block, false))))
    }

    /// The whole short version: what stood there before, lines that nobody could
    /// write down when they left, and now these.
    ///
    /// It may grow to a quarter of the room, and pages give way to it. After
    /// that the oldest answers go from it, and later the oldest lines. All of it
    /// can still be looked up word for word.
    pub(super) fn under_what_was_written(&self, reads: Reads, rules: &str, now: &str) -> String {
        let room = self.room_for(reads, rules);
        let written = self
            .turns
            .iter()
            .filter(|turn| turn.role == "summary" && self.may_read(reads, turn))
            .map(|turn| turn.text.as_str());
        let mut all: Vec<String> = written.map(str::to_string).collect();
        let loose = self.turns.iter().filter(|turn| is_in_short(turn, reads));
        let loose: Vec<&Turn> = loose.filter(|turn| self.may_read(reads, turn)).collect();
        all.push(told_in_short(&loose, room.in_short));
        all.push(now.to_string());
        all.retain(|one| !one.is_empty());
        without_the_oldest(&all.join("\n"), room.all / 4)
    }
}

/// The oldest of a chat, which has to leave next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Oldest {
    /// So many turns from the beginning, with a short version among them.
    pub(super) turns: usize,
    /// So many questions with their answers that are there word for word.
    pub(super) exchanges: usize,
}

/// Whether this line is only there in short.
fn is_in_short(turn: &Turn, reads: Reads) -> bool {
    turn.role != "summary" && turn.kept.of(reads) == Stays::InShort
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_has_its_place_in_every_room() {
        for all in [1_500, 8_000, 25_000, 100_000] {
            let room = Room::of(all);
            assert!(room.chat >= 900, "{all}: {room:?}");
            assert!(room.chat + room.in_short < all, "{all}: {room:?}");
            assert!(room.after_it_was_full() < room.soon_full());
            assert!(room.soon_full() < room.chat);
        }
        // A bigger one has more of each.
        assert!(Room::of(30_000).chat > Room::of(8_000).chat);
        assert!(Room::of(30_000).in_short > Room::of(8_000).in_short);
        // Even with next to nothing it doesn't share out more than there is.
        assert!(Room::of(300).chat <= 300);
    }
}

// END OF FILE
