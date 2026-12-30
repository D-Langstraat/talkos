// ============================================================================
// File: talkos-core/src/core/semantic_search/reindex.rs
// Module: Reindex
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Builds the index of the Rust code from scratch (ST-0703). The shell runs it
// for its option to reindex the code.
//
//   - Everything about Rust files is deleted first, so nothing old is left.
//     Docs, logs, history and chats stay.
//   - chunker.rs cuts the files along their functions and types, or by lines
//     when it can not read a file as Rust.
//   - One file that fails does not stop the others.
//   - Two runs over the same files must give the same chunks.
//     `verify_deterministic_reindex` checks that.
// ============================================================================

use crate::core::semantic_search::chunker::chunk_file;
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::{walk_index_roots, IndexConfig};
use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::SearchSource;
use rusqlite::Connection;

/// What one run did, in numbers.
#[derive(Debug)]
pub struct ReindexStats {
    /// Rust chunks that were there before and are gone now.
    pub chunks_deleted: usize,
    pub files_discovered: usize,
    pub files_chunked: usize,
    /// Files whose chunks know nothing about functions or types. They are
    /// counted in `files_chunked` too.
    pub files_fallback: usize,
    pub files_failed: usize,
    pub chunks_created: usize,
    /// Chunks that know the kind, the name or the module of what they show.
    pub chunks_with_metadata: usize,
}

// ============================================================================
// Public API
// ============================================================================

/// Deletes all Rust chunks, makes them anew and returns what was done. Progress
/// goes to stdout. The caller gets an error when the database or the walk
/// through the folders fails.
pub fn reindex_rust_code() -> Result<ReindexStats, String> {
    let mut stats = ReindexStats {
        chunks_deleted: 0,
        files_discovered: 0,
        files_chunked: 0,
        files_fallback: 0,
        files_failed: 0,
        chunks_created: 0,
        chunks_with_metadata: 0,
    };

    // Step 1: Open database
    let conn = database::open_database().map_err(|e| format!("Failed to open database: {}", e))?;

    // Step 2: Delete all .rs chunks (vectors cascade via FK if foreign_keys=ON)
    // Note: open_database() sets PRAGMA foreign_keys=ON
    println!("Deleting existing Rust chunks...");
    stats.chunks_deleted = delete_rust_chunks(&conn)?;
    println!("Deleted {} Rust chunks", stats.chunks_deleted);

    // Step 2b: Delete .rs file metadata to force fresh mtimes/sizes
    conn.execute(
        "DELETE FROM files WHERE source = 'code' AND path LIKE '%.rs'",
        [],
    )
    .map_err(|e| format!("Failed to delete Rust file metadata: {}", e))?;

    // Step 3: Discover all .rs files
    println!("Discovering Rust files...");
    let config = IndexConfig::default_mvp();
    let walk_result =
        walk_index_roots(&config).map_err(|e| format!("Failed to walk index roots: {}", e))?;

    let rs_files: Vec<_> = walk_result
        .files_to_index
        .into_iter()
        .filter(|f| f.source == SearchSource::Code && f.path_rel.ends_with(".rs"))
        .collect();

    stats.files_discovered = rs_files.len();
    println!("Discovered {} Rust files", stats.files_discovered);

    // Step 4: Chunk, vectorize, and upsert each .rs file
    println!("Reindexing Rust files...");
    for (i, file) in rs_files.iter().enumerate() {
        if i % 10 == 0 {
            println!("  Progress: {}/{}", i, stats.files_discovered);
        }

        // Chunk file (AST with fallback); skip on error instead of aborting
        let chunks = match chunk_file(file) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[ERROR] Failed to chunk {}: {}", file.path_rel, e);
                stats.files_failed += 1;
                continue;
            }
        };

        if chunks.is_empty() {
            eprintln!("[WARN] No chunks for {}", file.path_rel);
            continue;
        }

        // Check if any chunks have symbol metadata (kind OR name OR module_path)
        let has_metadata = chunks
            .iter()
            .any(|c| c.symbol_kind.is_some() || c.symbol_name.is_some() || c.module_path.is_some());
        if !has_metadata {
            stats.files_fallback += 1;
        }

        stats.files_chunked += 1;

        // Vectorize and insert chunks
        for chunk in &chunks {
            // Vectorize
            let vector = vectorize_text(&chunk.text);

            // Insert chunk
            let chunk_id = database::insert_chunk(
                &conn,
                &chunk.id,
                &chunk.source,
                &chunk.workspace,
                &chunk.path,
                chunk.start_line,
                chunk.end_line,
                &chunk.text,
                chunk.symbol_kind.as_deref(),
                chunk.symbol_name.as_deref(),
                chunk.module_path.as_deref(),
                chunk.time_start_utc_ms,         // v4
                chunk.time_end_utc_ms,           // v4
                chunk.source_subtype.as_deref(), // v4
                chunk.byte_start,                // v4
                chunk.byte_end,                  // v4
            )
            .map_err(|e| format!("Failed to insert chunk: {}", e))?;

            // Insert vector
            database::insert_vector(&conn, &chunk_id, VECTOR_DIMS, &vector, VECTOR_VERSION)
                .map_err(|e| format!("Failed to insert vector: {}", e))?;

            stats.chunks_created += 1;

            // Count metadata: kind OR name OR module_path
            if chunk.symbol_kind.is_some()
                || chunk.symbol_name.is_some()
                || chunk.module_path.is_some()
            {
                stats.chunks_with_metadata += 1;
            }
        }

        // Update file metadata (mtime, size)
        database::upsert_file_metadata(
            &conn,
            &file.source,
            &file.workspace,
            &file.path_rel,
            file.mtime_ns,
            file.size_bytes,
        )
        .map_err(|e| format!("Failed to update file metadata: {}", e))?;
    }

    println!("Reindex complete!");
    println!("  Chunks deleted: {}", stats.chunks_deleted);
    println!("  Files discovered: {}", stats.files_discovered);
    println!("  Files chunked: {}", stats.files_chunked);
    println!(
        "  Files fell back to line chunker: {}",
        stats.files_fallback
    );
    println!("  Files failed to chunk: {}", stats.files_failed);
    println!("  Chunks created: {}", stats.chunks_created);
    println!(
        "  Chunks with symbol metadata: {}",
        stats.chunks_with_metadata
    );

    Ok(stats)
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Deletes the chunks of all Rust files and returns how many there were. Their
/// vectors go with them, because `open_database` turns foreign keys on.
fn delete_rust_chunks(conn: &Connection) -> Result<usize, String> {
    let deleted = conn
        .execute(
            r#"
            DELETE FROM chunks
            WHERE source = 'code' AND path LIKE '%.rs'
            "#,
            [],
        )
        .map_err(|e| format!("Failed to delete Rust chunks: {}", e))?;

    Ok(deleted)
}

