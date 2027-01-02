// ============================================================================
// File: talkos-core/tests/people/mod.rs
// Module: People (for tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Computers that somebody lives at, and a real model for whoever has one.
//
//   - `at_a_desk` and `person_with` make a test computer with files, programs
//     and a trash that has something in it.
//   - `really_ask` hands a request to a real model. It is only used when
//     REAL_MODEL is set, so the usual tests need none.
//   - The tables in this folder hold what people say and what has to come of
//     it. The tests beside this folder read them.
// ============================================================================

mod meanings;
pub use meanings::{by_groups, embedder};

use super::*;

/// What is on somebody's computer. A program is written as "name=category".
struct Person {
    files: Vec<&'static str>,
    apps: Vec<&'static str>,
}

impl Person {
    /// Makes their computer, as they left it, with their files on it.
    fn at_home(&self) -> Setup {
        let s = lived_in(&[]);
        for file in &self.files {
            let path = s.home.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        self.sit_down(s)
    }

    /// Adds what every person has: two settings, the programs, and one thing
    /// in the trash. Then Paco starts once more, so that he finds all of it.
    fn sit_down(&self, mut s: Setup) -> Setup {
        for (name, value) in [
            (
                "org.gnome.settings-daemon.plugins.color night-light-enabled",
                "false",
            ),
            ("org.gnome.desktop.notifications show-banners", "true"),
        ] {
            s.setting(name, value);
        }
        std::fs::write(s.home.join(".apps.tsv"), self.apps.join("\n")).unwrap();
        for part in ["info", "files"] {
            std::fs::create_dir_all(s.home.join(".local/share/Trash").join(part)).unwrap();
        }
        s.write(".local/share/Trash/files/old list.txt", "x");
        s.write(
            ".local/share/Trash/info/old list.txt.trashinfo",
            &format!(
                "[Trash Info]\nPath={}/old%20list.txt\nDeletionDate=2026-12-01T10:00:00\n",
                s.home.display()
            ),
        );
        s.restart();
        s
    }
}

/// Returns a computer with a few files and these programs on it.
pub fn person_with(apps: &[&'static str]) -> Setup {
    let person = Person {
        files: vec![
            "Documents/lease.pdf",
            "Pictures/porch.jpg",
            "Music/lullaby.mp3",
        ],
        apps: apps.to_vec(),
    };
    person.at_home()
}

/// Returns the computer of somebody with a few files and the usual programs.
pub fn at_a_desk() -> Setup {
    let person = Person {
        files: vec![
            "Desktop/1999.txt",
            "Documents/lease.pdf",
            "Documents/recipes.odt",
            "Documents/guest list.txt",
            "Downloads/ticket.pdf",
            "Downloads/boiler-manual.pdf",
            "Pictures/porch.jpg",
            "Music/lullaby.mp3",
        ],
        apps: vec![
            "Calculator=Utility",
            "Calendar=Office",
            "Text Editor=TextEditor",
            "Thunderbird=Email",
            "LibreOffice Calc=Spreadsheet",
            "Files=FileManager",
        ],
    };
    person.at_home()
}

/// Asks a real model and returns its answer. `place` is the address of an
/// Ollama with qwen3.5:4b, or with the model that is named in SEES.
///
/// With a folder in KEPT_ANSWERS, answers are kept there and used again.
pub fn really_ask(place: &str, request: LlmRequest) -> Result<LlmResponse, LlmError> {
    if !request.pictures.is_empty() {
        return super::asks::looking::really_look(place, &request);
    }
    // Written out as talkos-ollama does it, so that it takes as long as there.
    const END: &str = "<|im_end|>";
    const ANSWER: &str = "<|im_start|>assistant\n<think>\n\n</think>\n\n";
    let messages = request.messages.unwrap_or_default();
    let written = |m: &talkos_core::core::ai_router::LlmChatMessage| match m.role.as_str() {
        "assistant" => format!("{ANSWER}{}{END}\n", m.content),
        role => format!("<|im_start|>{role}\n{}{END}\n", m.content),
    };
    let beginning: String = messages.first().map(written).unwrap_or_default();
    let prompt: String = messages.iter().map(written).collect();
    let mut stop = request.stop_sequences.clone();
    stop.push(END.into());
    let mut body = serde_json::json!({
        "model": std::env::var("SEES").unwrap_or("qwen3.5:4b".into()), "stream": false, "raw": true,
        "prompt": format!("{prompt}{ANSWER}"), "keep_alive": "24h",
        "options": {
            "temperature": request.temperature.unwrap_or(0.0),
            "num_ctx": 4096,
            "stop": stop,
            "num_predict": request.max_tokens.unwrap_or(200).min(300),
        },
    });
    if let Some(schema) = request.response_schema {
        body["format"] = schema;
    }
    // The same question has the same answer, so it is asked once.
    let kept = std::env::var("KEPT_ANSWERS").ok().map(|folder| {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        body.to_string().hash(&mut hash);
        PathBuf::from(folder).join(format!("{:x}", hash.finish()))
    });
    if let Some(text) = kept
        .as_ref()
        .and_then(|file| std::fs::read_to_string(file).ok())
    {
        let (_, text) = text.split_once('\n').unwrap();
        return Ok(response(text.to_string(), "qwen3.5:4b"));
    }
    let ask = |body: &serde_json::Value| really_send(&format!("{place}/api/generate"), body);
    // What every question starts with is read once, ahead of the first.
    // The model keeps what it has read, so this makes the first question take
    // as long as the ones after it. The lock is let go before the model is
    // asked.
    static AHEAD: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let new = {
        let mut ahead = AHEAD.lock().unwrap();
        let new = !ahead.contains(&beginning);
        if new {
            ahead.push(beginning.clone());
        }
        new
    };
    if new && beginning.len() > 400 {
        let mut only = body.clone();
        only["prompt"] = beginning.into();
        only["options"]["num_predict"] = 1.into();
        if let Some(only) = only.as_object_mut() {
            only.remove("format");
        }
        ask(&only)?;
    }
    let started = std::time::Instant::now();
    let answer = ask(&body)?;
    let text = answer["response"].as_str().unwrap_or_default();
    if let Some(file) = kept {
        std::fs::write(file, format!("{}\n{text}", started.elapsed().as_secs_f32())).unwrap();
    }
    Ok(response(text.to_string(), "qwen3.5:4b"))
}

/// Sends a request to the model on this computer and returns its answer. There
/// is no other way out to it for asking.
pub fn really_send(to: &str, body: &serde_json::Value) -> Result<serde_json::Value, LlmError> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .and_then(|http| http.post(to).json(body).send())
        .and_then(|answer| answer.json())
        .map_err(|e| LlmError::Transport(e.to_string()))
}

// END OF FILE
