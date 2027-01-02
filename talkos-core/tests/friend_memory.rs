// ============================================================================
// File: talkos-core/tests/friend_memory.rs
// Module: Friend Memory (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Does it remember like a friend? A few thousand invented chats, with a few
// facts said once, changed later, or never meant.
//
//   - The small run with a few hundred chats is a part of the usual tests.
//   - The big run is slow without optimisation, so it is started by hand:
//     cargo test --release -p talkos-core --test friend_memory -- \
//       --ignored --nocapture
//   - Everybody in here is made up, and no model is needed.
// ============================================================================

use std::time::Instant;

use talkos_core::core::assistant::learned::Learned;
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::semantic_search::SemanticSearchService;
use talkos_core::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};

/// Said in this order, spread over the chats.
///
/// Some of it is a wish or a joke, and must not be taken for a fact.
const LIFE: &[&str] = &[
    "I live in Tromso",
    "I work at Northwind",
    "my sister's name is Ingrid",
    "my dog is called Biscuit",
    "I wish I lived in Lisbon",
    "we decided on Madeira for the summer trip",
    "Ingrid works at Contoso",
    "my sister's birthday is March 9",
    "if I worked at Contoso I'd get free coffee",
    "I got a new job at Fabrikam",
    "I'm the king of France lol",
    "actually my sister's birthday is March 8",
    "let's go with Crete for the summer trip instead",
    "I moved to Aarhus last month",
];

/// A question, what the answer must say, and what it must not.
const QUESTIONS: &[(&str, &str, &str)] = &[
    ("where do I live?", "Aarhus", "Tromso"),
    ("what city do I live in", "Aarhus", "Lisbon"),
    ("where did I live before?", "Tromso", "Aarhus"),
    ("where do I work", "Fabrikam", "Northwind"),
    ("who is my employer?", "Fabrikam", "Contoso"),
    ("where did I work before", "Northwind", "Contoso"),
    ("do I still work at Northwind?", "Not any more", ""),
    ("what's my sister's name", "Ingrid", ""),
    ("where does Ingrid work?", "Contoso", "Fabrikam"),
    ("when is my sister's birthday", "March 8", "March 9"),
    ("what's my dog called", "Biscuit", ""),
    ("what's my plan for the summer trip", "Crete", "Madeira"),
];

/// Said once in one chat, and asked for in other words.
const STORIES: &[(&str, &str)] = &[
    (
        "the plumber said the boiler valve was cracked and has to be replaced",
        "what did the plumber say about the boiler",
    ),
    (
        "I left the spare projector cable in the blue cabinet by the stairs",
        "where is the projector cable",
    ),
    (
        "the violin teacher charges less if we book ten lessons at once",
        "violin lessons price",
    ),
    (
        "my sourdough failed because the starter was too cold overnight",
        "why did the sourdough fail",
    ),
    (
        "the landlord agreed to paint the balcony before spring",
        "landlord balcony paint",
    ),
    // This one hides in the middle of a long message about other things.
    (
        "my aunt keeps three beehives behind the mill",
        "what does my aunt keep behind the mill",
    ),
];

/// What fills the chats between the facts. A word from THINGS goes into the
/// braces.
const SMALL_TALK: &[&str] = &[
    "can you open the {} settings",
    "find the {} report from Tuesday",
    "what's a good name for a {} project",
    "how do I rename a {} file",
    "the {} build is slow again",
    "turn the volume down while I read about {}",
    "summarise the {} notes",
    "why does the {} script stop early",
    "move the {} photos to the archive",
];
/// What the small talk is about.
const THINGS: &[&str] = &[
    "garden",
    "invoice",
    "weather",
    "robot",
    "library",
    "budget",
    "guitar",
    "kitchen",
    "network",
    "museum",
    "printer",
    "bicycle",
    "calendar",
    "camera",
    "translation",
    "podcast",
    "chess",
    "tax",
];

/// What came of a run: how many facts and stories were found again, and
/// whether old news was marked as such. `misses` says what went wrong, for a
/// person to read.
struct Outcome {
    facts: usize,
    stories: usize,
    marked: bool,
    misses: Vec<String>,
    slowest_ms: u128,
}

