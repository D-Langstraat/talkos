// ============================================================================
// File: talkos-core/src/core/assistant/read_here.rs
// Module: Assistant, what a model gets to read of a chat
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Puts the chat together in the letters that a model reads, block by block. A
// block is one question with everything that came of it.
//
// - Without a graphics card reading is most of the wait: about a second for
//   sixty small pieces of a word. The model keeps what it has read, as long as
//   the next question begins with the very same letters. So a block stays the
//   way it was put to it, and nothing in front of it changes.
// - What goes and what stays is decided in `reserved.rs`. Here is only what
//   there is to choose from: a block with its pages and files, or its words.
// ============================================================================

use super::brain::weighs;
use super::engine::{tokens, Assistant, Turn};
use super::reserved::{Reads, Room, Stays};
use super::with_tools::{does_something, Used, PICTURES_AGAIN};
use crate::core::ai_router::{LlmChatMessage, LlmRequest, Tool, ToolCall};
use crate::core::calc::typed;
use crate::core::text::shorten;
use crate::t;
use serde_json::{json, Value};

/// Letters of a result that go along when the model here takes over from the
/// cloud in the middle of a job.
const OF_A_RESULT: usize = 2_600;
/// The end mostly says how it went.
const OF_ITS_END: usize = 700;

/// A question with all that came of it, in the letters that the model read and
/// wrote.
#[derive(Default)]
pub(super) struct AsRead {
    pub(super) messages: Vec<LlmChatMessage>,
    /// What of it stood in the window as the answer.
    pub(super) says: String,
}

impl AsRead {
    pub(super) fn has(&self, low: &str) -> bool {
        let mut all = self.messages.iter();
        all.any(|one| one.content.to_lowercase().contains(low) || one.as_it_came_has(low))
    }

    /// Everything up to the answer, and whether that answer is what they saw.
    fn before(&self, answer: &Turn) -> (Vec<LlmChatMessage>, bool) {
        let mut messages = self.messages.clone();
        let ends = messages.last();
        if !ends.is_some_and(|last| last.role == "assistant" && last.calls.is_empty()) {
            return (messages, false);
        }
        let seen = answer.text.starts_with(&self.says);
        if !seen {
            messages.pop();
        }
        (messages, seen)
    }
}

/// A question and its answer.
pub(super) struct Block<'a> {
    pub(super) turns: Vec<&'a Turn>,
    /// With pages, files and results.
    pub(super) whole: Vec<LlmChatMessage>,
    /// Only what was said and done.
    pub(super) words: Vec<LlmChatMessage>,
}

trait AsItCame {
    fn as_it_came_has(&self, low: &str) -> bool;
}

impl AsItCame for LlmChatMessage {
    fn as_it_came_has(&self, low: &str) -> bool {
        let own = self.as_it_came.iter().filter_map(Value::as_str);
        own.into_iter().any(|one| one.to_lowercase().contains(low))
    }
}

/// So many letters of this text weigh as much as this many of plain words. Of
/// a table with figures that is far less, as each digit is read by itself.
fn as_light_as(letters: usize, text: &str) -> usize {
    const IN_A_PIECE: usize = 4;
    let long = text.chars().count();
    let pieces = weighs(text).max(1);
    letters.min(letters * long / (IN_A_PIECE * pieces))
}

/// Beginning and end of something long, and how much is missing between them.
pub(super) fn cut(text: String) -> String {
    let long = text.chars().count();
    let most = as_light_as(OF_A_RESULT, &text).max(2 * OF_ITS_END);
    if long <= most {
        return text;
    }
    let first: String = text.chars().take(most - OF_ITS_END).collect();
    let last: String = text.chars().skip(long - OF_ITS_END).collect();
    let gone = t!("tools.letters_left_out", count = long - most);
    [first.as_str(), &gone, &last].join("\n")
}

/// `statistics` with the names of its figures left out. Whoever calls it with
/// too few is told what that kind needs.
pub(super) fn inputs_of_statistics() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": typed::kinds() },
            "with": { "type": "object", "description": t!("tools.the_figures_here") },
        },
        "required": ["kind", "with"],
    })
}

