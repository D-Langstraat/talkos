//! Chats from somewhere else, so Paco knows what was said before TalkOS.
//!
//! Claude and ChatGPT both give people their own chats as `conversations.json`,
//! usually inside a zip. They are copied into the same store as every other
//! chat, with their own dates, and nothing leaves the computer. They are found
//! and forgotten the same way too, and "forget my old chats" takes out only
//! these.

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::reply::{Progress, Reply};
use crate::core::exec::journal::redact;
use crate::core::exec::plan::quote;
use crate::core::files::find::{self, Kind, Query};
use crate::core::memory::{MemoryCache, OldChat, OldMessage};
use crate::core::paths;
use crate::core::semantic_search::chat_indexer;
use crate::t;
use chrono::{DateTime, Utc};
use serde::de::{SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::Value;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

/// Written in one go. Big enough to be quick, small enough to show progress.
const BATCH: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// From a file they named, or from wherever it is.
    Read(Option<String>),
    Forget,
}

pub fn understand(text: &str) -> Option<Wish> {
    let typed = text.trim().trim_end_matches(['.', '!', '?']);
    let low = typed.to_lowercase();
    let low = low.strip_prefix("please ").unwrap_or(&low);
    let which = [
        "my old chats",
        "my chats",
        "my claude chats",
        "my chatgpt chats",
        "my old conversations",
        "my conversations",
        "old chats",
        "my chat history",
    ];
    for verb in ["forget ", "delete ", "remove "] {
        let Some(what) = low.strip_prefix(verb) else {
            continue;
        };
        let these = [
            "my old chats",
            "the old chats",
            "the imported chats",
            "my imported chats",
            "my claude chats",
            "my chatgpt chats",
        ];
        return these.contains(&what).then_some(Wish::Forget);
    }
    let rest = ["import ", "read ", "bring in ", "load ", "learn from "]
        .iter()
        .find_map(|verb| low.strip_prefix(verb))?;
    let after = which.iter().find_map(|w| rest.strip_prefix(w))?;
    // "read my chats" alone may be about the chats here.
    let imports = !low.starts_with("read my chats") && !low.starts_with("read my conversations");
    if after.is_empty() {
        return imports.then_some(Wish::Read(None));
    }
    let file = after
        .strip_prefix(" from ")
        .or_else(|| after.strip_prefix(" in "))?;
    // The name as it was typed, with its capital letters.
    let file = typed.get(typed.len().checked_sub(file.len())?..)?.trim();
    let elsewhere = ["claude", "chatgpt", "openai", "anthropic"];
    Some(Wish::Read(
        (!elsewhere.contains(&file.to_lowercase().as_str())).then(|| file.to_string()),
    ))
}

// ---------------------------------------------------------------------------
// Reading them
// ---------------------------------------------------------------------------

/// Hand over every chat in the file, one at a time, however big the file is.
fn each_chat(source: impl Read, found: &mut dyn FnMut(OldChat)) -> Result<(), String> {
    struct Each<'f>(&'f mut dyn FnMut(OldChat));
    impl<'de> Visitor<'de> for Each<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of conversations")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
            while let Some(chat) = list.next_element::<Value>()? {
                if let Some(chat) = from_claude(&chat).or_else(|| from_chatgpt(&chat)) {
                    (self.0)(chat);
                }
            }
            Ok(())
        }
    }
    serde_json::Deserializer::from_reader(BufReader::new(source))
        .deserialize_seq(Each(found))
        .map_err(|e| e.to_string())
}

fn message(role: &str, text: &str, when: String) -> Option<OldMessage> {
    let role = match role {
        "human" | "user" => "user",
        "assistant" => "assistant",
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| OldMessage {
        role,
        // Passwords and keys that were pasted then don't come along.
        text: redact(text),
        when,
    })
}

