//! Finding a chat again by what it was about.
//!
//! The questions don't share a telling word with the chat that was meant, so
//! only the meaning finds it. That needs the real model:
//!
//!     REAL_MODEL=http://127.0.0.1:11434 cargo test -p talkos-core \
//!         --test search_chats -- --ignored --nocapture

#[path = "people/meanings.rs"]
mod meanings;

use talkos_core::core::memory::MemoryCache;
use talkos_core::core::semantic_search::meaning::{self, Embedder};
use talkos_core::core::semantic_search::service::SemanticSearchService;
use talkos_core::core::semantic_search::{database, tokenizer};
use talkos_core::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};

const CHATS: &str = include_str!("people/search_chats.tsv");
const SEEN: &str = include_str!("people/search_chats_seen.tsv");
const UNSEEN: &str = include_str!("people/search_chats_unseen.tsv");

fn rows(file: &str) -> Vec<(&str, &str)> {
    file.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split_once('\t').unwrap())
        .collect()
}

/// What was said in the chat with this name, first by them.
fn said(name: &str) -> &'static str {
    let (_, lines) = rows(CHATS).into_iter().find(|(n, _)| *n == name).unwrap();
    lines.split("||").next().unwrap().split_once('|').unwrap().1
}

/// The chats, five subjects to each one, and TalkOS's own code beside them,
/// which talks about the same things.
fn write(memory: &MemoryCache, search: &SemanticSearchService) {
    for some in rows(CHATS).chunks(5) {
        let id = memory.create_conversation().unwrap();
        for (_, lines) in some {
            for line in lines.split("||") {
                let (who, text) = line.split_once('|').unwrap();
                memory.add_conversation_message(id, who, text, 12).unwrap();
            }
        }
    }
    search.index_chats(memory).unwrap();
    let conn = database::open_database().unwrap();
    let code = concat!(env!("CARGO_MANIFEST_DIR"), "/lang/en/says.toml");
    let code = std::fs::read_to_string(code).unwrap();
    let lines: Vec<&str> = code.lines().collect();
    for (i, part) in lines.chunks(12).take(240).enumerate() {
        database::insert_chunk(
            &conn,
            &format!("code {i:04}"),
            &SearchSource::Code,
            "talkos",
            "says.toml",
            i as u32 * 12 + 1,
            i as u32 * 12 + 12,
            &part.join("\n"),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
    }
}

#[derive(Default, Debug)]
struct Count {
    first: usize,
    five: usize,
    of: usize,
    /// Questions about nothing that was ever said, and none was made up.
    honest: usize,
    nothing: usize,
}

fn count(search: &SemanticSearchService, file: &str, model: Option<&dyn Embedder>) -> Count {
    let scope = SearchScope {
        sources: Some(vec![SearchSource::Chat, SearchSource::ChatSummary]),
        ..SearchScope::default()
    };
    let options = SearchOptions {
        top_k: 8,
        min_score: Some(0.12),
    };
    let mut count = Count::default();
    for (question, meant) in rows(file) {
        let found = search.find(question, &scope, &options, model);
        if meant == "-" {
            count.nothing += 1;
            count.honest += usize::from(!found.iter().any(|p| p.fits()));
            continue;
        }
        let at = found.iter().position(|p| p.text.contains(said(meant)));
        count.of += 1;
        count.first += usize::from(at == Some(0));
        count.five += usize::from(at.is_some_and(|at| at < 5));
        if file == SEEN && at != Some(0) && model.is_some() {
            println!("{question:?} -> {at:?}, first {:?}", found.first());
        }
    }
    count
}

#[test]
fn the_questions_share_no_telling_word_with_the_chat() {
    for (question, meant) in rows(SEEN).into_iter().chain(rows(UNSEEN)) {
        if meant == "-" {
            continue;
        }
        let there = tokenizer::telling(said(meant));
        for word in tokenizer::telling(question) {
            assert!(!there.contains(&word), "{word:?} in {question:?}");
        }
    }
}

#[test]
#[ignore = "needs the real model"]
fn chats_are_found_by_what_they_were_about() {
    let model = meanings::embedder().expect("REAL_MODEL");
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("TALKOS_DATA_DIR", dir.path());
    let memory = MemoryCache::at(dir.path().join("memory.db")).unwrap();
    let search = SemanticSearchService::new();
    write(&memory, &search);
    let conn = database::open_database().unwrap();
    while meaning::catch_up(&conn, model.as_ref(), 64).unwrap() > 0 {}

    for (name, file) in [("seen", SEEN), ("nobody looked at", UNSEEN)] {
        let off = count(&search, file, None);
        let on = count(&search, file, Some(model.as_ref()));
        println!("{name}: by words {off:?}\n{name}: by meaning {on:?}");
        assert!(on.five * 10 >= on.of * 8, "{on:?}");
    }
    let health = search.health(model.as_ref(), 60).unwrap();
    println!("{health:?}");
    assert!(health.found * 100 >= health.nearest * 98);
}
