// ============================================================================
// File: talkos-core/tests/st_0703_determinism.rs
// Module: Reindex Determinism (test, started by hand)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Verifies that a reindex of the source code gives the same result when it is
// run twice.
//
//   - It is ignored by default, because it works on the real index of whoever
//     runs it.
//   - How to run it:
//     cargo test -p talkos-core st_0703_verify_determinism -- \
//       --ignored --nocapture
// ============================================================================

use talkos_core::core::semantic_search::reindex::verify_deterministic_reindex;

/// Fails with the reason if the two runs differ.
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

// END OF FILE
