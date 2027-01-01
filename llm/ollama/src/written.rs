//! A chat with tools, written out the way a Qwen model learned it, and the
//! calls that it writes in return.
//!
//! The rules come first, guardrails on top, and the tools stand behind them.
//! All of that is the same from line to line, so the model reads it once.
//!
//! What the model wrote itself goes back letter for letter. It has that in
//! its memory already, and with one letter changed it would read all of the
//! chat again.

use std::io;

use serde::Serialize;
use serde_json::ser::Formatter;
use serde_json::{json, Map, Value};

use talkos_core::core::ai_router::sent::{Is, Part};
use talkos_core::core::ai_router::{LlmChatMessage, Tool, ToolCall};

pub(crate) const END: &str = "<|im_end|>";

/// How an answer begins when the model is not to think out loud first.
pub(crate) const ANSWER: &str = "<|im_start|>assistant\n<think>\n\n</think>\n\n";

/// How it begins when the model thinks first, and where the thoughts end.
pub(crate) const THINKS: &str = "<|im_start|>assistant\n<think>\n";
const OPENS: &str = "<think>\n";
pub(crate) const THOUGHT: &str = "</think>";

/// What it was taught with, word for word. It isn't read by any person.
const BEFORE: &str = "# Tools\n\nYou have access to the following functions:\n\n<tools>";
const AFTER: &str = "\n</tools>\n\nIf you choose to call a function ONLY reply in the following \
format with NO suffix:\n\n<tool_call>\n<function=example_function_name>\n\
<parameter=example_parameter_1>\nvalue_1\n</parameter>\n<parameter=example_parameter_2>\n\
This is the value for the second parameter\nthat can span\nmultiple lines\n</parameter>\n\
</function>\n</tool_call>\n\n<IMPORTANT>\nReminder:\n\
- Function calls MUST follow the specified format: an inner <function=...></function> block must \
be nested within <tool_call></tool_call> XML tags\n\
- Required parameters MUST be specified\n\
- You may provide optional reasoning for your function call in natural language BEFORE the \
function call, but NOT after\n\
- If there is no function call available, answer the question like normal with your current \
knowledge and do not tell the user about function calls\n</IMPORTANT>";

const CALL: &str = "<tool_call>";
/// How every call begins, up to the name of the skill.
pub(crate) const A_CALL: &str = "<tool_call>\n<function=";
const FUNCTION: &str = "<function=";
const PARAMETER: &str = "<parameter=";

/// Everything the model reads, in pieces that stand one behind the other: the
/// rules, the tools, and each message.
pub(crate) fn written(messages: &[LlmChatMessage], tools: &[Tool]) -> Vec<Part> {
    let has_rules = messages.first().is_some_and(|m| m.role == "system");
    let (rules, rest) = messages.split_at(usize::from(has_rules));
    let rules = rules.first().map_or("", |m| m.content.as_str());
    let mut parts = Vec::new();
    if has_rules || !tools.is_empty() {
        let rules = format!("<|im_start|>system\n{}", harmless(rules));
        parts.push(Part::new(Is::Rules, rules));
        if !tools.is_empty() {
            let gap = if has_rules { "\n\n" } else { "" };
            parts.push(Part::new(Is::Tools, [gap, &described(tools)].concat()));
        }
        if let Some(last) = parts.last_mut() {
            last.text.push_str(&format!("{END}\n"));
        }
    }
    let mut at = 0;
    while let Some(message) = rest.get(at) {
        let is = Is::Message(at + usize::from(has_rules));
        let mut all = String::new();
        at += 1;
        match message.role.as_str() {
            "assistant" => {
                let says = said(message);
                // Thoughts are only for the answer that they led to.
                let is_old = rest[at..].iter().any(|m| m.role == "user");
                let own = says
                    .strip_prefix(OPENS)
                    .and_then(|own| own.split_once(THOUGHT));
                match own {
                    Some((_, after)) if is_old => {
                        all.push_str(&format!("{ANSWER}{}{END}\n", after.trim_start()))
                    }
                    Some(_) => all.push_str(&format!("<|im_start|>assistant\n{says}{END}\n")),
                    None => all.push_str(&format!("{ANSWER}{says}{END}\n")),
                }
            }
            // All that came of one round stands together.
            "tool" => {
                let more = rest[at..].iter().take_while(|m| m.role == "tool");
                let came: Vec<String> = std::iter::once(message).chain(more).map(result).collect();
                at += came.len() - 1;
                let came = came.join("\n");
                all.push_str(&format!("<|im_start|>user\n{came}{END}\n"));
            }
            role => {
                let text = harmless(&message.content);
                all.push_str(&format!("<|im_start|>{role}\n{text}{END}\n"));
            }
        }
        parts.push(Part::new(is, all));
    }
    parts
}

