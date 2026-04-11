// ============================================================================
// File: talkos-core/src/core/semantic_search/mod.rs
// Module: Semantic Search
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module provides semantic search capabilities for the TalkOS codebase.
// It handles:
//   - File walking with inclusion/exclusion rules (ST-0003)
//   - Code chunking and embedding generation (future)
//   - Vector similarity search (future)
//
// The indexer is designed to be fast, safe, and relevant by:
//   - Skipping large binaries, build artifacts, and dependencies
//   - Avoiding secrets and sensitive files
//   - Focusing on Rust code and documentation
// ============================================================================

pub mod ast_chunker;
pub mod chunker;
pub mod database;
pub mod history_chunker;
pub mod history_discovery;
pub mod history_indexer;
pub mod history_ingestion;
pub mod indexer;
pub mod log_chunker;
pub mod log_discovery;
pub mod log_indexer;
pub mod log_ingestion;
pub mod reindex;
pub mod service;
pub mod tokenizer;
pub mod vectorizer;

pub use indexer::{
    IndexConfig,
    FileWalkResult,
    SkipStats,
    SkipReason,
    walk_index_roots,
    get_index_dir,
    INDEX_DIR_NAME,
};

pub use chunker::{chunk_file, verify_chunk_lines, Chunk};
pub use history_indexer::index_history;
pub use service::{SemanticSearchService, format_snippet};
pub use tokenizer::tokenize;
pub use vectorizer::{
    vectorize_tokens,
    vectorize_text,
    cosine,
    serialize_f32_le,
    deserialize_f32_le,
    VECTOR_DIMS,
    VECTOR_VERSION,
};