/// Its figures beside the kind, where the calculator looks for them.
pub(super) fn figures_side_by_side(input: &Value) -> Value {
    let mut all = input.clone();
    let within = match &input["with"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| by_name(text)),
        other => other.clone(),
    };
    if let (Some(all), Value::Object(within)) = (all.as_object_mut(), within) {
        for (name, value) in within {
            match value {
                Value::Object(sample) => {
                    let is_second = ["2", "two", "second"].iter().any(|two| name.contains(two));
                    let of = if is_second { "2" } else { "" };
                    all.extend(sample.into_iter().map(|(n, v)| (n + of, v)));
                }
                value => {
                    all.insert(name, value);
                }
            }
        }
        by_their_own_names(all);
    }
    all
}

/// What books and other programs call them, and what they are here.
const ALSO_CALLED: &[(&str, &[&str])] = &[
    ("n", &["n1", "size"]),
    ("mean", &["mean1", "average"]),
    ("sd", &["s", "sd1", "s1", "std", "stdev", "std_dev"]),
    ("sd2", &["s2", "std2", "stdev2", "std_dev2"]),
    ("claimed", &["mu", "mu0", "claimed_mean"]),
];
const SIDES: &[(&str, &[&str])] = &[
    ("more", &["greater", "larger", "above", "right", "upper"]),
    ("less", &["smaller", "lower", "below", "left"]),
    ("both", &["two-sided", "two_sided", "either", "two"]),
];

fn by_their_own_names(all: &mut serde_json::Map<String, Value>) {
    for (name, others) in ALSO_CALLED {
        if !all.contains_key(*name) {
            if let Some(value) = others.iter().find_map(|other| all.remove(*other)) {
                all.insert((*name).to_string(), value);
            }
        }
    }
    if let Some(side) = all.get_mut("side") {
        let said = side.as_str().unwrap_or_default().to_lowercase();
        let known = SIDES
            .iter()
            .find(|(_, words)| words.contains(&said.as_str()));
        if let Some((name, _)) = known {
            *side = json!(name);
        }
    }
}

/// `values: [12, 15], confidence: 95`, the way a small model writes it.
fn by_name(text: &str) -> Value {
    let mut all = serde_json::Map::new();
    let mut name = None;
    let mut keep = |name: Option<String>, value: &str| {
        if let Some(name) = name {
            all.insert(name, one_value(value));
        }
    };
    let mut begins = 0;
    for (at, sign) in text.char_indices().filter(|(_, c)| [':', '='].contains(c)) {
        let before = text[begins..at].trim_end_matches(['"', '\'', ' ']);
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let named = before.trim_end_matches(word);
        let is = &before[named.len()..];
        if !is.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        keep(name.take(), named);
        name = Some(is.to_string());
        begins = at + sign.len_utf8();
    }
    keep(name, &text[begins..]);
    Value::Object(all)
}

fn one_value(text: &str) -> Value {
    let text = text.trim_matches(|c: char| c.is_whitespace() || "{},;".contains(c));
    let read = |text: &str| serde_json::from_str::<Value>(text).ok();
    let row = || read(&["[", text, "]"].concat()).filter(|_| text.contains(','));
    let word = || json!(text.trim_matches(['"', '\'']));
    read(text).or_else(row).unwrap_or_else(word)
}

/// About as many pieces of words as this message has for a model.
pub(super) fn weight(message: &LlmChatMessage) -> usize {
    const AROUND: usize = 8;
    let own: usize = match message.as_it_came.first().and_then(Value::as_str) {
        Some(own) => weighs(own),
        None => {
            let calls = message.calls.iter();
            let calls: usize = calls.map(|call| weighs(&call.input.to_string())).sum();
            weighs(&message.content) + calls
        }
    };
    const A_PICTURE: usize = 700;
    own + AROUND + A_PICTURE * message.pictures.len()
}

/// The rules and the skills are plain English and JSON, which weigh less than
/// what is counted for a text that nobody knows.
fn weight_of_the_beginning(rules: &str, tools: &[Tool]) -> usize {
    const FROM_THE_SERVICE: usize = 300;
    let each = tools.iter().map(|tool| {
        tokens(&tool.purpose) + tokens(&tool.inputs.to_string()) + tokens(&tool.name) + 20
    });
    tokens(rules) + each.sum::<usize>() + FROM_THE_SERVICE
}

impl Turn {
    fn in_words(&self) -> LlmChatMessage {
        LlmChatMessage::new(self.role, self.text.clone())
    }

