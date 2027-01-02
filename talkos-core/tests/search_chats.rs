// ============================================================================
// File: talkos-core/tests/search_chats.rs
// Module: Search Chats (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finding a chat again by what it was about.
//
//   - The questions don't share a telling word with the chat that was meant,
//     so only the meaning finds it. One test makes sure of that.
//   - Finding by the meaning needs the real model, so that test is started by
//     hand:
//     REAL_MODEL=http://127.0.0.1:11434 cargo test -p talkos-core \
//       --test search_chats -- --ignored --nocapture
//   - The chats and questions are tables in tests/people. The "unseen" ones
//     are only counted, and nobody looks at which of them go wrong.
// ============================================================================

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

/// Returns the lines of a table, each split at its first tab. Comments and
/// empty lines are left out.
fn rows(file: &str) -> Vec<(&str, &str)> {
    file.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split_once('\t').unwrap())
        .collect()
}

/// Returns what the person said first in the chat with this name.
fn said(name: &str) -> &'static str {
    let (_, lines) = rows(CHATS).into_iter().find(|(n, _)| *n == name).unwrap();
    lines.split("||").next().unwrap().split_once('|').unwrap().1
}

/// Fills the store: the chats, five subjects to each one, and beside them the
/// English texts of TalkOS, put in as if they were code. Those talk about the
/// same things, so the search has to tell them apart.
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

/// How well a list of questions was answered. `of` is how many had a chat to
/// find, `first` and `five` how many found it in the first place or among the
/// first five, and `nothing` how many had none to find.
#[derive(Default, Debug)]
struct Count {
    first: usize,
    five: usize,
    of: usize,
    /// Questions about nothing that was ever said, and none was made up.
    honest: usize,
    nothing: usize,
}

/// Asks all questions of a table and counts what comes back. Without a model
/// only the words are compared.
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

/// If a question had a word of its chat in it, finding that chat would prove
/// nothing about the meaning.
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

/// By words alone, on a store that has something in it.
#[test]
fn a_filled_store_answers_what_it_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("TALKOS_DATA_DIR", dir.path());
    let memory = MemoryCache::at(dir.path().join("memory.db")).unwrap();
    let search = SemanticSearchService::new();
    let chats = SearchScope {
        sources: Some(vec![SearchSource::Chat]),
        ..SearchScope::default()
    };
    let up_to = |top_k: usize, min_score: Option<f32>| SearchOptions { top_k, min_score };
    let asked = "how long do I bake a sourdough loaf";
    assert!(search.find(asked, &chats, &up_to(5, None), None).is_empty());
    write(&memory, &search);

    // Each is found by its own words, and first of all.
    let mut first = 0;
    for (name, _) in rows(CHATS) {
        let found = search.find(said(name), &chats, &up_to(5, None), None);
        first += usize::from(found.first().is_some_and(|p| p.text.contains(said(name))));
    }
    let of = rows(CHATS).len();
    assert!(first * 100 >= of * 95, "{first} of {of}");

    let all = search.query(asked, &SearchScope::default(), &up_to(50, None));
    assert!(all.len() > 3, "{}", all.len());
    for (one, next) in all.iter().zip(&all[1..]) {
        let in_order = (&one.path, one.start_line) <= (&next.path, next.start_line);
        assert!(one.score > next.score || one.score == next.score && in_order);
    }
    // No more than was asked for, and the same ones.
    let some = search.query(asked, &SearchScope::default(), &up_to(3, None));
    let places = |of: &[talkos_core::interprocess_communication::messages::SearchResult]| {
        of.iter()
            .map(|one| (one.path.clone(), one.start_line))
            .collect::<Vec<_>>()
    };
    assert_eq!(places(&some), places(&all)[..3]);
    // Nothing below the score that was asked for, and nothing above it lost.
    let middle = (all[0].score + all[all.len() - 1].score) / 2.0;
    let good = search.query(asked, &SearchScope::default(), &up_to(50, Some(middle)));
    let above = all.iter().filter(|one| one.score >= middle).count();
    assert!(above > 0 && above < all.len());
    assert_eq!(good.len(), above);
    // Only from where it was asked for.
    let some = search.query(asked, &chats, &up_to(50, None));
    assert!(!some.is_empty() && some.iter().all(|one| one.source == SearchSource::Chat));
}

/// With the real model, at least eight of ten questions find their chat among
/// the first five. The numbers without it are printed beside that.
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
    // The meanings are worked out in small portions, until none is left to do.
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

// END OF FILE