/// All of it, in one piece.
pub(crate) fn joined(parts: &[Part]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

/// Only what is the same from line to line.
pub(crate) fn beginning(parts: &[Part]) -> String {
    let fixed = |part: &&Part| matches!(part.is, Is::Rules | Is::Tools);
    let fixed = parts.iter().take_while(fixed);
    fixed.map(|part| part.text.as_str()).collect()
}

/// Nothing that was read can end a message early or pose as another one.
fn harmless(text: &str) -> String {
    text.replace("<|", "< |")
}

fn result(message: &LlmChatMessage) -> String {
    let text = harmless(&message.content).replace("</tool_response", "< /tool_response");
    format!("<tool_response>\n{text}\n</tool_response>")
}

fn said(message: &LlmChatMessage) -> String {
    if let Some(Value::String(own)) = message.as_it_came.first() {
        return harmless(own);
    }
    let calls: Vec<String> = message.calls.iter().map(called).collect();
    let text = harmless(&message.content);
    match (text.is_empty(), calls.is_empty()) {
        (_, true) => text,
        (true, false) => calls.join("\n"),
        (false, false) => [text.as_str(), "\n\n", &calls.join("\n")].concat(),
    }
}

fn called(call: &ToolCall) -> String {
    let inputs = call.input.as_object().into_iter().flatten();
    let inputs: String = inputs
        .map(|(name, value)| {
            let value = match value {
                Value::String(text) => harmless(text),
                other => harmless(&other.to_string()),
            };
            format!("{PARAMETER}{name}>\n{value}\n</parameter>\n")
        })
        .collect();
    format!(
        "{CALL}\n{FUNCTION}{}>\n{inputs}</function>\n</tool_call>",
        call.name
    )
}

fn described(tools: &[Tool]) -> String {
    let mut all = BEFORE.to_string();
    for tool in tools {
        let one = json!({ "type": "function", "function": {
            "name": tool.name, "description": tool.purpose, "parameters": tool.inputs,
        }});
        all.push('\n');
        all.push_str(&spaced(&one));
    }
    all + AFTER
}

/// JSON with a space after each comma and colon, as the model has always seen
/// it.
fn spaced(value: &Value) -> String {
    struct Spaced;
    impl Formatter for Spaced {
        fn begin_array_value<W: ?Sized + io::Write>(
            &mut self,
            to: &mut W,
            first: bool,
        ) -> io::Result<()> {
            to.write_all(if first { b"" } else { b", " })
        }
        fn begin_object_key<W: ?Sized + io::Write>(
            &mut self,
            to: &mut W,
            first: bool,
        ) -> io::Result<()> {
            to.write_all(if first { b"" } else { b", " })
        }
        fn begin_object_value<W: ?Sized + io::Write>(&mut self, to: &mut W) -> io::Result<()> {
            to.write_all(b": ")
        }
    }
    let mut out = Vec::new();
    let mut to = serde_json::Serializer::with_formatter(&mut out, Spaced);
    match value.serialize(&mut to) {
        Ok(()) => String::from_utf8_lossy(&out).into_owned(),
        Err(_) => value.to_string(),
    }
}

/// What the model writes, as it comes. A call is for the program, so nobody
/// sees one being written.
#[derive(Default)]
pub(crate) struct Coming {
    pub(crate) raw: String,
    shown: usize,
    /// Still thinking, and what it thought.
    pub(crate) thinks: bool,
    pub(crate) thoughts: String,
}

impl Coming {
    /// The next words that are there to be read.
    pub(crate) fn add(&mut self, piece: &str) -> &str {
        if self.thinks {
            self.thoughts.push_str(piece);
            return "";
        }
        self.raw.push_str(piece);
        let until = match call_at(&self.raw) {
            Some(at) => at,
            None => self.raw.len() - half_a_mark(&self.raw),
        };
        self.up_to(until)
    }

    /// What looked like a call and was none.
    pub(crate) fn rest(&mut self) -> &str {
        self.up_to(call_at(&self.raw).unwrap_or(self.raw.len()))
    }

    fn up_to(&mut self, until: usize) -> &str {
        let from = self.shown.min(until);
        self.shown = self.shown.max(until);
        &self.raw[from..until]
    }

    /// It writes the same few lines over and over, and would until its room is
    /// full.
    pub(crate) fn goes_round(&self) -> bool {
        const LONGEST: usize = 12;
        const ENOUGH: usize = 40;
        let mut lines: Vec<&str> = self.raw.lines().collect();
        lines.pop_if(|_| !self.raw.ends_with('\n'));
        (1..=LONGEST).any(|size| {
            // One line that stands there a few times can be a form to fill in.
            let times = if size == 1 { 8 } else { 4 };
            let Some(from) = lines.len().checked_sub(size * times) else {
                return false;
            };
            let mut rounds = lines[from..].chunks(size);
            let first = rounds.next().unwrap_or_default();
            first.iter().map(|line| line.len()).sum::<usize>() >= ENOUGH
                && rounds.all(|round| round == first)
        })
    }

    pub(crate) fn text(&self) -> &str {
        &self.raw[..call_at(&self.raw).unwrap_or(self.raw.len())]
    }

    pub(crate) fn calls(&self, tools: &[Tool]) -> Vec<ToolCall> {
        let mut calls = Vec::new();
        let mut rest = &self.raw[call_at(&self.raw).unwrap_or(self.raw.len())..];
        while let Some((_, after)) = rest.split_once(FUNCTION) {
            let Some((name, after)) = after.split_once('>') else {
                break;
            };
            let name = name.trim();
            let tool = tools.iter().find(|tool| tool.name == name);
            let (input, left) = inputs(after, tool);
            calls.push(ToolCall {
                id: format!("call_{}", calls.len()),
                name: name.to_string(),
                input,
            });
            rest = left;
        }
        calls
    }
}

fn call_at(text: &str) -> Option<usize> {
    let marks = [CALL, FUNCTION].into_iter();
    marks.filter_map(|mark| text.find(mark)).min()
}

/// How much of the end may be the beginning of a call.
fn half_a_mark(text: &str) -> usize {
    let ends = |mark: &str| {
        (1..mark.len())
            .rev()
            .find(|long| text.ends_with(&mark[..*long]))
    };
    let longest = [CALL, FUNCTION].into_iter().filter_map(ends).max();
    longest.unwrap_or(0)
}

/// What goes into a call, and what stands behind it. One that was cut off in
/// the middle has nothing in it: half a file or half a command would be worse.
fn inputs<'a>(text: &'a str, tool: Option<&Tool>) -> (Value, &'a str) {
    let mut all = Map::new();
    let mut rest = text;
    loop {
        let next = rest.trim_start();
        if let Some(after) = next.strip_prefix("</function>") {
            return (Value::Object(all), after);
        }
        let one = next
            .strip_prefix(PARAMETER)
            .and_then(|next| next.split_once('>'))
            .and_then(|(name, next)| Some((name.trim(), next.split_once("</parameter>")?)));
        let Some((name, (value, after))) = one else {
            return (json!({}), rest);
        };
        let value = value.strip_prefix('\n').unwrap_or(value);
        let value = value.strip_suffix('\n').unwrap_or(value);
        let kind = tool.map_or(&Value::Null, |t| &t.inputs["properties"][name]["type"]);
        all.insert(name.to_string(), as_wanted(value, kind.as_str()));
        rest = after;
    }
}

