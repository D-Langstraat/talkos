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

pub mod chunker;
pub mod database;
pub mod indexer;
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
pub use service::{SemanticSearchService, IndexSummary, IndexError};
pub use tokenizer::tokenize;
pub use database::{count_chunks, count_vectors, get_db_path};
pub use vectorizer::{
    vectorize_tokens,
    vectorize_text,
    cosine,
    serialize_f32_le,
    deserialize_f32_le,
    DIMS,
    VECTOR_VERSION,
};
