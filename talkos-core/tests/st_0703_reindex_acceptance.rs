// ============================================================================
// File: talkos-core/tests/st_0703_reindex_acceptance.rs
// Module: Reindex Acceptance (test, started by hand)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Checks that a search for the name of a function or a type leads to the file
// it is in, and that the index knows such names.
//
//   - It is ignored by default. It needs an index of the source code, so a
//     reindex has to come first.
//   - It also needs the list tests/fixtures/st_0703_symbols.json, which is not
//     in the repository. Without that file it fails at once.
//   - How to run it:
//     cargo test -p talkos-core st_0703_acceptance -- --ignored --nocapture
// ============================================================================

use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use talkos_core::core::semantic_search::database;
use talkos_core::core::semantic_search::service::SemanticSearchService;
use talkos_core::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};

/// One line of that list: a name, and the path of the file it is in.
#[derive(Debug, Deserialize)]
struct SymbolCase {
    symbol: String,
    expected_path: String,
}

/// Reads the list. It panics when the file is missing or can not be read.
fn load_fixture() -> Vec<SymbolCase> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_path = manifest_dir.join("tests/fixtures/st_0703_symbols.json");
    let content =
        fs::read_to_string(&fixture_path).expect("failed to read st_0703_symbols.json fixture");
    serde_json::from_str(&content).expect("failed to parse st_0703_symbols.json fixture")
}

/// At least eight names have their file among the first three results, and
/// nine of ten pieces of Rust code know the name of what is in them.
#[test]
#[ignore]
fn st_0703_acceptance_top3_exact_path() {
    let cases = load_fixture();
    let service = SemanticSearchService::new();
    let scope = SearchScope {
        sources: Some(vec![SearchSource::Code]), // limit to code results
        workspace: None,
        path_prefix: None,
        min_time_utc_ms: None,
        max_time_utc_ms: None,
    };
    let options = SearchOptions {
        top_k: 5,
        min_score: None,
    };

    let mut total = 0;
    let mut exact_hits = 0;

    for case in cases {
        total += 1;
        let results = service.query(&case.symbol, &scope, &options);
        let mut exact = false;

        for r in results.iter().take(3) {
            if normalize_path(&r.path) == normalize_path(&case.expected_path) {
                exact = true;
                break;
            }
        }

        if exact {
            exact_hits += 1;
        }

        println!(
            "{} => exact_path_in_top3={}, results_returned={}",
            case.symbol,
            exact,
            results.len()
        );
    }

    println!(
        "Summary: {} exact path hits out of {} (threshold: 8)",
        exact_hits, total
    );

    assert!(
        exact_hits >= 8,
        "Expected at least 8/10 symbols to have an exact path in top 3"
    );

    // DB-level check: ensure most Rust chunks have symbol metadata (AST chunking landed)
    let conn = database::open_database().expect("failed to open semantic search DB");
    let total_rs: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM chunks WHERE source = 'code' AND path LIKE '%.rs'",
            [],
            |row| row.get(0),
        )
        .expect("failed to count code chunks");
    if total_rs == 0 {
        panic!("No Rust chunks found in DB; ensure --reindex-code was run before this test");
    }
    let with_meta: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM chunks WHERE source = 'code' AND path LIKE '%.rs' AND (symbol_kind IS NOT NULL OR symbol_name IS NOT NULL OR module_path IS NOT NULL)",
            [],
            |row| row.get(0),
        )
        .expect("failed to count metadata chunks");

    println!(
        "Metadata coverage: {}/{} Rust chunks have symbol_kind ({}%)",
        with_meta,
        total_rs,
        (with_meta as f64 / total_rs as f64) * 100.0
    );

    assert!(
        with_meta * 10 >= total_rs * 9, // >= 90%
        "Expected at least 90% of Rust chunks to have symbol metadata after reindex"
    );
}

/// Returns a path without "./" or "/" in front and with "/" between the
/// folders, so that two ways to write the same one are equal.
fn normalize_path(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    while s.starts_with("./") {
        s = s.trim_start_matches("./").to_string();
    }
    while s.starts_with('/') {
        s = s.trim_start_matches('/').to_string();
    }
    s
}

// END OF FILE