fn chat(id: &str, title: &str, messages: Vec<OldMessage>) -> Option<OldChat> {
    (!id.is_empty() && !messages.is_empty()).then(|| OldChat {
        id: id.to_string(),
        title: title.trim().to_string(),
        messages,
    })
}

/// `{"uuid", "name", "chat_messages": [{"sender", "text", "created_at"}]}`
fn from_claude(value: &Value) -> Option<OldChat> {
    let began = value["created_at"].as_str().unwrap_or_default();
    let messages = value["chat_messages"]
        .as_array()?
        .iter()
        .filter_map(|m| {
            let when = m["created_at"].as_str().unwrap_or(began);
            let when = DateTime::parse_from_rfc3339(when).ok()?;
            let parts = || -> String {
                let texts = m["content"].as_array().into_iter().flatten();
                let texts: Vec<&str> = texts.filter_map(|part| part["text"].as_str()).collect();
                texts.join("\n")
            };
            let text = m["text"]
                .as_str()
                .filter(|text| !text.is_empty())
                .map_or_else(parts, str::to_string);
            message(
                m["sender"].as_str()?,
                &text,
                when.with_timezone(&Utc).to_rfc3339(),
            )
        })
        .collect();
    chat(
        value["uuid"].as_str()?,
        value["name"].as_str().unwrap_or_default(),
        messages,
    )
}

/// `{"title", "current_node", "mapping": {id: {"parent", "message"}}}`: a
/// tree, because an edited question starts a new branch. The branch that was
/// on the screen last is the chat.
fn from_chatgpt(value: &Value) -> Option<OldChat> {
    let nodes = value["mapping"].as_object()?;
    let began = value["create_time"].as_f64().unwrap_or_default();
    let mut messages = Vec::new();
    let mut at = value["current_node"].as_str();
    // Every node once, even if a broken file goes round in a circle.
    for _ in 0..nodes.len() {
        let Some(node) = at.and_then(|id| nodes.get(id)) else {
            break;
        };
        at = node["parent"].as_str();
        let m = &node["message"];
        let texts = m["content"]["parts"].as_array().into_iter().flatten();
        let text: Vec<&str> = texts.filter_map(Value::as_str).collect();
        let when = m["create_time"].as_f64().unwrap_or(began);
        let Some(when) = DateTime::<Utc>::from_timestamp(when as i64, 0) else {
            continue;
        };
        messages.extend(message(
            m["author"]["role"].as_str().unwrap_or_default(),
            &text.join("\n"),
            when.to_rfc3339(),
        ));
    }
    messages.reverse();
    let id = value["conversation_id"]
        .as_str()
        .or_else(|| value["id"].as_str())
        .unwrap_or_default();
    // Older files have no id. The time and the title name it well enough.
    let title = value["title"].as_str().unwrap_or_default();
    let made_up = format!("{began}-{title}");
    chat(if id.is_empty() { &made_up } else { id }, title, messages)
}

/// What came in, and what was here already.
#[derive(Debug, Default, PartialEq)]
struct Count {
    new: usize,
    known: usize,
}