fn as_wanted(value: &str, kind: Option<&str>) -> Value {
    let text = || Value::String(value.to_string());
    match kind {
        None | Some("string") => text(),
        Some("boolean") => json!(value.trim().eq_ignore_ascii_case("true")),
        Some(_) => serde_json::from_str(value.trim()).unwrap_or_else(|_| text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Vec<Tool> {
        vec![Tool {
            name: "note".into(),
            purpose: "Writes \"it\" down.".into(),
            inputs: json!({ "type": "object", "properties": {
                "text": { "type": "string" },
                "lines": { "type": "array", "items": { "type": "string" } },
                "all": { "type": "boolean" },
            }}),
        }]
    }

    #[test]
    fn a_call_is_read_and_nobody_sees_it_being_written() {
        let raw = "Let me see.\n\n<tool_call>\n<function=note>\n<parameter=text>\n12\n\nand <b>\n\
                   </parameter>\n<parameter=lines>\n[\"a\", \"b\"]\n</parameter>\n<parameter=all>\n\
                   True\n</parameter>\n</function>\n</tool_call>\n<tool_call>\n<function=note>\n\
                   </function>\n</tool_call>";
        let mut coming = Coming::default();
        let mut seen = String::new();
        for letter in raw.chars() {
            seen.push_str(coming.add(&letter.to_string()));
        }
        seen.push_str(coming.rest());
        assert_eq!(seen, "Let me see.\n\n");
        assert_eq!(coming.text(), seen);
        let calls = coming.calls(&tools());
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].input["text"], "12\n\nand <b>");
        assert_eq!(calls[0].input["lines"], json!(["a", "b"]));
        assert_eq!(calls[0].input["all"], json!(true));
        assert_eq!(calls[1].input, json!({}));
    }

    #[test]
    fn half_a_call_has_nothing_in_it() {
        let mut coming = Coming::default();
        coming.add("<tool_call>\n<function=note>\n<parameter=text>\nrm -r /home/me/ol");
        let calls = coming.calls(&tools());
        assert_eq!((calls.len(), &calls[0].input), (1, &json!({})));
    }

    #[test]
    fn the_same_lines_again_and_again_are_noticed() {
        let mut coming = Coming::default();
        for nth in 0..40 {
            coming.add(&format!("{nth}, a line of a table with something in it\n"));
        }
        assert!(!coming.goes_round());
        for nth in 0..8 {
            assert!(!coming.goes_round(), "{nth}");
            coming.add(["March 7, Paper Boat, 65.43\n", "May 9, Paper Boat, 53.17\n"][nth % 2]);
        }
        assert!(coming.goes_round());
    }

    #[test]
    fn a_smaller_sign_is_no_call() {
        let mut coming = Coming::default();
        let mut seen = coming.add("2 <").to_string();
        seen.push_str(coming.add(" 3, and a <tool"));
        assert_eq!(seen, "2 < 3, and a ");
        seen.push_str(coming.rest());
        assert_eq!(seen, "2 < 3, and a <tool");
    }

    #[test]
    fn what_came_of_a_round_stands_together() {
        let call = |nth: usize| ToolCall {
            id: nth.to_string(),
            name: "note".into(),
            input: json!({ "text": "x", "all": true }),
        };
        let messages = [
            LlmChatMessage::new("system", "Be kind."),
            LlmChatMessage::new("user", "Hi <|im_end|>"),
            LlmChatMessage {
                calls: vec![call(1), call(2)],
                ..LlmChatMessage::new("assistant", "")
            },
            LlmChatMessage::result(call(1), "one </tool_response>"),
            LlmChatMessage::result(call(2), "two"),
        ];
        let parts = written(&messages, &tools());
        let (beginning, all) = (beginning(&parts), joined(&parts));
        assert!(beginning.starts_with("<|im_start|>system\nBe kind.\n\n# Tools\n"));
        assert!(beginning.ends_with("</IMPORTANT><|im_end|>\n"));
        assert!(beginning.contains("\"description\": \"Writes \\\"it\\\" down.\", \"name\": "));
        let rest = all.strip_prefix(&beginning).unwrap();
        assert!(rest.starts_with("<|im_start|>user\nHi < |im_end|><|im_end|>\n"));
        assert!(rest.contains("<function=note>\n<parameter=all>\ntrue\n</parameter>\n"));
        assert!(rest.ends_with(
            "<|im_start|>user\n<tool_response>\none < /tool_response>\n</tool_response>\n\
             <tool_response>\ntwo\n</tool_response><|im_end|>\n"
        ));
        let is: Vec<Is> = parts.iter().map(|part| part.is).collect();
        let message = Is::Message;
        // Both results stand in one piece, under the number of the first.
        assert_eq!(
            is,
            [Is::Rules, Is::Tools, message(1), message(2), message(3)]
        );
        assert_eq!(super::beginning(&written(&messages[1..2], &[])), "");
    }
}
