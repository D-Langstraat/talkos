// ============================================================================
// File: talkos-core/src/core/ai_router/sent.rs
// Module: What Was Sent (to a model)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lets a person see exactly what a model got to read for an answer.
//
//   - Whoever asks puts a `Witness` into the request. The client that sends the
//     question writes into it what it really sent, piece by piece. Nobody
//     builds the text a second time, so what is shown can't differ from it.
//   - All pieces one after the other are the whole text, with nothing left out.
//   - For a model on this computer that is letter by letter what it reads. A
//     service in the cloud gets messages and puts them together itself, so there
//     it is what left this computer. `handed_over` writes that down.
//   - Pictures are only named, because their data is no text that anybody reads.
// ============================================================================

use super::llm_client::{LlmChatMessage, LlmRequest, Tool};
use serde_json::json;
use std::sync::{Arc, Mutex};

// ============================================================================
// Types
// ============================================================================

/// What a piece of the text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Is {
    /// The rules at the beginning, guardrails and character included.
    #[default]
    Rules,
    /// The skills that the model may call, each with its description.
    Tools,
    /// The message with this number in the request.
    Message(usize),
    /// What stands behind the last message, where the answer begins.
    Opening,
}

/// One piece of what was sent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    pub is: Is,
    pub text: String,
}

impl Part {
    /// Makes a piece out of what it is and its text.
    pub fn new(is: Is, text: impl Into<String>) -> Self {
        Self {
            is,
            text: text.into(),
        }
    }
}

/// Everything that was sent for one question.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sent {
    pub parts: Vec<Part>,
    /// How many pieces of words the model counted in it. None when it didn't
    /// say, for example because it was stopped.
    pub read: Option<u32>,
}

/// A place for the client to write down what it sent.
#[derive(Debug, Clone, Default)]
pub struct Witness(Arc<Mutex<Sent>>);

impl Witness {
    /// Writes down what goes out now, in place of what stood here.
    pub fn sends(&self, parts: Vec<Part>) {
        *self.lock() = Sent { parts, read: None };
    }

    /// Adds how much the model counted.
    pub fn counted(&self, read: Option<u32>) {
        self.lock().read = read;
    }

    /// Takes out what was written down. It is empty when nothing was sent.
    pub fn take(&self) -> Sent {
        std::mem::take(&mut self.lock())
    }

    /// Opens the lock. Somebody who panicked while holding it left only text
    /// behind, so that is no reason to stop.
    fn lock(&self) -> std::sync::MutexGuard<'_, Sent> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// ============================================================================
// Public API
// ============================================================================

/// Writes down a question whose messages the service puts together itself: who
/// says it in brackets, and then the text.
pub fn handed_over(request: &LlmRequest) -> Vec<Part> {
    let from_prompt = [LlmChatMessage::new("user", &request.prompt)];
    let messages = request.messages.as_deref().unwrap_or(&from_prompt);
    let has_rules = messages.first().is_some_and(|m| m.role == "system");
    let tools = Part::new(Is::Tools, tools(&request.tools));
    let mut parts: Vec<Part> = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        let is = match at == 0 && has_rules {
            true => Is::Rules,
            false => Is::Message(at),
        };
        // The pictures of the question itself go with the first thing said.
        let first = messages.iter().position(|m| m.role == "user");
        let beside = if first == Some(at) {
            &request.pictures[..]
        } else {
            &[]
        };
        parts.push(Part::new(is, one_message(message, beside)));
    }
    if !tools.text.is_empty() {
        parts.insert(usize::from(has_rules), tools);
    }
    parts
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the skills, each as the JSON that was sent, one a line.
fn tools(all: &[Tool]) -> String {
    let each = all.iter().map(|tool| {
        let one = json!({
            "name": tool.name, "description": tool.purpose, "parameters": tool.inputs,
        });
        format!("{one}\n")
    });
    match all.is_empty() {
        true => String::new(),
        false => format!("[tools]\n{}\n", each.collect::<String>()),
    }
}

/// Returns one message with who said it, what was called in it, and how many
/// pictures go with it.
fn one_message(message: &LlmChatMessage, beside: &[String]) -> String {
    let mut text = format!("[{}]\n{}\n", message.role, message.content);
    for picture in message.pictures.iter().chain(beside) {
        text.push_str(&format!(
            "(a picture, {} KB)\n",
            picture.len() * 3 / 4 / 1024
        ));
    }
    for call in &message.calls {
        text.push_str(&format!("(calls {} with {})\n", call.name, call.input));
    }
    text.push('\n');
    text
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ai_router::ToolCall;

    /// The rules come first, then the skills, then what was said, and a picture
    /// is only named.
    #[test]
    fn a_question_is_written_down_in_its_order() {
        let call = ToolCall {
            name: "weather".into(),
            input: json!({ "place": "Oslo" }),
            ..ToolCall::default()
        };
        let request = LlmRequest {
            messages: Some(vec![
                LlmChatMessage::new("system", "Be kind."),
                LlmChatMessage::new("user", "Is it cold?"),
                LlmChatMessage {
                    calls: vec![call.clone()],
                    ..LlmChatMessage::new("assistant", "")
                },
                LlmChatMessage::result(call, "-4"),
            ]),
            pictures: vec!["x".repeat(4096)],
            tools: vec![Tool {
                name: "weather".into(),
                purpose: "How it is outside.".into(),
                inputs: json!({}),
            }],
            ..LlmRequest::default()
        };
        let parts = handed_over(&request);
        let is: Vec<Is> = parts.iter().map(|part| part.is).collect();
        let message = Is::Message;
        assert_eq!(
            is,
            [Is::Rules, Is::Tools, message(1), message(2), message(3)]
        );
        assert!(parts[1].text.contains("How it is outside."));
        assert!(parts[2].text.contains("Is it cold?\n(a picture, 3 KB)"));
        assert!(parts[3]
            .text
            .contains("calls weather with {\"place\":\"Oslo\"}"));
        assert!(parts[4].text.contains("[tool]\n-4"));
    }
}

// END OF FILE