fn copy_in(
    source: impl Read,
    memory: &MemoryCache,
    progress: &mut dyn FnMut(usize),
) -> Result<Count, String> {
    let mut count = Count::default();
    let mut batch = Vec::with_capacity(BATCH);
    let mut trouble = None;
    let mut save = |batch: &mut Vec<OldChat>, count: &mut Count| {
        match memory.add_old_chats(batch) {
            Ok(new) => {
                count.new += new;
                count.known += batch.len() - new;
            }
            Err(e) => trouble = Some(e.to_string()),
        }
        batch.clear();
        progress(count.new);
    };
    let read = each_chat(source, &mut |chat| {
        batch.push(chat);
        if batch.len() == BATCH {
            save(&mut batch, &mut count);
        }
    });
    save(&mut batch, &mut count);
    match (trouble, read) {
        (Some(trouble), _) => Err(trouble),
        // A broken end loses nothing that came before it.
        (None, Err(e)) if count.new + count.known == 0 => Err(e),
        _ => Ok(count),
    }
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

impl Assistant {
    pub(super) fn old_chats(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            Wish::Forget => self.forget_old_chats(),
            Wish::Read(named) => {
                let files = match &named {
                    Some(name) => {
                        let path = self.cwd(session).join(paths::expand_home(name));
                        if path.is_file() {
                            vec![path]
                        } else {
                            self.files_called(name)
                        }
                    }
                    None => {
                        let all = self.chat_exports();
                        // Any program can put a file with that name there, so
                        // it is read once they saw which one it is.
                        if !all.is_empty() {
                            let shown: Vec<String> =
                                all.iter().map(|one| paths::friendly(one)).collect();
                            let asks = t!(
                                "old_chats.read_these",
                                count = all.len(),
                                names = shown.join("\n")
                            );
                            session.pending = Some(Pending::OldChats(all));
                            return Reply::ask(asks, "yes");
                        }
                        all
                    }
                };
                if files.is_empty() {
                    return match named {
                        Some(name) => Reply::missed(t!("old_chats.i_cant_find", name = name)),
                        None => Reply::say(t!("old_chats.i_dont_see_them_on_this")),
                    };
                }
                self.read_old_chats(&files, progress)
            }
        }
    }

    fn files_called(&self, name: &str) -> Vec<PathBuf> {
        let query = Query {
            words: name.split_whitespace().map(str::to_string).collect(),
            ..Query::default()
        };
        self.files_in(&self.parts.home, &query, 1)
            .into_iter()
            .filter(|hit| !hit.is_folder)
            .map(|hit| hit.path)
            .collect()
    }

    /// Files called conversations.json, and zips in Downloads that hold one.
    fn chat_exports(&self) -> Vec<PathBuf> {
        let named = |hit: &find::Hit| {
            let name = hit.path.file_name().unwrap_or_default().to_string_lossy();
            is_an_export(&name)
        };
        let query = Query {
            words: vec!["conversations".into()],
            ..Query::default()
        };
        let mut found: Vec<PathBuf> = self
            .files_in(&self.parts.home, &query, 50)
            .into_iter()
            .filter(named)
            .map(|hit| hit.path)
            .collect();
        if found.is_empty() {
            let zips = Query {
                kind: Some(Kind::Archive),
                ..Query::default()
            };
            let downloads = self
                .known_folder("downloads")
                .unwrap_or_else(|| self.parts.home.clone());
            found = self
                .files_in(&downloads, &zips, 40)
                .into_iter()
                .map(|hit| hit.path)
                .filter(|path| {
                    let list = self.look_up(&format!(
                        "python3 -I -m zipfile -l {}",
                        quote(&path.to_string_lossy())
                    ));
                    list.stdout
                        .lines()
                        .filter_map(|line| line.split_whitespace().next())
                        .any(|name| is_an_export(name.rsplit('/').next().unwrap_or(name)))
                })
                .collect();
        }
        found
    }

    pub(super) fn read_old_chats(&mut self, files: &[PathBuf], progress: OnProgress) -> Reply {
        progress(Progress::Doing(
            t!("old_chats.reading_your_old_chats").into(),
        ));
        let mut all = Count::default();
        for file in files {
            let mut tell = |new: usize| {
                progress(Progress::Doing(t!(
                    "old_chats.reading_your_old_chats_2",
                    new = new
                )));
            };
            let is_zip = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            let count = if is_zip {
                self.unzip_chats(file, &mut tell)
            } else {
                File::open(file)
                    .map_err(|e| e.to_string())
                    .and_then(|file| copy_in(file, &self.parts.memory, &mut tell))
            };
            match count {
                Ok(count) => {
                    all.new += count.new;
                    all.known += count.known;
                }
                Err(e) => {
                    return Reply::sorry(t!(
                        "old_chats.i_couldnt_read_as_chats",
                        file = paths::friendly(file)
                    ))
                    .details(e);
                }
            }
        }
        if all.new == 0 {
            return Reply::say(match all.known {
                0 => t!("old_chats.there_are_no_chats_in_there").to_string(),
                1 => t!("old_chats.i_know_that_one_already").to_string(),
                n => t!("old_chats.i_know_all_of_those_already", count = n),
            });
        }
        progress(Progress::Doing(
            t!("old_chats.getting_ready_to_search_them").into(),
        ));
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        let known = match all.known {
            0 => String::new(),
            n => t!("old_chats.i_had_more_already", count = n),
        };
        Reply::say(t!(
            "old_chats.ive_read_old_and_they_stay",
            count = all.new,
            known = known
        ))
        .choice(t!("old_chats.forget_them_again"), "forget my old chats")
    }

    /// The chats inside a zip, unpacked into a place of its own and out again.
    fn unzip_chats(&self, zip: &Path, tell: &mut dyn FnMut(usize)) -> Result<Count, String> {
        let out = tempfile::tempdir().map_err(|e| e.to_string())?;
        let unpacked = self.look_up(&format!(
            "python3 -I -m zipfile -e {} {}",
            quote(&zip.to_string_lossy()),
            quote(&out.path().to_string_lossy())
        ));
        if !unpacked.success() {
            return Err(unpacked.stderr);
        }
        let mut all = Count::default();
        let mut folders = vec![out.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    folders.push(path);
                } else if is_an_export(&entry.file_name().to_string_lossy()) {
                    let file = File::open(&path).map_err(|e| e.to_string())?;
                    let count = copy_in(file, &self.parts.memory, tell)?;
                    all.new += count.new;
                    all.known += count.known;
                }
            }
        }
        Ok(all)
    }

    fn forget_old_chats(&mut self) -> Reply {
        let gone = match self.parts.memory.forget_old_chats() {
            Ok(gone) => gone,
            Err(e) => return Reply::sorry(t!("old_chats.i_couldnt", e = e)),
        };
        if let Err(e) = chat_indexer::erase_chats(&gone) {
            return Reply::sorry(t!("old_chats.theyre_gone_but_not_from_search", e = e));
        }
        self.brain.forget_answers();
        self.let_go_of_chats(&gone);
        Reply::say(match gone.len() {
            0 => t!("old_chats.i_dont_have_any_old_chats").to_string(),
            1 => t!("old_chats.gone_that_one_chat_and_nothing").to_string(),
            n => t!("old_chats.gone_all_of_them_and_nothing", count = n),
        })
    }
}