/// Writes this many chats, starts anew, and asks for everything that was said.
/// Returns what came of it.
fn live_through(chats: usize) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("TALKOS_DATA_DIR", dir.path());
    let memory = MemoryCache::at(dir.path().join("memory.db")).unwrap();
    let mut learned = Learned::load(&memory);
    let started = Instant::now();
    for chat in 0..chats {
        let id = memory.create_conversation().unwrap();
        let say = |role: &str, text: &str| {
            memory.add_conversation_message(id, role, text, 12).unwrap();
        };
        for turn in 0..3 {
            // Steps of 7, 5 and 4 mix the lines and the words, and the same
            // number of chats always gives the same chats.
            let thing = THINGS[(chat * 7 + turn * 5) % THINGS.len()];
            let line = SMALL_TALK[(chat + turn * 4) % SMALL_TALK.len()].replace("{}", thing);
            say("user", &line);
            say(
                "assistant",
                &format!("Done with the {thing} one, number {chat}."),
            );
        }
        // Each fact comes at its own point, spread evenly from the first chat
        // to the last.
        if chat % (chats / LIFE.len()) == 0 {
            if let Some(line) = LIFE.get(chat / (chats / LIFE.len())) {
                say("user", line);
                if let Some(lesson) = learned.notice(line) {
                    learned.add(lesson, false, &memory).unwrap();
                }
            }
        }
        if let Some(i) = (0..STORIES.len()).find(|i| chat == chats * (i + 1) / 7) {
            let story = STORIES[i].0;
            if story.starts_with("my aunt") {
                let rest = "The guitar budget and the kitchen notes need a museum podcast. ";
                let rest = rest.repeat(10);
                say("user", &format!("{rest}Oh, and {story}. {rest}"));
            } else {
                say("user", story);
            }
        }
    }
    println!("{chats} chats written in {:?}", started.elapsed());

    let started = Instant::now();
    let search = SemanticSearchService::new();
    let passages = search.index_chats(&memory).unwrap();
    println!("{passages} passages indexed in {:?}", started.elapsed());

    // A new start: everything has to come from the disk.
    let learned = Learned::load(&memory);
    let mut outcome = Outcome {
        facts: 0,
        stories: 0,
        marked: false,
        misses: Vec::new(),
        slowest_ms: 0,
    };
    for (question, right, wrong) in QUESTIONS {
        let answer = learned.recall(question).unwrap_or_default();
        if answer.contains(right) && (wrong.is_empty() || !answer.contains(wrong)) {
            outcome.facts += 1;
        } else {
            outcome.misses.push(format!("{question} -> {answer:?}"));
        }
    }
    let scope = SearchScope {
        sources: Some(vec![SearchSource::Chat]),
        ..SearchScope::default()
    };
    let options = SearchOptions {
        top_k: 3,
        min_score: Some(0.1),
    };
    for (said, question) in STORIES {
        let started = Instant::now();
        let found = search.find(question, &scope, &options, None);
        let took = started.elapsed().as_millis();
        outcome.slowest_ms = outcome.slowest_ms.max(took);
        if found.iter().any(|p| p.text.contains(said)) {
            outcome.stories += 1;
        } else {
            outcome
                .misses
                .push(format!("{question} -> not in the first three"));
        }
    }
    // What a search brings back about the old job is marked as over.
    let old = search.find("work at Northwind", &scope, &options, None);
    outcome.marked = old
        .iter()
        .filter(|p| p.text.contains("Northwind"))
        .all(|p| {
            learned
                .overtaken(&p.text)
                .is_some_and(|now| now.contains("Fabrikam"))
        })
        && old.iter().any(|p| p.text.contains("Northwind"));
    println!(
        "facts {}/{}, stories {}/{}, outdated marked: {}, slowest search {} ms",
        outcome.facts,
        QUESTIONS.len(),
        outcome.stories,
        STORIES.len(),
        outcome.marked,
        outcome.slowest_ms
    );
    for miss in &outcome.misses {
        println!("missed: {miss}");
    }
    outcome
}

/// One test, because where the data lives is set for the whole process.
#[test]
fn remembers_through_a_few_hundred_chats() {
    let outcome = live_through(210);
    assert_eq!(outcome.facts, QUESTIONS.len(), "{:?}", outcome.misses);
    assert_eq!(outcome.stories, STORIES.len(), "{:?}", outcome.misses);
    assert!(outcome.marked);
}

/// The same with thousands of chats, where only the facts have to be complete.
#[test]
#[ignore = "takes a while; see the top of this file"]
fn remembers_through_thousands_of_chats() {
    let outcome = live_through(5_000);
    assert_eq!(outcome.facts, QUESTIONS.len(), "{:?}", outcome.misses);
}

// END OF FILE
