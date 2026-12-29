//! The self test from its beginning to the file on the desktop, with a model
//! that says what a test wants it to say. It changes the folders of the whole
//! program, so it has a file of its own and only one test in it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use talkos_core::core::ai_router::{LlmClient, LlmError, LlmRequest, LlmResponse};
use talkos_core::core::assistant::gate::{CloudModel, Permit};
use talkos_core::core::assistant::self_test::{Client, Models, Run, Which};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::settings::Settings;

fn answer(text: &str) -> LlmResponse {
    LlmResponse {
        text: text.into(),
        model_used: "small".into(),
        eval_count: Some(100),
        ..LlmResponse::default()
    }
}

/// Tells by what went along who asked it.
fn says(request: &LlmRequest) -> LlmResponse {
    let messages = request.messages.as_deref().unwrap_or_default();
    match messages.iter().any(|m| m.role == "system") {
        true => answer("talk: words for him"),
        false => answer("words of the bare one"),
    }
}

struct Here {
    asked: Arc<AtomicUsize>,
    /// From here on nothing answers.
    gone_after: usize,
    /// Somebody talks to Paco while it writes its third answer.
    someone: Option<PathBuf>,
}

/// They ask him something, and a long while goes by.
fn comes_and_goes(sign: &Path) {
    let file = std::fs::File::create(sign).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
}

impl LlmClient for Here {
    fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let nth = self.asked.fetch_add(1, Ordering::Relaxed);
        if let Some(sign) = self.someone.as_ref().filter(|_| nth == 2) {
            comes_and_goes(sign);
            return Ok(answer("cut in half"));
        }
        match nth < self.gone_after {
            true => Ok(says(&request)),
            false => Err(LlmError::Transport("gone".into())),
        }
    }
}

struct There;

impl CloudModel for There {
    fn model(&self) -> &str {
        "big"
    }
    fn host(&self) -> &str {
        "api.example.com"
    }
    fn ask(
        &self,
        _: &Permit,
        request: LlmRequest,
        _: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError> {
        // Far more than anybody would say, so the limit is soon there.
        Ok(LlmResponse {
            eval_count: Some(25_000),
            ..says(&request)
        })
    }
}

fn models(gone_after: usize, someone: Option<PathBuf>) -> Models {
    let asked = Arc::new(AtomicUsize::new(0));
    let make = move || {
        Arc::new(Here {
            asked: asked.clone(),
            gone_after,
            someone: someone.clone(),
        }) as Client
    };
    Models {
        here: Some(Box::new(make)),
        ..Models::default()
    }
}

/// Every file of the person, and what is in it.
fn all_files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        match path.is_dir() {
            true => found.extend(all_files(&path)),
            false => drop(found.insert(path.display().to_string(), std::fs::read(&path).unwrap())),
        }
    }
    found
}

/// As Paco writes it down when he starts one.
fn begin(data: &Path, which: &str, items: usize, report: &Path) {
    let begun = serde_json::json!({ "begun": {
        "which": which, "model": "small", "questions": "q", "items": items,
        "at": chrono::Local::now(), "report": report,
    }});
    std::fs::create_dir_all(data.join("self_test")).unwrap();
    let file = data.join(format!("self_test/{which}.jsonl"));
    std::fs::write(file, format!("{begun}\n")).unwrap();
}

#[test]
fn from_the_first_question_to_the_file_on_the_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data) = (
        dir.path().join("home/someone-special"),
        dir.path().join("data"),
    );
    std::fs::create_dir_all(home.join("Desktop")).unwrap();
    let as_the_person = || {
        std::env::set_var("HOME", &home);
        std::env::set_var("TALKOS_DATA_DIR", &data);
        std::env::set_var("TALKOS_CONFIG_DIR", dir.path().join("config"));
    };
    as_the_person();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(home.join("Desktop/letter.txt"), "mine").unwrap();
    let memory = MemoryCache::new().unwrap();
    memory.set("a secret", "of theirs").unwrap();
    let theirs = Settings::default();
    let mine = || {
        let mut all = all_files(dir.path());
        all.retain(|name, _| !name.contains("self_test") && !name.contains("Desktop/Paco"));
        all
    };
    let before = mine();

    // The model goes away in the middle, and that is no answer to anything.
    let report = home.join("Desktop/Paco.txt");
    begin(&data, "here", 12, &report);
    let run = Run::begin(Which::Here, &theirs).unwrap();
    // Only one at a time.
    as_the_person();
    assert!(Run::begin(Which::Here, &theirs).is_err());
    run.go(models(14, None)).unwrap();
    let kept = data.join("self_test/here.jsonl");
    let first = std::fs::read_to_string(&kept).unwrap();
    assert!(first.contains("\"ended\"") && first.contains("words of the bare one"));

    // It goes on where it was and asks nothing twice, but for what was cut off
    // when somebody needed the model.
    as_the_person();
    let run = Run::begin(Which::Here, &theirs).unwrap();
    run.go(models(usize::MAX, Some(data.join("self_test/someone"))))
        .unwrap();
    let all = std::fs::read_to_string(&kept).unwrap();
    assert!(all.starts_with(&first));
    assert_eq!(all.matches("{\"half\"").count(), 24, "{all}");
    let text = std::fs::read_to_string(&report).unwrap();
    for part in [
        "12 of 12",
        "words of the bare one",
        "words for him",
        "small",
    ] {
        assert!(text.contains(part), "{part} isn't in:\n{text}");
    }
    assert!(
        !text.contains("talkos-test-") && !text.contains("someone-special"),
        "{text}"
    );
    assert!(!text.contains("of theirs") && !text.contains("cut in half"));

    // They said stop before it could begin: nothing is asked, nothing written.
    as_the_person();
    let stopped = home.join("Desktop/Paco stopped.txt");
    begin(&data, "here", 5, &stopped);
    let run = Run::begin(Which::Here, &theirs).unwrap();
    std::fs::write(data.join("self_test/stop"), "").unwrap();
    run.go(models(usize::MAX, None)).unwrap();
    assert!(!stopped.exists());

    // In the cloud it ends before the limit.
    as_the_person();
    let cloud = home.join("Desktop/Paco cloud.txt");
    begin(&data, "cloud", 60, &cloud);
    let run = Run::begin(Which::Cloud, &theirs).unwrap();
    let there = Models {
        cloud: Some(Arc::new(There)),
        ..Models::default()
    };
    run.go(there).unwrap();
    let kept = std::fs::read_to_string(data.join("self_test/cloud.jsonl")).unwrap();
    let spent = kept.lines().filter_map(|line| {
        let line: serde_json::Value = serde_json::from_str(line).ok()?;
        line["spent"].as_f64()
    });
    let spent: f64 = spent.sum();
    assert!((0.45..=0.5).contains(&spent), "{spent}");
    assert!(kept.contains("\"ended\""));
    assert!(cloud.exists());

    // Whatever is the person's is as it was.
    assert_eq!(before, mine());
}
