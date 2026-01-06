//! ST-0703 determinism test (ignored by default).
//! Verifies that reindex produces identical results when run twice.
//!
//! How to run:
//!   cargo test -p talkos-core st_0703_determinism -- --ignored --nocapture

use talkos_core::core::semantic_search::reindex::verify_deterministic_reindex;

#[test]
#[ignore]
fn st_0703_verify_determinism() {
    match verify_deterministic_reindex() {
        Ok(_) => {
            println!("✅ Determinism check passed");
        }
        Err(e) => {
            panic!("❌ Determinism check failed: {}", e);
        }
    }
}

