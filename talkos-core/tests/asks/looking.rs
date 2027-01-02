// ============================================================================
// File: talkos-core/tests/asks/looking.rs
// Module: Looking (tool, started by hand)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Pictures, looked at by a real model that can see. What it says is printed
// for a person to read, and nothing is checked.
//
//   - How to run it:
//     REAL_MODEL=http://127.0.0.1:11434 PICTURES=(a folder) \
//       cargo test --test assistant looking -- --ignored --nocapture
//   - SEES names the model with eyes. Without it, it is qwen3.5:4b.
//   - The folder has pairs like a.png and a.txt, with one question a line.
// ============================================================================

use super::*;
use talkos_core::core::ai_router::LlmRequest;

/// Asks the real model about the pictures of a request, the way talkos-ollama
/// does, and returns its answer. `place` is the address of the Ollama.
pub fn really_look(place: &str, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
    let model = std::env::var("SEES").unwrap_or("qwen3.5:4b".into());
    let mut messages: Vec<serde_json::Value> = request
        .messages
        .iter()
        .flatten()
        .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
        .collect();
    let first = messages.iter_mut().find(|m| m["role"] == "user").unwrap();
    first["images"] = serde_json::json!(request.pictures);
    let body = serde_json::json!({
        "model": model, "stream": false, "think": false, "messages": messages,
        "keep_alive": "24h",
        "options": { "temperature": 0.0, "num_ctx": 4096, "num_predict": 300 },
    });
    let answer = people::really_send(&format!("{place}/api/chat"), &body)?;
    let text = answer["message"]["content"].as_str().unwrap_or_default();
    Ok(response(text.to_string(), &model))
}

/// Asks all questions about all pictures, and prints each answer with the time
/// it took.
#[test]
#[ignore = "needs a real model with eyes and a folder of pictures"]
fn looking_at_real_pictures() {
    let folder = PathBuf::from(std::env::var("PICTURES").unwrap());
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|one| one.path())
        .filter(|p| p.extension().is_some_and(|end| end == "txt"))
        .collect();
    all.sort();
    for questions in all {
        let mut s = setup(&[]);
        s.model
            .sees
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let picture = questions.with_extension("png");
        let place = s.home.join(picture.file_name().unwrap());
        std::fs::copy(&picture, &place).unwrap();
        println!("== {}", picture.display());
        let file = place.to_string_lossy().into_owned();
        s.assistant.is_here(&mut s.session, &[file]);
        for line in std::fs::read_to_string(&questions).unwrap().lines() {
            let started = Instant::now();
            let reply = s.say(line);
            println!(
                "{line}\n  {:.0} s: {}\n",
                started.elapsed().as_secs_f32(),
                reply.text
            );
        }
    }
}

// END OF FILE
