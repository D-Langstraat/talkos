// ============================================================================
// File: talkos-core/tests/asks/whole_chats.rs
// Module: Whole Chats (tool, started by hand)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Whole chats of several lines, and whether they hold together.
//
// Somebody stands in for the model in the cloud: every request is put into a
// folder, word for word, and waits there for the answer. What Paco said to
// each line is written down for a judge.
//
//   - How to run it:
//     CHATS=(a file, one chat a line) ONE=(its name) HAND=(a folder) \
//       cargo test --test assistant a_whole_chat -- --ignored --nocapture
//   - The folder needs three folders in it: "open" for the requests, "answers"
//     for the answers under the same names, and "done" for what came of it.
// ============================================================================

use super::*;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{Rgb, RgbImage};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use talkos_core::core::ai_router::LlmRequest;

/// How many requests there were. It gives each one its number.
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// Returns the color of the picture with this number. Each one in a test has a
/// color of its own, so that whoever answers can be told which one it is.
fn color(nth: usize) -> Rgb<u8> {
    Rgb([(nth * 40 % 256) as u8, 255 - (nth * 40 % 256) as u8, 128])
}

/// Finds out by its color which picture this is. `picture` is the file as
/// base64 text. None if it is none of the first six.
fn which(picture: &str) -> Option<usize> {
    let file = BASE64.decode(picture).ok()?;
    let seen = image::load_from_memory(&file).ok()?.into_rgb8();
    let dot = seen.get_pixel(seen.width() / 2, seen.height() / 2);
    (0..6).find(|nth| {
        let is = color(*nth);
        // Not quite the same is enough, because a JPEG changes the colors a
        // little.
        (0..3).all(|at| is.0[at].abs_diff(dot.0[at]) < 12)
    })
}

/// Puts a request down, waits until somebody has answered it, and returns the
/// answer.
///
/// `folder` is the one from HAND. After forty minutes without an answer it
/// gives up with an error.
pub fn by_hand(
    folder: &str,
    messages: serde_json::Value,
    more: serde_json::Value,
    pictures: &[String],
) -> Result<serde_json::Value, LlmError> {
    let one = std::env::var("ONE").unwrap();
    let nth = ASKED.fetch_add(1, Ordering::Relaxed);
    let seen: Vec<Option<usize>> = pictures.iter().map(|one| which(one)).collect();
    let all = serde_json::json!({ "messages": messages, "more": more, "pictures": seen });
    let name = format!("{one}-{nth:03}.json");
    let folder = Path::new(folder);
    let whole = folder.join("open").join(&name);
    // It is written under another name and then renamed. So whoever watches
    // the folder never sees half of a request.
    let part = whole.with_extension("part");
    std::fs::write(&part, serde_json::to_string_pretty(&all).unwrap()).unwrap();
    std::fs::rename(part, whole).unwrap();
    let answer = folder.join("answers").join(&name);
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(2400) {
        if let Ok(text) = std::fs::read_to_string(&answer) {
            if let Ok(read) = serde_json::from_str(&text) {
                return Ok(read);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(LlmError::Timeout("nobody answered".into()))
}

/// Returns the chat in a request as JSON: who said what, which tools were
/// called, and the numbers of the pictures.
pub fn as_json(request: &LlmRequest) -> serde_json::Value {
    let all = request.messages.iter().flatten();
    let called = |call: &talkos_core::core::ai_router::ToolCall| serde_json::json!({ "name": call.name, "input": call.input });
    let one = |m: &talkos_core::core::ai_router::LlmChatMessage| {
        let mut one = serde_json::json!({ "role": m.role, "content": m.content });
        if !m.calls.is_empty() {
            one["calls"] = m.calls.iter().map(called).collect();
        }
        if !m.pictures.is_empty() {
            one["pictures"] = m
                .pictures
                .iter()
                .map(|one| which(one).into())
                .collect::<Vec<serde_json::Value>>()
                .into();
        }
        one
    };
    all.map(one).collect()
}

/// Goes through one chat and writes down after each line what came of it, so
/// that nothing is lost when it breaks off.
#[test]
#[ignore = "needs a file with chats, and somebody who answers"]
fn a_whole_chat() {
    let one = std::env::var("ONE").unwrap();
    let hand = std::env::var("HAND").unwrap();
    let all = std::fs::read_to_string(std::env::var("CHATS").unwrap()).unwrap();
    let mut all = all
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
    let chat = all.find(|chat| chat["id"] == one.as_str()).unwrap();
    let mut s = at_a_desk();
    s.say("use the cloud");
    s.say("new chat");
    let mut pictures = 0;
    let mut came = Vec::new();
    for turn in chat["turns"].as_array().unwrap() {
        let say = turn["say"].as_str().unwrap();
        let mut brought = Vec::new();
        if turn["picture"].is_string() {
            let place = s.home.join("Pictures").join(format!("shot {pictures}.png"));
            RgbImage::from_pixel(64, 48, color(pictures))
                .save(&place)
                .unwrap();
            brought.push(place.to_string_lossy().into_owned());
            pictures += 1;
        }
        let since = Instant::now();
        let (from, ran) = (ASKED.load(Ordering::Relaxed), s.pretended().len());
        let reply = bring_and_say(&mut s, &brought, say);
        let buttons: Vec<&str> = reply.choices.iter().map(|c| c.label.as_str()).collect();
        came.push(serde_json::json!({
            "say": say,
            "picture": turn["picture"],
            "wants": turn["wants"],
            "paco": reply.text,
            "asks": reply.asks,
            "buttons": buttons,
            "under_it": reply.details,
            "sources": reply.evidence,
            "ran": s.pretended()[ran..].to_vec(),
            "requests": ASKED.load(Ordering::Relaxed) - from,
            "waited": since.elapsed().as_secs(),
        }));
        let done = serde_json::json!({ "id": one, "turns": came });
        let place = Path::new(&hand).join("done").join(format!("{one}.json"));
        std::fs::write(place, serde_json::to_string_pretty(&done).unwrap()).unwrap();
    }
}

/// Says something with these pictures beside it, and returns the answer.
fn bring_and_say(s: &mut Setup, brought: &[String], say: &str) -> Reply {
    s.assistant
        .handle_with(&mut s.session, brought, say, &mut |_| {})
}

// END OF FILE
