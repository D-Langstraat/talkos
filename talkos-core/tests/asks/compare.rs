// ============================================================================
// File: talkos-core/tests/asks/compare.rs
// Module: Compare (tool, started by hand)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The same questions to Paco and to the model he runs on.
//
// What we tell a model can make it worse. So everything that he would send
// to the cloud is written into a folder, word for word, whoever answers it
// puts the answer beside it, and the next round goes on from there until each
// question has its last answer.
//
//   - How to run it:
//     COMPARE=(a folder) cargo test --test assistant compare -- \
//       --ignored --nocapture
//   - The folder needs q.tsv, and two folders in it, "open" for the requests
//     and "answers" for the answers. An answer has the name of its request.
//   - A line of q.tsv is a name, a tab and what is said, with " || " between
//     one thing said and the next.
//   - What Paco said to all of it ends up in paco.jsonl.
// ============================================================================

use super::*;
use std::hash::{Hash, Hasher};
use talkos_core::core::ai_router::LlmRequest;

/// Returns the answer that lies in the folder, or puts the request down for
/// somebody and returns an error.
///
/// The name of a request is made from its content, so the same one is found
/// again in the next round.
pub fn by_letter(folder: &str, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
    let messages: Vec<serde_json::Value> = request
        .messages
        .iter()
        .flatten()
        .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
        .collect();
    let all = serde_json::json!({
        "messages": messages,
        "schema": request.response_schema,
        "most_tokens": request.max_tokens,
        "pictures": request.pictures.len(),
    });
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    // The minute it was asked in makes it no other question.
    let text = all.to_string();
    for part in text.split("\\n").filter(|part| !part.contains("It is ")) {
        part.hash(&mut hash);
    }
    let name = format!("{:016x}", hash.finish());
    let folder = Path::new(folder);
    if let Ok(answer) = std::fs::read_to_string(folder.join("answers").join(&name)) {
        return Ok(response(answer.trim().to_string(), "big"));
    }
    let _ = std::fs::write(
        folder.join("open").join(name),
        serde_json::to_string_pretty(&all).unwrap(),
    );
    Err(LlmError::Transport("nobody answered this yet".into()))
}

/// Returns how many requests are there for somebody to answer.
fn waiting(folder: &str) -> usize {
    let open = std::fs::read_dir(Path::new(folder).join("open"));
    open.map_or(0, |all| all.count())
}

/// Goes through all questions once. A question where a request is still open
/// is left for the next round.
#[test]
#[ignore = "needs a folder with questions, and somebody who answers"]
fn compare_him_with_the_plain_model() {
    let folder = std::env::var("COMPARE").unwrap();
    let all = std::fs::read_to_string(Path::new(&folder).join("q.tsv")).unwrap();
    let mut done = String::new();
    for line in all.lines() {
        let (name, said) = line.split_once('\t').unwrap();
        let mut s = setup(&[]);
        s.say("use the cloud");
        let mut replies = Vec::new();
        for text in said.split(" || ") {
            let before = waiting(&folder);
            let reply = s.say(text);
            if waiting(&folder) > before {
                replies.clear();
                break;
            }
            let shown = [Some(reply.text), reply.details].into_iter().flatten();
            replies.push(shown.collect::<Vec<_>>().join("\n"));
        }
        if !replies.is_empty() {
            let one = serde_json::json!({ "name": name, "said": said, "replies": replies });
            done.push_str(&format!("{one}\n"));
        }
    }
    println!("{} have their last answer", done.lines().count());
    std::fs::write(Path::new(&folder).join("paco.jsonl"), done).unwrap();
}

// END OF FILE
