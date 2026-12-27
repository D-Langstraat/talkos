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
pub mod chat_indexer;
pub mod chunker;
pub mod database;
pub mod history_chunker;
pub mod history_discovery;
pub mod history_indexer;
pub mod history_ingestion;
pub mod hnsw;
pub mod indexer;
pub mod log_chunker;
pub mod log_discovery;
pub mod log_indexer;
pub mod log_ingestion;
pub mod meaning;
mod packed;
pub mod reindex;
pub mod service;
pub mod tokenizer;
pub mod vectorizer;

pub use indexer::{walk_index_roots, FileWalkResult, IndexConfig, SkipReason, SkipStats};

pub use chunker::{chunk_file, verify_chunk_lines, Chunk};
pub use history_indexer::index_history;
pub use service::{format_snippet, SemanticSearchService};
pub use tokenizer::tokenize;
pub use vectorizer::{
    cosine, deserialize_f32_le, serialize_f32_le, vectorize_text, vectorize_tokens, VECTOR_DIMS,
    VECTOR_VERSION,
};
