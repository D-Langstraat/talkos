// ============================================================================
// File: talkos-core/tests/folders/mod.rs
// Module: Folders (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Each tool with blanks does what stands in them, looks whether it is so, and
// hands back exactly the words that were agreed on.
//
//   - The AI is a pretend one. It fills in the blanks that a test gives it, so
//     these tests say nothing about how well a real one picks a folder.
//   - Nothing real is shut down or changed: the runner in tests/assistant.rs
//     only pretends.
// ============================================================================

mod chats;
mod in_the_chat;
mod lists;
mod music;
mod names;
mod paco;
mod plans;
mod programs;
mod tools;
mod windows;

use super::*;
use serde_json::{json, Value};

/// They say something, and the AI calls one tool and then answers. Returns the
/// answer and what the tool handed back.
fn with_tool(s: &mut Setup, say: &str, tool: &str, input: Value) -> (Reply, String) {
    let reply = s.by_tools(say, &[call(tool, input), "There you go.".into()]);
    let asked = s.model.asked.lock().unwrap().last().cloned();
    let got = match reply.asks {
        true => String::new(),
        false => asked.unwrap_or_default(),
    };
    // What stands before their words is the chat and not what came back.
    let got = got.rsplit_once(say).map_or("", |(_, after)| after);
    (reply, got.to_string())
}

// END OF FILE