// ============================================================================
// Integration Points: Determinism Check
// ============================================================================

/// Runs the reindex twice and compares the results.
///
/// Returns an error that says what differs. This works on the real index, so
/// it is meant for tests.
pub fn verify_deterministic_reindex() -> Result<(), String> {
    // Run reindex twice
    let stats1 = reindex_rust_code()?;
    let ids1 = fetch_chunk_fingerprint()?;

    let stats2 = reindex_rust_code()?;
    let ids2 = fetch_chunk_fingerprint()?;

    // Compare stats
    if stats1.chunks_created != stats2.chunks_created {
        return Err(format!(
            "Non-deterministic: first run created {} chunks, second run created {}",
            stats1.chunks_created, stats2.chunks_created
        ));
    }

    // Compare fingerprints (id already includes chunker_version via hash)
    if ids1 != ids2 {
        return Err("Non-deterministic: chunk fingerprints differ between runs".to_string());
    }

    println!("✅ Determinism check passed: {} chunks", ids1.len());
    Ok(())
}

/// What has to be the same in both runs: (id, path, start_line, end_line,
/// symbol_kind, symbol_name, module_path)
type ChunkFingerprint = (
    String,
    String,
    u32,
    u32,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Returns the fingerprint of every Rust chunk in the index, ordered by id.
fn fetch_chunk_fingerprint() -> Result<Vec<ChunkFingerprint>, String> {
    let conn = database::open_database().map_err(|e| format!("Failed to open database: {}", e))?;

    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, path, start_line, end_line, symbol_kind, symbol_name, module_path
            FROM chunks
            WHERE source = 'code' AND path LIKE '%.rs'
            ORDER BY id
            "#,
        )
        .map_err(|e| format!("Failed to prepare query: {}", e))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? as u32,
                row.get::<_, i64>(3)? as u32,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| format!("Failed to query chunks: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to collect chunk fingerprints: {}", e))?;

    Ok(rows)
}

// END OF FILE