/// ChatGPT splits a big export into conversations-000.json and so on.
fn is_an_export(name: &str) -> bool {
    let low = name.to_lowercase();
    low.strip_prefix("conversations")
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|part| part.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"[
      {"uuid":"a1","name":"Boat trip","created_at":"2025-06-01T10:00:00Z","chat_messages":[
        {"sender":"human","text":"We rented the blue boat from Harbor Hank.","created_at":"2025-06-01T10:00:00Z"},
        {"sender":"assistant","text":"","content":[{"type":"text","text":"Sounds like a good day out."}],"created_at":"2025-06-01T10:00:05Z"}]},
      {"uuid":"a2","name":"Empty","created_at":"2025-06-02T10:00:00Z","chat_messages":[]}]"#;

    const CHATGPT: &str = r#"[
      {"title":"Sourdough","create_time":1748800000.5,"conversation_id":"b1","current_node":"n3","mapping":{
        "n0":{"parent":null,"message":null},
        "n1":{"parent":"n0","message":{"author":{"role":"system"},"content":{"parts":[""]},"create_time":null}},
        "n2":{"parent":"n1","message":{"author":{"role":"user"},"content":{"parts":["My starter is called Gerald."]},"create_time":1748800001.0}},
        "n2b":{"parent":"n1","message":{"author":{"role":"user"},"content":{"parts":["An edit that was dropped."]},"create_time":1748800002.0}},
        "n3":{"parent":"n2","message":{"author":{"role":"assistant"},"content":{"parts":["Feed Gerald daily.",{"image":1}]},"create_time":1748800003.0}}}}]"#;

    fn memory() -> (tempfile::TempDir, MemoryCache) {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryCache::at(dir.path().join("memory.db")).unwrap();
        (dir, memory)
    }

    #[test]
    fn both_kinds_of_export_are_read_with_their_own_dates() {
        let (_dir, memory) = memory();
        let count = copy_in(CLAUDE.as_bytes(), &memory, &mut |_| {}).unwrap();
        assert_eq!(count, Count { new: 1, known: 0 });
        let count = copy_in(CHATGPT.as_bytes(), &memory, &mut |_| {}).unwrap();
        assert_eq!(count, Count { new: 1, known: 0 });

        let ids = memory.conversation_ids().unwrap();
        let boat = memory.load_conversation_messages(ids[0]).unwrap();
        assert_eq!(boat[1].message, "Sounds like a good day out.");
        assert!(boat[0].timestamp.starts_with("2025-06-01T10:00:00"));
        // The title stands in for a summary, so no model has to write one.
        assert_eq!(boat.last().unwrap().role, "summary");
        let bread = memory.load_conversation_messages(ids[1]).unwrap();
        let said: Vec<&str> = bread.iter().map(|m| m.message.as_str()).collect();
        assert_eq!(
            said[..2],
            ["My starter is called Gerald.", "Feed Gerald daily."]
        );
    }

    #[test]
    fn reading_twice_adds_nothing_and_forgetting_leaves_our_own_chats() {
        let (_dir, memory) = memory();
        let ours = memory.get_or_create_active_conversation().unwrap();
        memory
            .add_conversation_message(ours, "user", "hello", 1)
            .unwrap();
        copy_in(CLAUDE.as_bytes(), &memory, &mut |_| {}).unwrap();
        let again = copy_in(CLAUDE.as_bytes(), &memory, &mut |_| {}).unwrap();
        assert_eq!(again, Count { new: 0, known: 1 });
        assert_eq!(memory.get_or_create_active_conversation().unwrap(), ours);

        assert_eq!(memory.forget_old_chats().unwrap().len(), 1);
        assert_eq!(memory.conversation_ids().unwrap(), [ours]);
        // Forgotten is forgotten, so they can be read again.
        let count = copy_in(CLAUDE.as_bytes(), &memory, &mut |_| {}).unwrap();
        assert_eq!(count.new, 1);
    }

    #[test]
    fn broken_files_say_so() {
        let (_dir, memory) = memory();
        assert!(copy_in("{\"a\":1}".as_bytes(), &memory, &mut |_| {}).is_err());
        assert!(copy_in("not json".as_bytes(), &memory, &mut |_| {}).is_err());
        // Cut off in the middle: the whole chats before it still count.
        let cut = &CLAUDE[..CLAUDE.len() - 1];
        assert_eq!(
            copy_in(cut.as_bytes(), &memory, &mut |_| {}).unwrap().new,
            1
        );
    }

    #[test]
    fn asked_for_in_plain_words() {
        for (said, wish) in [
            ("import my chats", Some(Wish::Read(None))),
            ("Read my old chats from Claude.", Some(Wish::Read(None))),
            (
                "import my chats from ~/Downloads/Data Export.zip",
                Some(Wish::Read(Some("~/Downloads/Data Export.zip".into()))),
            ),
            ("forget my old chats", Some(Wish::Forget)),
            ("read my chats", None),
            ("forget my old address", None),
            ("import the photos", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
        assert!(is_an_export("conversations.json") && is_an_export("conversations-001.json"));
        assert!(!is_an_export("conversations_notes.json"));
    }
}
