// ============================================================================
// File: talkos-core/src/core/semantic_search/service.rs
// Module: Semantic Search Service
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The SemanticSearchService is responsible for executing semantic search
// queries over the codebase. It owns the search behavior and can be
// extended with database handles, vector backends, and configuration
// in future milestones.
//
// For ST-0103, this is a stub implementation that returns empty or fake
// results for testing purposes.
//
// ST-0206: Implements build_index() for persistent semantic index.
// ============================================================================

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::semantic_search::chunker::chunk_file;
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::{IndexConfig, FileToIndex, walk_index_roots};
use crate::core::semantic_search::vectorizer::{vectorize_text, DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::{SearchOptions, SearchResult, SearchScope, SearchSource};

/// Semantic Search Service
///
/// Handles semantic search queries over the codebase. This service is
/// designed to be shared across threads via Arc.
pub struct SemanticSearchService {
    // Future: database handles, vector backend, config, etc.
    // For ST-0103, we keep it minimal as a stub.
    /// Query counter to verify service instance is shared (ST-0103 test)
    query_count: AtomicU64,
}

impl SemanticSearchService {
    /// Create a new SemanticSearchService instance.
    pub fn new() -> Self {
        SemanticSearchService {
            query_count: AtomicU64::new(0),
        }
    }

    /// Execute a semantic search query.
    ///
    /// # Arguments
    /// * `query` - The search query string
    /// * `scope` - Search scope filters (sources, workspace, path_prefix)
    /// * `options` - Search options (top_k, min_score)
    ///
    /// # Returns
    /// A vector of search results, ordered by relevance (highest first).
    ///
    /// # ST-0103 Stub Behavior
    /// - If query contains "fake", returns one fake result for testing
    /// - Otherwise, returns empty results
    pub fn query(
        &self,
        query: &str,
        scope: &SearchScope,
        options: &SearchOptions,
    ) -> Vec<SearchResult> {
        // ST-0103: Stub implementation
        // TODO: Replace with actual semantic search logic in future milestones

        // Increment query counter to verify service instance is shared
        let count = self.query_count.fetch_add(1, Ordering::Relaxed) + 1;

        // Debug: log the query (can be removed or gated behind debug flag later)
        eprintln!(
            "[SemanticSearchService] Query #{}: \"{}\", scope: {:?}, options: {:?}",
            count, query, scope, options
        );

        // Return fake result if query contains "fake" (for testing)
        if query.contains("fake") {
            vec![SearchResult {
                source: SearchSource::Code,
                path: "talkos-core/src/core/tts/router.rs".to_string(),
                workspace: Some("talkos-core".to_string()),
                start_line: 40,
                end_line: 120,
                score: 0.78,
                snippet: "TTS router selects backend based on config...".to_string(),
            }]
        } else {
            vec![] // Empty results for normal stub
        }
    }
}

impl SemanticSearchService {
    /// Build the semantic search index (ST-0206).
    ///
    /// This function:
    ///   1. Discovers files using ST-0202
    ///   2. For each file: chunks (ST-0203) -> vectorizes (ST-0205) -> stores
    ///   3. Deletes stale chunks per file (targeted)
    ///   4. Returns summary statistics
    ///
    /// The index build is idempotent: running twice yields the same chunk/vector counts.
    pub fn build_index(&self, _repo_root: &Path) -> Result<IndexSummary, IndexError> {
        // Open database
        let mut conn = database::open_database()
            .map_err(|e| IndexError::Database(e.to_string()))?;

        // Discover files (ST-0202)
        let config = IndexConfig::default_mvp();
        let walk_result = walk_index_roots(&config)
            .map_err(|e| IndexError::Discovery(e))?;

        let mut summary = IndexSummary {
            files_discovered: walk_result.files_to_index.len(),
            files_processed: 0,
            files_skipped: 0,
            files_skipped_unchanged: 0,
            files_removed: 0,
            chunks_generated: 0,
            chunks_upserted: 0,
            chunks_deleted_stale: 0,
            vectors_upserted: 0,
            skip_reasons: HashMap::new(),
        };

        // Process each file in stable order
        for file in &walk_result.files_to_index {
            // Check if file is unchanged (ST-0207)
            match database::check_file_unchanged(
                &conn,
                &file.source,
                &file.workspace,
                &file.path_rel,
                file.mtime_ns,
                file.size_bytes,
            ) {
                Ok(Some(_)) => {
                    // File is unchanged, skip processing
                    summary.files_skipped_unchanged += 1;
                    continue;
                }
                Ok(None) => {
                    // File is new or changed, process it
                }
                Err(_) => {
                    // Error checking (treat as changed to be safe)
                }
            }

            match self.process_file(&mut conn, file) {
                Ok(file_summary) => {
                    summary.files_processed += 1;
                    summary.chunks_generated += file_summary.chunks_generated;
                    summary.chunks_upserted += file_summary.chunks_upserted;
                    summary.chunks_deleted_stale += file_summary.chunks_deleted_stale;
                    summary.vectors_upserted += file_summary.vectors_upserted;

                    // Upsert file metadata after successful processing
                    if let Err(e) = database::upsert_file_metadata(
                        &conn,
                        &file.source,
                        &file.workspace,
                        &file.path_rel,
                        file.mtime_ns,
                        file.size_bytes,
                    ) {
                        // Log but don't fail the whole build
                        eprintln!("Warning: Failed to upsert file metadata for {}: {}", file.path_rel, e);
                    }
                }
                Err(e) => {
                    summary.files_skipped += 1;
                    let reason = e.to_string();
                    *summary.skip_reasons.entry(reason.clone()).or_insert(0) += 1;
                }
            }
        }

        // Clean up deleted files (ST-0207)
        let current_files: Vec<_> = walk_result
            .files_to_index
            .iter()
            .map(|f| (f.source.clone(), f.workspace.clone(), f.path_rel.clone()))
            .collect();

        match database::cleanup_deleted_files(&mut conn, &current_files) {
            Ok(removed) => {
                summary.files_removed = removed;
            }
            Err(e) => {
                eprintln!("Warning: Failed to cleanup deleted files: {}", e);
            }
        }

        Ok(summary)
    }

    /// Process a single file: chunk -> vectorize -> store.
    ///
    /// Wraps all DB operations in a transaction per file.
    fn process_file(
        &self,
        conn: &mut rusqlite::Connection,
        file: &FileToIndex,
    ) -> Result<FileSummary, IndexError> {
        // Chunk file (ST-0203) - chunk_file reads the file internally
        let chunks = chunk_file(file)
            .map_err(|e| IndexError::Chunking(format!("Failed to chunk {}: {}", file.path_rel, e)))?;

        let mut file_summary = FileSummary {
            chunks_generated: chunks.len(),
            chunks_upserted: 0,
            chunks_deleted_stale: 0,
            vectors_upserted: 0,
        };

        // Start transaction
        let tx = conn.transaction()
            .map_err(|e| IndexError::Database(format!("Failed to start transaction: {}", e)))?;

        // Collect new chunk IDs
        let new_chunk_ids: Vec<String> = chunks.iter().map(|c| c.id.clone()).collect();

        // Upsert chunks and vectors
        for chunk in &chunks {
            // Upsert chunk
            let chunk_id = database::insert_chunk(
                &tx,
                &chunk.source,
                &chunk.workspace,
                &chunk.path,
                chunk.start_line,
                chunk.end_line,
                &chunk.text,
            )
            .map_err(|e| IndexError::Database(format!("Failed to upsert chunk: {}", e)))?;

            file_summary.chunks_upserted += 1;

            // Vectorize chunk text (ST-0205)
            let vector = vectorize_text(&chunk.text);

            // Upsert vector (insert_vector handles serialization internally)
            database::insert_vector(&tx, &chunk_id, DIMS, &vector, VECTOR_VERSION)
                .map_err(|e| IndexError::Database(format!("Failed to upsert vector: {}", e)))?;

            file_summary.vectors_upserted += 1;
        }

        // Delete stale chunks for this file
        let deleted = database::delete_stale_chunks_for_file(
            &tx,
            &file.source,
            &file.workspace,
            &file.path_rel,
            &new_chunk_ids,
        )
        .map_err(|e| IndexError::Database(format!("Failed to delete stale chunks: {}", e)))?;

        file_summary.chunks_deleted_stale = deleted;

        // Commit transaction
        tx.commit()
            .map_err(|e| IndexError::Database(format!("Failed to commit transaction: {}", e)))?;

        Ok(file_summary)
    }
}

impl Default for SemanticSearchService {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Index Summary Types
// ============================================================================

/// Summary of index build operation (ST-0206, ST-0207)
#[derive(Debug, Clone)]
pub struct IndexSummary {
    /// Total files discovered
    pub files_discovered: usize,
    /// Files successfully processed (changed/new)
    pub files_processed: usize,
    /// Files skipped (with errors)
    pub files_skipped: usize,
    /// Files skipped because unchanged (ST-0207)
    pub files_skipped_unchanged: usize,
    /// Files removed (deleted from filesystem, ST-0207)
    pub files_removed: usize,
    /// Total chunks generated
    pub chunks_generated: usize,
    /// Total chunks upserted
    pub chunks_upserted: usize,
    /// Total chunks deleted (stale)
    pub chunks_deleted_stale: usize,
    /// Total vectors upserted
    pub vectors_upserted: usize,
    /// Skip reasons and their counts
    pub skip_reasons: HashMap<String, usize>,
}

/// Per-file processing summary
#[derive(Debug, Clone)]
struct FileSummary {
    chunks_generated: usize,
    chunks_upserted: usize,
    chunks_deleted_stale: usize,
    vectors_upserted: usize,
}

// ============================================================================
// Error Types
// ============================================================================

/// Error type for index operations
#[derive(Debug)]
pub enum IndexError {
    /// Database operation failed
    Database(String),
    /// File discovery failed
    Discovery(String),
    /// File read failed
    FileRead(String),
    /// Chunking failed
    Chunking(String),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IndexError::Database(msg) => write!(f, "Database error: {}", msg),
            IndexError::Discovery(msg) => write!(f, "Discovery error: {}", msg),
            IndexError::FileRead(msg) => write!(f, "File read error: {}", msg),
            IndexError::Chunking(msg) => write!(f, "Chunking error: {}", msg),
        }
    }
}

impl std::error::Error for IndexError {}