    /// Its words, and before them in short what was called to do it. Without
    /// that a model learns from the chat that saying "Created it" is all there
    /// is to it.
    ///
    /// Of a line that weighs more than `most` the beginning and the end stay.
    fn in_few_words(&self, most: usize) -> Vec<LlmChatMessage> {
        let did = self.things.used.iter().enumerate();
        let did = did.filter(|(_, one)| one.went_well && does_something(&one.name));
        let calls = did.flat_map(|(nth, one)| {
            let call = ToolCall {
                id: format!("call_{}_{nth}", self.at),
                name: one.name.clone(),
                input: in_short(&one.input),
            };
            [
                LlmChatMessage {
                    calls: vec![call.clone()],
                    ..LlmChatMessage::new("assistant", "")
                },
                LlmChatMessage::result(call, t!("goes_along.it_did").to_string()),
            ]
        });
        let said = LlmChatMessage::new(self.role, both_ends(&self.text, most));
        calls.chain([said]).collect()
    }
}

/// Beginning and end of a text that weighs more than `most`, and else all of it.
fn both_ends(text: &str, most: usize) -> String {
    let weighs = weighs(text);
    if weighs <= most {
        return text.to_string();
    }
    let long = text.chars().count();
    let half = long * most / weighs / 2;
    let first: String = text.chars().take(half).collect();
    let last: String = text.chars().skip(long - half).collect();
    let gone = t!("tools.letters_left_out", count = long - 2 * half);
    [first.as_str(), &gone, &last].join("\n")
}

/// What went into a skill, with the beginning of each longer text.
fn in_short(input: &Value) -> Value {
    const OF_A_TEXT: usize = 160;
    match input {
        Value::Object(all) => {
            let short = |(name, one): (&String, &Value)| (name.clone(), in_short(one));
            all.iter().map(short).collect()
        }
        Value::String(text) => json!(shorten(text, OF_A_TEXT)),
        other => other.clone(),
    }
}

impl Assistant {
    /// What every question begins with, for the model to read before anybody
    /// asks one.
    pub(super) fn opening_with_tools(&self) -> LlmRequest {
        let task = super::brain::Task::Chat;
        LlmRequest {
            tools: self.tools(),
            ..self.brain.opening(task, self.who_he_is())
        }
    }

    /// The room that `reads` has beside the rules and its answer.
    pub(super) fn room_for(&self, reads: Reads, rules: &str) -> Room {
        Room::of(match reads {
            Reads::Here => {
                let beginning = weight_of_the_beginning(rules, &self.tools());
                self.brain.prompt_budget().saturating_sub(beginning)
            }
            Reads::There => self.brain.chat_budget().saturating_sub(tokens(rules)),
        })
    }

