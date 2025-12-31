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
// ============================================================================

use std::sync::atomic::{AtomicU64, Ordering};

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

impl Default for SemanticSearchService {
    fn default() -> Self {
        Self::new()
    }
}