    /// Each question with its answer, the oldest first. What is only told in
    /// short by now isn't among them.
    pub(super) fn in_blocks(&self, reads: Reads, room: &Room) -> Vec<Block<'_>> {
        let mut said: Vec<&Turn> = self.turns.iter().collect();
        said.pop_if(|turn| turn.role == "user");
        said.retain(|turn| turn.role != "summary" && turn.kept.of(reads) != Stays::InShort);
        let mut blocks: Vec<Block> = Vec::new();
        let mut pictures = match reads {
            Reads::Here => 1,
            Reads::There => PICTURES_AGAIN,
        };
        let mut kept_back = false;
        while let Some(answer) = said.pop() {
            let question = match answer.role {
                "assistant" => said.pop_if(|turn| turn.role == "user"),
                _ => None,
            };
            let turns: Vec<&Turn> = question.into_iter().chain([answer]).collect();
            // What has to stay here is told apart once, however long it was.
            let may = |turn: &&&Turn| self.may_read(reads, turn);
            if !turns.iter().any(|turn| may(&turn)) {
                let note = || LlmChatMessage::new("system", t!("tools.kept_back"));
                let once = || match kept_back {
                    true => Vec::new(),
                    false => vec![note()],
                };
                let (whole, words) = (once(), once());
                kept_back = true;
                blocks.push(Block {
                    turns,
                    whole,
                    words,
                });
                continue;
            }
            kept_back = false;
            let readable = turns.iter().filter(may);
            let words: Vec<LlmChatMessage> = readable
                .flat_map(|turn| turn.in_few_words(room.one_line()))
                .collect();
            let whole = match (answer.kept.of(reads), reads) {
                (Stays::Words, _) => words.clone(),
                (_, Reads::Here) => self.whole(question, answer, &mut pictures),
                (_, Reads::There) => {
                    let newest = turns.iter().rev().filter(may);
                    let mut all: Vec<Vec<LlmChatMessage>> = newest
                        .map(|turn| self.as_it_was(turn, &mut pictures))
                        .collect();
                    all.reverse();
                    all.concat()
                }
            };
            blocks.push(Block {
                turns,
                whole,
                words,
            });
        }
        blocks.reverse();
        blocks
    }

    /// Whether `reads` may see this. A model on this computer sees everything.
    pub(super) fn may_read(&self, reads: Reads, turn: &Turn) -> bool {
        let stays = turn.private || turn.stayed && !self.brain.share_personal;
        reads == Reads::Here || !stays
    }

    fn whole(
        &self,
        question: Option<&Turn>,
        answer: &Turn,
        pictures: &mut usize,
    ) -> Vec<LlmChatMessage> {
        if let Some(read) = question.and_then(|question| question.as_read.as_ref()) {
            let (mut messages, seen) = read.before(answer);
            if !seen {
                messages.push(answer.in_words());
            }
            messages.extend(self.note_under(answer));
            return messages;
        }
        let newest = self.as_it_was(answer, pictures);
        let first = question.map(|question| self.as_it_was(question, pictures));
        first.into_iter().flatten().chain(newest).collect()
    }

    /// What they know about them that doesn't stand in this chat already.
    pub(super) fn not_told_yet(&self, known: &str) -> String {
        let read = || {
            self.turns
                .iter()
                .filter(|turn| turn.kept.of(Reads::Here) == Stays::Whole)
        };
        let told = |line: &str| {
            let mut all = read().filter_map(|turn| turn.as_read.as_ref());
            all.any(|one| one.messages.iter().any(|m| m.content.contains(line)))
        };
        let new: Vec<&str> = known.lines().filter(|line| !told(line)).collect();
        new.join("\n")
    }

    /// Keep the exchange as it was, for the next question to go on from.
    pub(super) fn keep_as_read(&mut self, messages: &[LlmChatMessage], says: &str) {
        // A picture would be looked at again with every question.
        if messages.iter().any(|one| !one.pictures.is_empty()) {
            return;
        }
        if let Some(turn) = self.turns.last_mut().filter(|turn| turn.role == "user") {
            turn.as_read = Some(AsRead {
                messages: messages.to_vec(),
                says: says.to_string(),
            });
        }
    }
}

/// The same thing once more, with nothing in between.
pub(super) fn is_the_same_again(used: &[Used], name: &str, input: &Value) -> bool {
    let last = used.last();
    last.is_some_and(|last| last.name == name && last.input == *input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_result_keeps_both_ends() {
        let long = ["first ", &"x".repeat(9_000), " last"].concat();
        let short = cut(long);
        assert!(short.starts_with("first ") && short.ends_with(" last"));
        assert!(short.chars().count() < OF_A_RESULT + 80);
        assert_eq!(cut("all of it".into()), "all of it");
    }

    #[test]
    fn figures_come_out_of_their_box() {
        let flat = figures_side_by_side(&json!({ "kind": "describe", "with": { "values": [1] } }));
        assert_eq!(flat["values"], json!([1]));
        let text = json!({ "kind": "describe", "with": "{\"values\": [1]}" });
        assert_eq!(figures_side_by_side(&text)["values"], json!([1]));
        let by_name = |with: &str| figures_side_by_side(&json!({ "with": with }));
        let flat = by_name("values: [12, 15.5, -3], confidence: 95");
        assert_eq!(flat["values"], json!([12, 15.5, -3]));
        assert_eq!(flat["confidence"], json!(95));
        let flat = by_name("{'count': 2, of: 5, how: at_least}");
        assert_eq!(flat["count"], json!(2));
        assert_eq!(flat["of"], json!(5));
        assert_eq!(flat["how"], json!("at_least"));
        assert_eq!(by_name("values = 4, 5, 9\n")["values"], json!([4, 5, 9]));
        // A sample in a box of its own, and what a book calls its figures.
        let flat = figures_side_by_side(&json!({ "kind": "two_means", "with": {
            "sample one": { "n": 9, "mean": 4.5, "s": 2 },
            "sample two": { "n": 8, "mean": 3, "s": 1.5 },
            "side": "greater",
        } }));
        let is = json!({
            "kind": "two_means", "n": 9, "mean": 4.5, "sd": 2, "n2": 8, "mean2": 3, "sd2": 1.5,
            "side": "more", "with": flat["with"],
        });
        assert_eq!(flat, is);
        for nothing in ["", "12, 15", ": 3", "[1, 2"] {
            assert_eq!(by_name(nothing), json!({ "with": nothing }), "{nothing}");
        }
    }
}

// END OF FILE
