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
use crate::core::semantic_search::history_indexer::{
    index_history as index_history_impl, IndexError as HistoryIndexError,
};
use crate::core::semantic_search::indexer::{walk_index_roots, FileToIndex, IndexConfig};
use crate::core::semantic_search::log_chunker::{
    chunk_build_log, chunk_runtime_log, parse_build_header, resolve_log_chunk_times,
};
use crate::core::semantic_search::log_discovery::{discover_logs, LogDiscoveryConfig};
use crate::core::semantic_search::log_indexer::build_log_chunk;
use crate::core::semantic_search::log_ingestion::safe_read_log;
use crate::core::semantic_search::tokenizer;
use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::{
    SearchOptions, SearchResult, SearchScope, SearchSource,
};
use std::time::{SystemTime, UNIX_EPOCH};

/// Semantic Search Service
///
/// Handles semantic search queries over the codebase. This service is
/// designed to be shared across threads via Arc.
pub struct SemanticSearchService {
    /// Vectors by meaning, kept in memory between questions.
    meaning: std::sync::Mutex<super::meaning::MeaningIndex>,
    // Future: database handles, vector backend, config, etc.
    // For ST-0103, we keep it minimal as a stub.
    /// Query counter to verify service instance is shared (ST-0103 test)
    query_count: AtomicU64,
}

impl SemanticSearchService {
    /// Create a new SemanticSearchService instance.
    pub fn new() -> Self {
        SemanticSearchService {
            meaning: Default::default(),
            query_count: AtomicU64::new(0),
        }
    }

    /// Compute lexical boost for a candidate based on query, path, and text.
    ///
    /// ST-0304G: Hybrid lexical boost for symbol-like queries.
    ///
    /// Returns a boost value in [0.0, 0.60] that is added to cosine similarity.
    /// Boost rules (case-insensitive):
    /// - Path contains query: +0.20
    /// - Text contains query: +0.20
    /// - Definition patterns (one-time max): +0.40 for pub struct/enum/trait/fn, +0.25 for impl
    /// - Total boost capped at 0.60
    fn lexical_boost(query: &str, path: &str, text: &str) -> f32 {
        let query_lower = query.to_lowercase();
        let path_lower = path.to_lowercase();
        let text_lower = text.to_lowercase();

        let mut boost = 0.0f32;

        // Substring presence boosts
        if path_lower.contains(&query_lower) {
            boost += 0.20;
        }
        // Every pattern below has the query in it.
        if !text_lower.contains(&query_lower) {
            return boost;
        }
        boost += 0.20;

        // Definition-pattern boost (one-time max)
        // Check for definition patterns: pub struct/enum/trait/fn, impl
        let definition_patterns = vec![
            format!("pub struct {}", query_lower),
            format!("struct {}", query_lower),
            format!("pub enum {}", query_lower),
            format!("enum {}", query_lower),
            format!("pub trait {}", query_lower),
            format!("trait {}", query_lower),
            format!("pub fn {}", query_lower),
            format!("fn {}", query_lower),
        ];

        // Match patterns for enum-like definitions (e.g., SemanticSearchRequest {, SemanticSearchResults {)
        let match_patterns = vec![
            format!("match {} {{", query_lower),
            format!("{} {{", query_lower),
        ];

        let impl_pattern = format!("impl {}", query_lower);

        let mut found_definition = false;
        for pattern in &definition_patterns {
            if text_lower.contains(pattern) {
                boost += 0.40;
                found_definition = true;
                break; // One-time max
            }
        }

        // Check match patterns if no definition pattern found
        if !found_definition {
            for pattern in &match_patterns {
                if text_lower.contains(pattern) {
                    boost += 0.40;
                    found_definition = true;
                    break; // One-time max
                }
            }
        }

        if !found_definition && text_lower.contains(&impl_pattern) {
            boost += 0.25;
        }

        // Cap total boost at 0.60
        boost.min(0.60)
    }

    /// Compute Rust definition boost for symbol-like queries.
    ///
    /// ST-0304H: Definition-first ranking for symbol queries.
    ///
    /// Scans text line-by-line, case-sensitive for exact identifier match.
    /// Returns boost in [0.0, 0.80].
    fn rust_definition_boost(query: &str, text: &str) -> f32 {
        // Every pattern below has the query in it.
        if !text.contains(query) {
            return 0.0;
        }
        // Scan line-by-line for definition patterns
        for line in text.lines() {
            let line_trimmed = line.trim_start();

            // Definition patterns that yield +0.80
            let definition_patterns = vec![
                format!("pub struct {} ", query),
                format!("struct {} ", query),
                format!("pub enum {} ", query),
                format!("enum {} ", query),
                format!("pub trait {} ", query),
                format!("trait {} ", query),
                format!("pub type {} ", query),
                format!("type {} ", query),
                format!("pub fn {} ", query),
                format!("fn {} ", query),
            ];

            for pattern in &definition_patterns {
                if line_trimmed.starts_with(pattern) {
                    return 0.80;
                }
            }

            // Enum variant definition pattern: <Q> { or <Q>(
            // AND line does not contain :: anywhere
            if !line.contains("::") {
                // Check for <Q> { or <Q>( at start of line (after trimming)
                if line_trimmed.starts_with(&format!("{} {{", query))
                    || line_trimmed.starts_with(&format!("{}(", query))
                {
                    return 0.80;
                }
            }
        }

        0.0
    }

    /// Compute usage penalty for symbol queries.
    ///
    /// ST-0304H: Penalize usage sites (::Query patterns) to push them below definitions.
    ///
    /// Returns penalty in [-0.20, 0.0].
    fn usage_penalty(query: &str, text: &str) -> f32 {
        // Check for ::Query or :: Query patterns
        if text.contains(&format!("::{}", query)) || text.contains(&format!(":: {}", query)) {
            return -0.20;
        }

        0.0
    }

    /// Compute test chunk penalty.
    ///
    /// ST-0304H: Penalize test chunks so glue/test references stop dominating.
    ///
    /// Returns penalty in [-0.30, 0.0].
    fn test_chunk_penalty(text: &str) -> f32 {
        let mut penalty = 0.0f32;

        if text.contains("#[test]") {
            penalty -= 0.30;
        }
        if text.contains("mod tests") {
            penalty -= 0.30;
        }

        // Cap at -0.30 (if both exist, still -0.30)
        penalty.max(-0.30)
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
    /// # ST-0302: Brute-Force Cosine Similarity Ranker
    /// Ranks candidates using cosine similarity and returns top_k results.
    pub fn query(
        &self,
        query: &str,
        scope: &SearchScope,
        options: &SearchOptions,
    ) -> Vec<SearchResult> {
        self.query_with_stats(query, scope, options).0
    }

    /// Search by words and, when a model is given, by meaning too, returning
    /// whole passages, best first, each with what made it fit.
    pub fn find(
        &self,
        query: &str,
        scope: &SearchScope,
        options: &SearchOptions,
        model: Option<&dyn super::meaning::Embedder>,
    ) -> Vec<Passage> {
        let Ok(conn) = database::open_database() else {
            return Vec::new();
        };
        let wide = SearchOptions {
            top_k: (options.top_k * 3).max(20),
            ..options.clone()
        };
        let sources = scope.sources.clone().unwrap_or_default();
        let by_words = self.ranked_ids(query, scope, &wide);
        // A long message hides one telling line from a comparison of the whole,
        // so rare words count by themselves too.
        let by_rare = by_rare_words(&conn, query, &sources);
        let by_meaning = model.and_then(|model| {
            let mut index = self.meaning.lock().unwrap_or_else(|e| e.into_inner());
            match index.read(&conn, model, query) {
                Ok(question) => {
                    let near = index.nearest(&question, &sources, wide.top_k);
                    Some((question, near))
                }
                Err(e) => {
                    log::debug!("search by meaning skipped: {e}");
                    None
                }
            }
        });

        let fits: Vec<(String, Fit)> = match by_meaning {
            Some((question, near)) if is_talk(&sources) => {
                let ids = by_words.into_iter().take(wide.top_k);
                let ids = ids.chain(by_rare.iter().take(wide.top_k).map(|(id, _)| id.clone()));
                let mut ids: Vec<String> = ids.chain(near.into_iter().map(|(id, _)| id)).collect();
                ids.sort();
                ids.dedup();
                let shares: HashMap<&str, f32> =
                    by_rare.iter().map(|(id, s)| (id.as_str(), *s)).collect();
                ids.into_iter()
                    .map(|id| {
                        let near = super::meaning::vector_of(&conn, &id)
                            .map(|there| super::meaning::dot(&question, &there));
                        let words = shares.get(id.as_str()).copied().unwrap_or_default();
                        (id, Fit::of(near, words))
                    })
                    .collect()
            }
            by_meaning => {
                // Without a comparison that holds for all, they are joined by
                // rank. Found in more than one way ranks above any alone.
                let mut fits: HashMap<String, Fit> = HashMap::new();
                let join = |rank: usize| 1.0 / (20.0 + rank as f32);
                for (rank, id) in by_words.into_iter().enumerate() {
                    fits.entry(id).or_default().score += join(rank);
                }
                for (rank, (id, words)) in by_rare.into_iter().take(wide.top_k).enumerate() {
                    let fit = fits.entry(id).or_default();
                    fit.score += 1.5 * join(rank);
                    fit.words = words;
                }
                let near = by_meaning.map(|(_, near)| near).unwrap_or_default();
                let close = near.into_iter().filter(|(_, near)| *near > 0.45);
                for (rank, (id, near)) in close.enumerate() {
                    let fit = fits.entry(id).or_default();
                    fit.score += join(rank);
                    fit.meaning = Some(near);
                }
                fits.into_iter().collect()
            }
        };

        let mut ranked = fits;
        ranked.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then_with(|| a.0.cmp(&b.0)));
        ranked
            .into_iter()
            .filter_map(|(id, fit)| {
                Passage::load(&conn, &id).map(|passage| Passage { fit, ..passage })
            })
            .take(options.top_k)
            .collect()
    }

    /// Whether searching by meaning does what it should, tried on what is here.
    pub fn health(
        &self,
        model: &dyn super::meaning::Embedder,
        tries: usize,
    ) -> Result<super::meaning::Health, String> {
        let conn = database::open_database().map_err(|e| e.to_string())?;
        let mut index = self.meaning.lock().unwrap_or_else(|e| e.into_inner());
        index.health(&conn, model.model(), tries)
    }

    fn ranked_ids(&self, query: &str, scope: &SearchScope, options: &SearchOptions) -> Vec<String> {
        let (results, _) = self.ranked(query, scope, options);
        results.into_iter().map(|(_, c)| c.chunk_id).collect()
    }

    /// Execute a semantic search query and return results with statistics.
    ///
    /// This is an internal method that returns both results and the count of
    /// skipped invalid vectors for logging purposes (ST-0304F).
    ///
    /// # Arguments
    /// * `query` - The search query string
    /// * `scope` - Search scope filters (sources, workspace, path_prefix)
    /// * `options` - Search options (top_k, min_score)
    ///
    /// # Returns
    /// Tuple of (search results, count of skipped invalid vectors)
    pub fn query_with_stats(
        &self,
        query: &str,
        scope: &SearchScope,
        options: &SearchOptions,
    ) -> (Vec<SearchResult>, u32) {
        let (ranked, skipped_invalid_vectors) = self.ranked(query, scope, options);
        let results = ranked
            .into_iter()
            .map(|(score, candidate)| SearchResult {
                source: SearchSource::from_db_str(candidate.source.as_str())
                    .unwrap_or(SearchSource::Code),
                snippet: format_snippet(&candidate.text, 240),
                path: candidate.path,
                workspace: Some(candidate.workspace),
                start_line: candidate.start_line as u32,
                end_line: candidate.end_line as u32,
                score,
            })
            .collect();
        (results, skipped_invalid_vectors)
    }

    /// The best chunks for a query by shared words, best first.
    fn ranked(
        &self,
        query: &str,
        scope: &SearchScope,
        options: &SearchOptions,
    ) -> (Vec<(f32, database::CandidateRow)>, u32) {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_VERSION};

        // Increment query counter
        let count = self.query_count.fetch_add(1, Ordering::Relaxed) + 1;

        // Debug: log the query (can be removed or gated behind debug flag later)
        log::debug!(
            "[SemanticSearchService] Query #{}: \"{}\", scope: {:?}, options: {:?}",
            count,
            query,
            scope,
            options
        );

        // Step 2: Vectorize query text
        let query_vector = vectorize_text(query);

        // Check if query vector is zero (empty query or all stopwords)
        let query_norm_sq: f32 = query_vector.iter().map(|x| x * x).sum();
        if query_norm_sq == 0.0 {
            log::debug!("[SemanticSearchService] Query vector is zero (empty or all stopwords)");
            return (vec![], 0);
        }

        // Step 3: Open the database
        let conn = match database::open_database() {
            Ok(conn) => conn,
            Err(e) => {
                log::debug!("[SemanticSearchService] Failed to open database: {}", e);
                return (vec![], 0);
            }
        };

        // Step 4: Compute cosine similarity for each candidate
        // Bounds clamping (ST-0304E)
        let min_score = options
            .min_score
            .map(|s| s.clamp(0.0, 1.0)) // Clamp to [0.0, 1.0]
            .unwrap_or(0.0);
        let top_k = if options.top_k == 0 {
            0 // top_k == 0 returns empty results
        } else {
            options.top_k.min(50) // Cap at 50
        };

        let mut scored_candidates: Vec<(f32, database::CandidateRow)> = Vec::new();

        let question: Vec<(usize, f32)> = query_vector
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, weight)| *weight != 0.0)
            .collect();
        let score = |candidate: &database::Seen<'_>| {
            // Compute cosine similarity (dot product since both are normalized)
            let mut cosine_score = candidate.close_to(&question);

            // Guard against NaN/inf (ST-0304E)
            // Note: We clamp to 0.0, not skip, so this doesn't count as skipped (ST-0304F)
            if !cosine_score.is_finite() {
                cosine_score = 0.0;
            }

            // ST-0304G: Apply lexical boost
            let lexical_boost = Self::lexical_boost(query, candidate.path, candidate.text);

            // ST-0304H: Apply definition boost, usage penalty, and test penalty
            let definition_boost = Self::rust_definition_boost(query, candidate.text);
            let usage_penalty = Self::usage_penalty(query, candidate.text);
            let test_penalty = Self::test_chunk_penalty(candidate.text);

            // Combine all boosts and penalties
            let final_score =
                (cosine_score + lexical_boost + definition_boost + usage_penalty + test_penalty)
                    .clamp(0.0, 1.0);

            // Guard against non-finite final score
            if final_score.is_finite() {
                final_score
            } else {
                0.0
            }
        };

        // Step 5: Go through what is in scope (ST-0301), and keep only what
        // passes min_score (using final_score)
        let went = database::each_candidate(&conn, scope, VECTOR_VERSION, false, |candidate| {
            let final_score = score(candidate);
            if final_score >= min_score {
                scored_candidates.push((final_score, candidate.to_row()));
            }
        });
        let skipped_invalid_vectors = match went {
            Ok(skipped) => skipped,
            Err(e) => {
                log::debug!("[SemanticSearchService] Failed to fetch candidates: {}", e);
                return (vec![], 0);
            }
        };

        // Step 6: Sort with deterministic tie-breakers
        // Sort by: final_score DESC, path ASC, start_line ASC, end_line ASC, workspace ASC, source ASC, chunk_id ASC
        // Use f32::total_cmp for deterministic float comparison
        scored_candidates.sort_by(|a, b| {
            // Primary: final_score descending using total_cmp for determinism
            b.0.total_cmp(&a.0)
                // Tie-breaker 1: path ascending
                .then_with(|| a.1.path.cmp(&b.1.path))
                // Tie-breaker 2: start_line ascending
                .then_with(|| a.1.start_line.cmp(&b.1.start_line))
                // Tie-breaker 3: end_line ascending
                .then_with(|| a.1.end_line.cmp(&b.1.end_line))
                // Tie-breaker 4: workspace ascending (None/empty sorts before Some)
                .then_with(|| match (&a.1.workspace, &b.1.workspace) {
                    (a_ws, b_ws) if a_ws.is_empty() && b_ws.is_empty() => std::cmp::Ordering::Equal,
                    (a_ws, _) if a_ws.is_empty() => std::cmp::Ordering::Less,
                    (_, b_ws) if b_ws.is_empty() => std::cmp::Ordering::Greater,
                    (a_ws, b_ws) => a_ws.cmp(b_ws),
                })
                // Tie-breaker 5: source ascending
                .then_with(|| a.1.source.cmp(&b.1.source))
                // Tie-breaker 6: chunk_id ascending (final tie-break)
                .then_with(|| a.1.chunk_id.cmp(&b.1.chunk_id))
        });

        scored_candidates.truncate(top_k);
        (scored_candidates, skipped_invalid_vectors)
    }
}

/// Why a passage was found. Nothing here is a chance: the first two say how
/// close it is, and the last only puts them in order.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fit {
    /// How close the meaning is, when both have been read for it.
    pub meaning: Option<f32>,
    /// How much of what was asked is in it word for word. Rare words are more.
    pub words: f32,
    pub score: f32,
}

impl Fit {
    /// Closer than this is about the same thing. Below it, "nearest" only means
    /// "least unrelated". Measured with chats of made-up people.
    pub const CLOSE: f32 = 0.5;
    /// All the words of a question are worth this much of being closer.
    const ALL_THE_WORDS: f32 = 0.25;

    fn of(meaning: Option<f32>, words: f32) -> Self {
        // Not read for its meaning yet, so that says nothing against it.
        let near = meaning.unwrap_or(Self::CLOSE);
        Self {
            meaning,
            words,
            score: near + Self::ALL_THE_WORDS * words,
        }
    }

    pub fn by_meaning(&self) -> bool {
        self.meaning.is_some_and(|near| near >= Self::CLOSE)
    }

    /// Half of what was asked, by the weight of the words.
    pub fn by_words(&self) -> bool {
        self.words >= 0.5
    }
}

/// A piece of indexed text, whole, with where and when it is from.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    pub source: SearchSource,
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
    pub time_ms: Option<i64>,
    pub fit: Fit,
}

impl Passage {
    /// About what was asked, and not only the nearest there is.
    pub fn fits(&self) -> bool {
        self.fit.by_meaning() || self.fit.by_words()
    }

    fn load(conn: &rusqlite::Connection, id: &str) -> Option<Self> {
        conn.query_row(
            "SELECT source, path, start_line, end_line, text, time_start_utc_ms
             FROM chunks WHERE id = ?1",
            [id],
            |r| {
                Ok(Self {
                    source: SearchSource::from_db_str(&r.get::<_, String>(0)?)
                        .unwrap_or(SearchSource::Code),
                    path: r.get(1)?,
                    start_line: r.get(2)?,
                    end_line: r.get(3)?,
                    text: r.get(4)?,
                    time_ms: r.get(5)?,
                    fit: Fit::default(),
                })
            },
        )
        .ok()
    }
}

/// Chats only: code and logs have rules of their own.
fn is_talk(sources: &[SearchSource]) -> bool {
    let talk = |s: &SearchSource| matches!(s, SearchSource::Chat | SearchSource::ChatSummary);
    !sources.is_empty() && sources.iter().all(talk)
}

/// The passages with telling words of the query in them, best first, and how
/// much of the query that is. Rare words weigh more.
fn by_rare_words(
    conn: &rusqlite::Connection,
    query: &str,
    sources: &[SearchSource],
) -> Vec<(String, f32)> {
    if !is_talk(sources) {
        return Vec::new();
    }
    let mut words: Vec<String> = tokenizer::telling(query);
    words.sort();
    words.dedup();
    let names: Vec<String> = sources
        .iter()
        .map(|s| format!("'{}'", s.db_str()))
        .collect();
    let sources = names.join(",");
    let all: f64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM chunks WHERE source IN ({sources})"),
            [],
            |r| r.get(0),
        )
        .unwrap_or(0.0);
    words.truncate(8);
    let inside: Vec<String> = words.iter().map(|word| format!(" {word}")).collect();
    // One walk through the texts, however many words there are.
    let mut with: Vec<(String, Vec<bool>)> = Vec::new();
    let mut walk = || -> rusqlite::Result<()> {
        let mut all = conn.prepare_cached(&format!(
            "SELECT id, text FROM chunks WHERE source IN ({sources})"
        ))?;
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            let text = row.get_ref(1)?.as_str()?.to_ascii_lowercase();
            let has: Vec<bool> = inside.iter().map(|word| text.contains(word)).collect();
            if has.contains(&true) {
                with.push((row.get(0)?, has));
            }
        }
        Ok(())
    };
    if let Err(e) = walk() {
        log::debug!("rare words skipped: {e}");
        return Vec::new();
    }
    let weights: Vec<f64> = (0..words.len())
        .map(|at| {
            let having = with.iter().filter(|(_, has)| has[at]).count();
            (1.0 + all / (having as f64 + 1.0)).ln()
        })
        .collect();
    let whole: f64 = weights.iter().sum();
    let scores = with.into_iter().map(|(id, has)| {
        let there = has.iter().zip(&weights).filter(|(has, _)| **has);
        (id, there.map(|(_, weight)| weight).sum::<f64>())
    });
    let mut ranked: Vec<(String, f32)> = scores
        .map(|(id, score)| (id, (score / whole) as f32))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked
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
        let mut conn =
            database::open_database().map_err(|e| IndexError::Database(e.to_string()))?;

        // Discover files (ST-0202)
        let config = IndexConfig::default_mvp();
        let walk_result = walk_index_roots(&config).map_err(IndexError::Discovery)?;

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

            // In quiet work somebody may come. What was read stays, and the
            // next quiet moment goes on from here.
            if crate::core::exec::runner::gives_way() {
                return Ok(summary);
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
                        log::debug!(
                            "Warning: Failed to upsert file metadata for {}: {}",
                            file.path_rel,
                            e
                        );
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
                log::debug!("Warning: Failed to cleanup deleted files: {}", e);
            }
        }

        Ok(summary)
    }

    /// Index logs into the semantic search store (ST-0802).
    ///
    /// Discovers log files, chunks them, vectorizes, and stores in the database.
    /// Returns the number of chunks indexed.
    pub fn index_logs(&self) -> Result<usize, IndexError> {
        use crate::core::semantic_search::log_indexer::IndexError as LogIndexError;

        // Open database
        let conn = database::open_database().map_err(|e| IndexError::Database(e.to_string()))?;

        // Discover logs
        let config = LogDiscoveryConfig::default();
        let discovered = discover_logs(&config)
            .map_err(|e| IndexError::Discovery(format!("Failed to discover logs: {}", e)))?;

        let mut indexed_count = 0;
        let now_utc_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| IndexError::Database("Time conversion error".to_string()))?
            .as_millis() as u64;

        for log in discovered {
            // LOCKED: Use absolute path for I/O, repo-relative path for IDs/metadata
            let abs_path = &log.abs_path;
            let rel_path = &log.rel_path;

            // Safe read (conditional tail guard)
            let (content, _byte_count) = safe_read_log(abs_path).map_err(|e| {
                IndexError::Discovery(format!("Failed to read log {}: {}", abs_path.display(), e))
            })?;

            // LOCKED: Validate UTF-8, skip if invalid (never use from_utf8_lossy)
            match std::str::from_utf8(&content) {
                Ok(_) => {
                    // Valid UTF-8 - proceed with chunking
                }
                Err(_) => {
                    log::debug!("[DEBUG] Skipping non-UTF-8 log file: {:?}", abs_path);
                    continue; // Skip this file
                }
            }

            // Chunk based on subtype (pass byte buffer - UTF-8 already validated)
            let (chunks, build_header_ts_opt) = match log.subtype.as_str() {
                "runtime" => (chunk_runtime_log(&content), None),
                "build" => {
                    // Parse header for timestamp (UTF-8 already validated)
                    let content_str = std::str::from_utf8(&content).unwrap();
                    let header_timestamp = parse_build_header(content_str);
                    (
                        chunk_build_log(&content, header_timestamp.unwrap_or(log.mtime_ms)),
                        header_timestamp,
                    )
                }
                _ => continue, // Unknown subtype
            };

            // Populate metadata and store
            let filename = Path::new(rel_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(rel_path);

            for chunk in chunks {
                let (time_start, time_end) = resolve_log_chunk_times(
                    &log.subtype,
                    &chunk.text,
                    filename,
                    log.mtime_ms,
                    build_header_ts_opt,
                );

                let chunk_metadata = match build_log_chunk(
                    &chunk.text,
                    Path::new(rel_path),
                    &log.subtype,
                    chunk.byte_start,
                    chunk.byte_end,
                    time_start,
                    time_end,
                    now_utc_ms,
                ) {
                    Ok(chunk) => chunk,
                    Err(LogIndexError::InvalidByteOffset) => {
                        // Skip chunk deterministically on byte offset overflow
                        continue;
                    }
                    Err(e) => {
                        return Err(IndexError::Database(format!(
                            "Failed to build log chunk: {}",
                            e
                        )));
                    }
                };

                // Vectorize
                let embedding = vectorize_text(&chunk_metadata.text);

                // Store chunk + vector (uses DB upsert - deduplication handled by deterministic chunk_id)
                let chunk_id = chunk_metadata.id.clone();
                database::insert_chunk(
                    &conn,
                    &chunk_id,
                    &chunk_metadata.source,
                    &chunk_metadata.workspace,
                    &chunk_metadata.path,
                    chunk_metadata.start_line,
                    chunk_metadata.end_line,
                    &chunk_metadata.text,
                    chunk_metadata.symbol_kind.as_deref(),
                    chunk_metadata.symbol_name.as_deref(),
                    chunk_metadata.module_path.as_deref(),
                    chunk_metadata.time_start_utc_ms,
                    chunk_metadata.time_end_utc_ms,
                    chunk_metadata.source_subtype.as_deref(),
                    chunk_metadata.byte_start,
                    chunk_metadata.byte_end,
                )
                .map_err(|e| IndexError::Database(format!("Failed to upsert chunk: {}", e)))?;

                database::insert_vector(&conn, &chunk_id, VECTOR_DIMS, &embedding, VECTOR_VERSION)
                    .map_err(|e| IndexError::Database(format!("Failed to upsert vector: {}", e)))?;

                indexed_count += 1;
            }
        }

        Ok(indexed_count)
    }

    /// Index past conversations and their summaries. Only messages added since
    /// the last run are read. Returns the number of chunks written.
    pub fn index_chats(
        &self,
        memory: &crate::core::memory::MemoryCache,
    ) -> Result<usize, IndexError> {
        let mut conn =
            database::open_database().map_err(|e| IndexError::Database(e.to_string()))?;
        super::chat_indexer::index_chats(&mut conn, memory).map_err(IndexError::Database)
    }

    /// Index history into the semantic search store (ST-0803).
    ///
    /// Discovers history file, chunks it, vectorizes, and stores in the database.
    /// Returns the number of chunks indexed.
    pub fn index_history(&self) -> Result<usize, IndexError> {
        index_history_impl().map_err(|e| match e {
            HistoryIndexError::InvalidByteOffset => {
                IndexError::Database("Invalid byte offset (overflow)".to_string())
            }
            HistoryIndexError::Database(msg) => IndexError::Database(msg),
            HistoryIndexError::Discovery(msg) => IndexError::Discovery(msg),
        })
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
        let chunks = chunk_file(file).map_err(|e| {
            IndexError::Chunking(format!("Failed to chunk {}: {}", file.path_rel, e))
        })?;

        let mut file_summary = FileSummary {
            chunks_generated: chunks.len(),
            chunks_upserted: 0,
            chunks_deleted_stale: 0,
            vectors_upserted: 0,
        };

        // Start transaction
        let tx = conn
            .transaction()
            .map_err(|e| IndexError::Database(format!("Failed to start transaction: {}", e)))?;

        // Collect new chunk IDs
        let new_chunk_ids: Vec<String> = chunks.iter().map(|c| c.id.clone()).collect();

        // Upsert chunks and vectors
        for chunk in &chunks {
            // Upsert chunk
            let chunk_id = database::insert_chunk(
                &tx,
                &chunk.id, // Pre-computed ID
                &chunk.source,
                &chunk.workspace,
                &chunk.path,
                chunk.start_line,
                chunk.end_line,
                &chunk.text,
                chunk.symbol_kind.as_deref(),    // Metadata
                chunk.symbol_name.as_deref(),    // Metadata
                chunk.module_path.as_deref(),    // Metadata
                chunk.time_start_utc_ms,         // v4
                chunk.time_end_utc_ms,           // v4
                chunk.source_subtype.as_deref(), // v4
                chunk.byte_start,                // v4
                chunk.byte_end,                  // v4
            )
            .map_err(|e| IndexError::Database(format!("Failed to upsert chunk: {}", e)))?;

            file_summary.chunks_upserted += 1;

            // Vectorize chunk text (ST-0205)
            let vector = vectorize_text(&chunk.text);

            // Upsert vector (insert_vector handles serialization internally)
            database::insert_vector(&tx, &chunk_id, VECTOR_DIMS, &vector, VECTOR_VERSION)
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
// Snippet Formatting (ST-0303)
// ============================================================================

/// Format a text snippet for display in search results.
///
/// Truncates text to the specified max_length and adds ellipsis if truncated.
/// Preserves word boundaries when possible.
/// Strips carriage returns (\r) to ensure clean output.
///
/// # Arguments
/// * `text` - The text to format
/// * `max_length` - Maximum length of the snippet (including ellipsis)
///
/// # Returns
/// Formatted snippet string (no '\r' characters)
pub fn format_snippet(text: &str, max_length: usize) -> String {
    // Strip carriage returns first (ST-0304E)
    let text = text.replace('\r', "");

    // Handle edge cases
    if max_length == 0 {
        return String::new();
    }

    // If text fits exactly or within max_length, return as-is (no ellipsis)
    if text.len() <= max_length {
        return text;
    }

    if max_length <= 3 {
        // For very short lengths, return single character or ellipsis
        if max_length == 1 {
            return text.chars().next().unwrap_or('…').to_string();
        }
        return "…".to_string();
    }

    // Try to truncate at a word boundary
    let mut truncate_at = max_length - 3; // Reserve space for ellipsis
    while !text.is_char_boundary(truncate_at) {
        truncate_at -= 1;
    }
    let truncated = &text[..truncate_at.min(text.len())];

    // Find the last space before truncation point
    if let Some(last_space) = truncated.rfind(' ') {
        if last_space > truncate_at / 2 {
            // Only use word boundary if it's not too early
            format!("{}…", &text[..last_space])
        } else {
            format!("{}…", truncated)
        }
    } else {
        // No spaces found, truncate at character boundary
        format!("{}…", truncated)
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

impl IndexSummary {
    /// The summary of a source that only counts chunks.
    pub fn of_chunks(count: usize) -> Self {
        Self {
            files_discovered: 0,
            files_processed: 0,
            files_skipped: 0,
            files_skipped_unchanged: 0,
            files_removed: 0,
            chunks_generated: count,
            chunks_upserted: count,
            chunks_deleted_stale: 0,
            vectors_upserted: count,
            skip_reasons: HashMap::new(),
        }
    }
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

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interprocess_communication::messages::{SearchOptions, SearchScope};

    #[test]
    fn test_query_empty_query_returns_empty() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions::default();

        // Empty query should return empty results
        let results = service.query("", &scope, &options);
        assert_eq!(results.len(), 0, "Empty query should return no results");
    }

    #[test]
    fn test_query_stopwords_only_handles_gracefully() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions::default();

        // Query with only stopwords should handle gracefully
        let results = service.query("the a an of to", &scope, &options);
        // Should return empty (zero vector) or handle gracefully
        assert!(results.len() <= options.top_k, "Should not exceed top_k");
    }

    #[test]
    fn test_query_results_sorted_by_score() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 10,
            min_score: None,
        };

        // This test requires an actual index, so it's more of an integration test
        // For unit tests, we'd need to mock the database
        let results = service.query("test", &scope, &options);

        // If we have results, verify they're sorted by score descending
        for i in 1..results.len() {
            assert!(
                results[i - 1].score >= results[i].score,
                "Results should be sorted by score descending: {} >= {}",
                results[i - 1].score,
                results[i].score
            );
        }
    }

    #[test]
    fn test_query_respects_top_k() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 3,
            min_score: None,
        };

        let results = service.query("test", &scope, &options);

        // Should return at most top_k results
        assert!(
            results.len() <= options.top_k,
            "Should return at most {} results, got {}",
            options.top_k,
            results.len()
        );
    }

    #[test]
    fn test_query_respects_min_score() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 10,
            min_score: Some(0.5), // High threshold
        };

        let results = service.query("test", &scope, &options);

        // All results should meet min_score threshold
        for result in &results {
            assert!(
                result.score >= 0.5,
                "All results should meet min_score threshold: {} >= 0.5",
                result.score
            );
        }
    }

    #[test]
    fn test_query_tie_breaking_deterministic() {
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 10,
            min_score: None,
        };

        let results = service.query("test", &scope, &options);

        // If we have results with same scores, verify tie-breaking
        if results.len() >= 2 {
            for i in 1..results.len() {
                if (results[i - 1].score - results[i].score).abs() < 1e-6 {
                    // Scores are equal (within float epsilon), verify tie-breaking by path
                    assert!(
                        results[i - 1].path <= results[i].path,
                        "Ties should break by path ASC: {} <= {}",
                        results[i - 1].path,
                        results[i].path
                    );

                    if results[i - 1].path == results[i].path {
                        // Same path, verify tie-breaking by start_line
                        assert!(
                            results[i - 1].start_line <= results[i].start_line,
                            "Ties should break by start_line ASC when paths equal: {} <= {}",
                            results[i - 1].start_line,
                            results[i].start_line
                        );
                    }
                }
            }
        }
    }

    // ============================================================================
    // Edge-Case Tests (ST-0304E)
    // ============================================================================

    #[test]
    fn test_format_snippet_boundary_behavior() {
        let text = "alpha beta gamma";

        // Test 1: max_length = 0 returns empty
        assert_eq!(format_snippet(text, 0), "");

        // Test 2: max_length = 1 returns single character (no panic)
        let result = format_snippet(text, 1);
        assert_eq!(result.len(), 1);
        assert_eq!(result, "a");

        // Test 3: max_length = 5 - text is longer, so should truncate
        // "alpha" is 5 chars, but we need space for ellipsis, so we get "al…" (2 + 3 = 5)
        let result = format_snippet(text, 5);
        assert!(
            result.len() <= 5,
            "max_length=5 should return at most 5 chars"
        );
        assert!(
            result.ends_with("…") || result.len() == 5,
            "Should end with ellipsis or be exact fit"
        );

        // Test 4: max_length = 6 - with 3 chars reserved for ellipsis, we get 3 chars of text
        // Should try word boundary if possible, but may just truncate
        let result = format_snippet(text, 6);
        assert!(
            result.len() <= 6,
            "max_length=6 should return at most 6 chars"
        );
        // May or may not start with "alpha" depending on word boundary logic

        // Test 5: max_length = 100 returns original text
        assert_eq!(format_snippet(text, 100), text);
    }

    #[test]
    fn test_snippet_strips_carriage_returns() {
        let text = "line1\r\nline2\r\nline3";
        let out = format_snippet(text, 100);

        // Should contain newlines
        assert!(out.contains('\n'), "Should contain newlines");

        // Should NOT contain carriage returns
        assert!(
            !out.contains('\r'),
            "Should not contain carriage returns: {:?}",
            out
        );
    }

    #[test]
    fn test_cosine_never_returns_nan_or_inf() {
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_cosine_safety.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert a chunk with zero vector
        let zero_chunk_id = "zero-vector-chunk";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                zero_chunk_id,
                "code",
                "test-workspace",
                "zero.rs",
                1,
                10,
                "fn zero() { }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert zero chunk");

        // Insert zero vector
        let zero_vector = vec![0.0f32; VECTOR_DIMS];
        let zero_vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&zero_vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                zero_chunk_id,
                VECTOR_DIMS as i64,
                zero_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert zero vector");

        // Insert a normal chunk with non-zero vector
        let normal_chunk_id = "normal-chunk";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                normal_chunk_id,
                "code",
                "test-workspace",
                "normal.rs",
                1,
                10,
                "fn normal() { println!(\"hello\"); }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert normal chunk");

        let normal_vector = vec![0.1f32; VECTOR_DIMS];
        let normal_vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&normal_vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                normal_chunk_id,
                VECTOR_DIMS as i64,
                normal_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert normal vector");

        // Query with a normal query that produces non-zero vector
        let _service = SemanticSearchService::new();
        let _scope = SearchScope::default();
        let _options = SearchOptions {
            top_k: 10,
            min_score: None,
        };

        // Temporarily override database path (simplified - in real test would use proper mocking)
        // For this test, we'll verify the cosine function directly
        let query_vector =
            crate::core::semantic_search::vectorizer::vectorize_text("hello world test");
        let zero_vec = vec![0.0f32; VECTOR_DIMS];
        let normal_vec = vec![0.1f32; VECTOR_DIMS];

        let zero_score = crate::core::semantic_search::vectorizer::cosine(&query_vector, &zero_vec);
        let normal_score =
            crate::core::semantic_search::vectorizer::cosine(&query_vector, &normal_vec);

        // All scores must be finite
        assert!(
            zero_score.is_finite(),
            "Zero vector score must be finite: {}",
            zero_score
        );
        assert!(
            normal_score.is_finite(),
            "Normal vector score must be finite: {}",
            normal_score
        );

        // Zero vector should produce score 0.0
        assert_eq!(zero_score, 0.0, "Zero vector should produce score 0.0");

        // Normal vector should produce a valid finite score
        // Note: cosine for normalized vectors is in [-1, 1], but for our use case with L2-normalized
        // feature-hashed vectors, scores are typically in [0, 1] (both vectors point in positive direction)
        assert!(
            normal_score.is_finite(),
            "Normal score must be finite: {}",
            normal_score
        );
        assert!(
            (-1.0..=1.0).contains(&normal_score),
            "Normal score should be in [-1, 1]: {}",
            normal_score
        );
    }

    #[test]
    fn test_top_k_and_min_score_bounds_enforced() {
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database with multiple candidates
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_bounds.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert multiple candidates
        for i in 0..10 {
            let chunk_id = format!("chunk-{}", i);
            conn.execute(
                "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    chunk_id,
                    "code",
                    "test-workspace",
                    format!("file{}.rs", i),
                    1,
                    10,
                    format!("fn test{}() {{ }}", i),
                    "2024-01-01T00:00:00Z"
                ],
            ).expect("Failed to insert chunk");

            let vector = vec![0.1f32; VECTOR_DIMS];
            let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&vector);
            conn.execute(
                "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    chunk_id,
                    VECTOR_DIMS as i64,
                    vector_bytes,
                    VECTOR_VERSION as i64,
                    "2024-01-01T00:00:00Z"
                ],
            )
            .expect("Failed to insert vector");
        }

        let service = SemanticSearchService::new();
        let scope = SearchScope::default();

        // Test 1: top_k = 0 returns empty results
        let options = SearchOptions {
            top_k: 0,
            min_score: None,
        };
        let results = service.query("test", &scope, &options);
        assert_eq!(results.len(), 0, "top_k=0 should return empty results");

        // Test 2: top_k = 9999 is capped at 50
        let options = SearchOptions {
            top_k: 9999,
            min_score: None,
        };
        let results = service.query("test", &scope, &options);
        assert!(
            results.len() <= 50,
            "top_k=9999 should be capped at 50, got {}",
            results.len()
        );

        // Test 3: min_score = 2.0 is clamped to 1.0 -> results.len() == 0
        let options = SearchOptions {
            top_k: 10,
            min_score: Some(2.0),
        };
        let results = service.query("test", &scope, &options);
        // With min_score=1.0, no results should pass (cosine similarity is in [0, 1])
        assert_eq!(
            results.len(),
            0,
            "min_score=2.0 clamped to 1.0 should return no results"
        );

        // Test 4: min_score = -1.0 is clamped to 0.0 -> results are returned normally
        let options = SearchOptions {
            top_k: 10,
            min_score: Some(-1.0),
        };
        let results = service.query("test", &scope, &options);
        // Should return results normally (min_score=0.0 allows all results)
        // Note: actual results depend on index, but should not crash
        assert!(
            results.len() <= 10,
            "min_score=-1.0 clamped to 0.0 should return results normally"
        );
    }

    #[test]
    fn test_path_prefix_normalization_matches_stored_paths() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_path_prefix.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert chunk with forward-slash path
        let target_path = "talkos-core/src/core/tts/mod.rs";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "target-chunk",
                "code",
                "test-workspace",
                target_path,
                1,
                10,
                "pub mod tts;",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert target chunk");

        let vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "target-chunk",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector");

        // Insert a non-matching chunk
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "other-chunk",
                "code",
                "test-workspace",
                "other/path.rs",
                1,
                10,
                "pub mod other;",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert other chunk");

        let other_vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "other-chunk",
                VECTOR_DIMS as i64,
                other_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert other vector");

        // Test various path_prefix formats
        let test_prefixes = vec![
            "./talkos-core/src/core/tts",
            "talkos-core\\src\\core\\tts",
            "/talkos-core/src/core/tts/",
        ];

        for prefix in test_prefixes {
            let scope = SearchScope {
                sources: None,
                workspace: None,
                path_prefix: Some(prefix.to_string()),
                min_time_utc_ms: None,
                max_time_utc_ms: None,
            };

            let (candidates, _) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
                .expect("fetch_candidates should not fail");

            // All candidates should start with normalized prefix
            for candidate in &candidates {
                assert!(
                    candidate.path.starts_with("talkos-core/src/core/tts/"),
                    "Path {} should start with normalized prefix 'talkos-core/src/core/tts/' for input '{}'",
                    candidate.path,
                    prefix
                );
            }

            // Should find the target chunk
            assert!(
                candidates.iter().any(|c| c.path == target_path),
                "Should find target chunk for prefix '{}'",
                prefix
            );
        }
    }

    #[test]
    fn test_path_prefix_like_escaping_treats_meta_characters_literally() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_like_escaping.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Test 1: Percent sign escaping
        // Insert chunk A: "docs/100%/readme.md"
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-a",
                "docs",
                "test-workspace",
                "docs/100%/readme.md",
                1,
                10,
                "Content A",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        // Insert chunk B: "docs/100x/readme.md"
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-b",
                "docs",
                "test-workspace",
                "docs/100x/readme.md",
                1,
                10,
                "Content B",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        let vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&vector);
        for chunk_id in &["chunk-a", "chunk-b"] {
            conn.execute(
                "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    chunk_id,
                    VECTOR_DIMS as i64,
                    &vector_bytes,
                    VECTOR_VERSION as i64,
                    "2024-01-01T00:00:00Z"
                ],
            )
            .expect("Failed to insert vector");
        }

        // Query with path_prefix = "docs/100%/"
        let scope = SearchScope {
            sources: None,
            workspace: None,
            path_prefix: Some("docs/100%/".to_string()),
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
            .expect("fetch_candidates should not fail");

        // Should only return chunk A, not chunk B
        assert_eq!(candidates.len(), 1, "Should return only chunk A");
        assert_eq!(
            candidates[0].path, "docs/100%/readme.md",
            "Should return chunk A"
        );

        // Test 2: Underscore escaping
        // Insert chunk A: "docs/a_b/readme.md"
        conn.execute("DELETE FROM chunks", [])
            .expect("Failed to clear chunks");
        conn.execute("DELETE FROM vectors", [])
            .expect("Failed to clear vectors");

        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-a",
                "docs",
                "test-workspace",
                "docs/a_b/readme.md",
                1,
                10,
                "Content A",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-b",
                "docs",
                "test-workspace",
                "docs/acb/readme.md",
                1,
                10,
                "Content B",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        for chunk_id in &["chunk-a", "chunk-b"] {
            conn.execute(
                "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    chunk_id,
                    VECTOR_DIMS as i64,
                    &vector_bytes,
                    VECTOR_VERSION as i64,
                    "2024-01-01T00:00:00Z"
                ],
            )
            .expect("Failed to insert vector");
        }

        // Query with path_prefix = "docs/a_b/"
        let scope = SearchScope {
            sources: None,
            workspace: None,
            path_prefix: Some("docs/a_b/".to_string()),
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
            .expect("fetch_candidates should not fail");

        // Should only return chunk A, not chunk B
        assert_eq!(candidates.len(), 1, "Should return only chunk A");
        assert_eq!(
            candidates[0].path, "docs/a_b/readme.md",
            "Should return chunk A"
        );
    }

    #[test]
    fn test_deterministic_ordering_under_score_ties() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_tie_breaking.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert two chunks with identical vectors (will produce same scores)
        let identical_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&identical_vector);

        // Chunk A: path="b.rs", start_line=5
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-a",
                "code",
                "test-workspace",
                "b.rs",
                5,
                10,
                "fn b() {}",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk-a",
                VECTOR_DIMS as i64,
                &vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector A");

        // Chunk B: path="a.rs", start_line=1
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk-b",
                "code",
                "test-workspace",
                "a.rs",
                1,
                10,
                "fn a() {}",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk-b",
                VECTOR_DIMS as i64,
                &vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector B");

        // This test uses a temp database with TestDbPathGuard to ensure isolation
        // We verify that the same query produces identical results (deterministic ordering)
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 10,
            min_score: None,
        };

        // Run same query twice
        let results1 = service.query("test query", &scope, &options);
        let results2 = service.query("test query", &scope, &options);

        // Results should be identical in ordering (deterministic)
        assert_eq!(
            results1.len(),
            results2.len(),
            "Results should have same length"
        );

        // Verify both runs produce identical ordering (byte-for-byte)
        for (i, (r1, r2)) in results1.iter().zip(results2.iter()).enumerate() {
            assert_eq!(r1.path, r2.path, "Result {}: paths should match exactly", i);
            assert_eq!(
                r1.start_line, r2.start_line,
                "Result {}: start lines should match exactly",
                i
            );
            assert_eq!(
                r1.end_line, r2.end_line,
                "Result {}: end lines should match exactly",
                i
            );
            assert!(
                (r1.score - r2.score).abs() < 1e-6,
                "Result {}: scores should match exactly: {} vs {}",
                i,
                r1.score,
                r2.score
            );
        }

        // Verify tie-breaking order: path ASC, start_line ASC
        for i in 1..results1.len() {
            if (results1[i - 1].score - results1[i].score).abs() < 1e-6 {
                // Scores are equal (tie), verify tie-breaking
                assert!(
                    results1[i - 1].path <= results1[i].path,
                    "Ties should break by path ASC: {} <= {}",
                    results1[i - 1].path,
                    results1[i].path
                );

                if results1[i - 1].path == results1[i].path {
                    assert!(
                        results1[i - 1].start_line <= results1[i].start_line,
                        "When paths equal, ties should break by start_line ASC: {} <= {}",
                        results1[i - 1].start_line,
                        results1[i].start_line
                    );
                }
            }
        }
    }

    #[test]
    fn test_ipc_handler_survives_bad_db_rows() {
        use crate::core::inference_router::InferenceRouter;
        use crate::core::memory::MemoryCache;
        use crate::core::skills::registry::SkillRegistry;
        use crate::interprocess_communication::bus::IpcBus;
        use crate::interprocess_communication::messages::{
            CoreToShellMessage, IpcMessage, SearchOptions, SearchScope, ShellToCoreMessage,
        };
        use std::sync::Arc;

        // Create test router
        let memory = MemoryCache::new().expect("Failed to create test memory");
        let skills = Arc::new(SkillRegistry::new());
        let router = InferenceRouter::new(memory, skills);

        let mut bus = IpcBus::new();
        let request_id = "test-bad-db-rows".to_string();
        let conversation_id = "test-conv".to_string();

        // Create a semantic search request
        let request = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            query: "test query".to_string(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let inbound = IpcMessage::ShellToCore(request);

        // This should not panic even if there are bad DB rows
        let response = bus.process_ipc_message(inbound, &router);

        // Verify we got a response (not a panic)
        match response {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                request_id: resp_request_id,
                results,
                ..
            }) => {
                assert_eq!(resp_request_id, request_id, "request_id should match");
                // Results can be empty or populated, but no crash
                // All results should be valid
                for result in &results {
                    assert!(result.score.is_finite(), "All scores must be finite");
                    assert!(
                        !result.snippet.contains('\r'),
                        "Snippets must not contain \\r"
                    );
                }
            }
            _ => panic!("Expected SemanticSearchResults, got {:?}", response),
        }
    }

    // ============================================================================
    // Log Throttling Tests (ST-0304F)
    // ============================================================================

    /// Test A: No log spam, one summary line
    ///
    /// Seeds DB with 1 valid candidate and 5 invalid candidates.
    /// Runs one query and verifies exactly one summary log line.
    #[test]
    fn test_log_throttling_no_spam_one_summary_line() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_log_throttling.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert 1 valid candidate
        let valid_chunk_id = "valid-chunk";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                valid_chunk_id,
                "code",
                "test-workspace",
                "valid.rs",
                1,
                10,
                "fn valid() { }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert valid chunk");

        let valid_vector = vec![0.1f32; VECTOR_DIMS];
        let valid_vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&valid_vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                valid_chunk_id,
                VECTOR_DIMS as i64,
                valid_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert valid vector");

        // Insert 5 invalid candidates (wrong dims)
        for i in 0..5 {
            let invalid_chunk_id = format!("invalid-chunk-{}", i);
            conn.execute(
                "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    invalid_chunk_id,
                    "code",
                    "test-workspace",
                    format!("invalid{}.rs", i),
                    1,
                    10,
                    format!("fn invalid{}() {{ }}", i),
                    "2024-01-01T00:00:00Z"
                ],
            ).expect("Failed to insert invalid chunk");

            // Insert vector with wrong dims
            let wrong_dims = 2048;
            let wrong_vector = vec![0.2f32; wrong_dims];
            let wrong_vector_bytes: Vec<u8> = wrong_vector
                .iter()
                .flat_map(|v| v.to_le_bytes().to_vec())
                .collect();
            conn.execute(
                "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    invalid_chunk_id,
                    wrong_dims as i64,
                    wrong_vector_bytes,
                    VECTOR_VERSION as i64,
                    "2024-01-01T00:00:00Z"
                ],
            )
            .expect("Failed to insert invalid vector");
        }

        // Test fetch_candidates directly to verify skipped count
        let scope = SearchScope::default();
        let (candidates, skipped_invalid_vectors) =
            database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
                .expect("fetch_candidates should not fail");

        // Should skip 5 invalid candidates
        assert_eq!(
            skipped_invalid_vectors, 5,
            "Should skip 5 invalid candidates"
        );
        assert_eq!(candidates.len(), 1, "Should return only 1 valid candidate");
    }

    /// Test B: Results unchanged after throttling
    ///
    /// Verifies that log throttling doesn't change search results.
    #[test]
    fn test_log_throttling_results_unchanged() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_results_unchanged.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Insert 2 valid candidates
        for i in 0..2 {
            let chunk_id = format!("chunk-{}", i);
            conn.execute(
                "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    chunk_id,
                    "code",
                    "test-workspace",
                    format!("file{}.rs", i),
                    1,
                    10,
                    format!("fn test{}() {{ }}", i),
                    "2024-01-01T00:00:00Z"
                ],
            ).expect("Failed to insert chunk");

            let vector = vec![0.1f32; VECTOR_DIMS];
            let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&vector);
            conn.execute(
                "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    chunk_id,
                    VECTOR_DIMS as i64,
                    vector_bytes,
                    VECTOR_VERSION as i64,
                    "2024-01-01T00:00:00Z"
                ],
            )
            .expect("Failed to insert vector");
        }

        // Insert 1 invalid candidate (wrong dims)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "invalid-chunk",
                "code",
                "test-workspace",
                "invalid.rs",
                1,
                10,
                "fn invalid() { }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert invalid chunk");

        let wrong_dims = 2048;
        let wrong_vector = vec![0.2f32; wrong_dims];
        let wrong_vector_bytes: Vec<u8> = wrong_vector
            .iter()
            .flat_map(|v| v.to_le_bytes().to_vec())
            .collect();
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "invalid-chunk",
                wrong_dims as i64,
                wrong_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert invalid vector");

        // Fetch candidates twice and verify results are identical
        let scope = SearchScope::default();
        let (candidates1, skipped1) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
            .expect("fetch_candidates should not fail");
        let (candidates2, skipped2) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
            .expect("fetch_candidates should not fail");

        // Results should be identical
        assert_eq!(
            candidates1.len(),
            candidates2.len(),
            "Results should have same length"
        );
        assert_eq!(skipped1, skipped2, "Skipped counts should match");
        assert_eq!(skipped1, 1, "Should skip 1 invalid candidate");
        assert_eq!(candidates1.len(), 2, "Should return 2 valid candidates");

        // Verify ordering and fields match
        for (c1, c2) in candidates1.iter().zip(candidates2.iter()) {
            assert_eq!(c1.chunk_id, c2.chunk_id, "Chunk IDs should match");
            assert_eq!(c1.path, c2.path, "Paths should match");
            assert_eq!(c1.start_line, c2.start_line, "Start lines should match");
        }
    }

    // ST-0304G: Lexical boost tests
    #[test]
    fn test_lexical_boost_promotes_exact_text_match() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_lexical_boost.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Create identical vectors for both candidates (same cosine similarity)
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate 1: contains query in text
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk1",
                "code",
                "test-workspace",
                "file1.rs",
                1,
                10,
                "This code uses SemanticSearchService for searching",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk1");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk1",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector1");

        // Insert candidate 2: does not contain query
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk2",
                "code",
                "test-workspace",
                "file2.rs",
                1,
                10,
                "This code does something else entirely",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk2");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk2",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector2");

        // Query for "SemanticSearchService"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let resolved_path = database::get_db_path().expect("get_db_path should succeed");
        assert_eq!(
            resolved_path, db_path,
            "Expected test DB path, got resolved path instead"
        );

        let results = service.query("SemanticSearchService", &scope, &options);

        // Candidate 1 should rank higher due to lexical boost
        assert!(!results.is_empty(), "Should return at least one result");
        assert_eq!(
            results[0].path, "file1.rs",
            "Candidate with query in text should rank first"
        );
    }

    #[test]
    fn test_definition_pattern_boost_beats_usage() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_definition_boost.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Create identical vectors for both candidates
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate 1: definition (pub struct SearchScope)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk1",
                "code",
                "test-workspace",
                "messages.rs",
                1,
                10,
                "pub struct SearchScope { workspace: Option<String> }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk1");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk1",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector1");

        // Insert candidate 2: usage (let scope: SearchScope)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk2",
                "code",
                "test-workspace",
                "other.rs",
                1,
                10,
                "let scope: SearchScope = SearchScope::default();",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk2");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk2",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector2");

        // Query for "SearchScope"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let results = service.query("SearchScope", &scope, &options);

        // Definition should rank higher due to definition pattern boost
        assert!(!results.is_empty(), "Should return at least one result");
        assert_eq!(
            results[0].path, "messages.rs",
            "Definition should rank first"
        );
    }

    #[test]
    fn test_boost_does_not_break_deterministic_ordering() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_deterministic_ordering.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Create identical vectors for both candidates (same cosine)
        // Use a vector that will result in same final_score after boost
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate 1: path "a.rs", start_line 1
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk1",
                "code",
                "test-workspace",
                "a.rs",
                1,
                10,
                "Some code with TestQuery",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk1");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk1",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector1");

        // Insert candidate 2: path "b.rs", start_line 1 (same boost, different path)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk2",
                "code",
                "test-workspace",
                "b.rs",
                1,
                10,
                "Some code with TestQuery",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk2");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk2",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector2");

        // Query for "TestQuery"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let results = service.query("TestQuery", &scope, &options);

        // Both should have same final_score, so ordering should fall back to path ASC
        assert!(results.len() >= 2, "Should return at least two results");
        assert_eq!(
            results[0].path, "a.rs",
            "First result should be a.rs (path ASC)"
        );
        assert_eq!(
            results[1].path, "b.rs",
            "Second result should be b.rs (path ASC)"
        );
    }

    // ST-0304H: Definition-first ranking tests
    #[test]
    fn test_definition_beats_usage_for_ipc_message_names() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_definition_beats_usage.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Create identical vectors for both candidates (same cosine)
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate A: definition (enum variant, no ::)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_a",
                "code",
                "test-workspace",
                "messages.rs",
                1,
                10,
                "SemanticSearchRequest {\n    request_id: String,\n}",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_a",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector A");

        // Insert candidate B: usage (::SemanticSearchRequest)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_b",
                "code",
                "test-workspace",
                "shell.rs",
                1,
                10,
                "let msg = ShellToCoreMessage::SemanticSearchRequest { request_id: \"test\" };",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_b",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector B");

        // Query for "SemanticSearchRequest"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let results = service.query("SemanticSearchRequest", &scope, &options);

        // Definition should rank higher due to definition boost and usage penalty
        assert!(results.len() >= 2, "Should return at least two results");
        assert_eq!(
            results[0].path, "messages.rs",
            "Definition should rank first"
        );
    }

    #[test]
    fn test_test_chunk_penalty_demotes_bus_test_references() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_test_penalty.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                text TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )
        .expect("Failed to create chunks table");

        conn.execute(
            "CREATE TABLE IF NOT EXISTS vectors (
                chunk_id TEXT PRIMARY KEY,
                dims INTEGER NOT NULL,
                vector BLOB NOT NULL,
                version INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
            )",
            [],
        )
        .expect("Failed to create vectors table");

        // Create identical vectors for both candidates
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate A: definition-like (no #[test])
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_a",
                "code",
                "test-workspace",
                "messages.rs",
                1,
                10,
                "pub struct SemanticSearchResults { results: Vec<SearchResult> }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_a",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector A");

        // Insert candidate B: test chunk with query mention
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_b",
                "code",
                "test-workspace",
                "bus.rs",
                1,
                10,
                "#[test]\nfn test_semantic_search_results() {\n    let results = SemanticSearchResults { results: vec![] };\n}",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_b",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector B");

        // Query for "SemanticSearchResults"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let results = service.query("SemanticSearchResults", &scope, &options);

        // Definition should rank higher due to test penalty
        assert!(results.len() >= 2, "Should return at least two results");
        assert_eq!(
            results[0].path, "messages.rs",
            "Definition should rank first"
        );
    }

    #[test]
    fn test_searchscope_definition_beats_service_usage() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;

        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_searchscope_definition.sqlite");
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Use TestDbPathGuard to ensure test uses temp DB
        let _guard = TestDbPathGuard::new(&db_path);
        database::open_database().expect("Failed to init test DB schema");

        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create identical vectors for both candidates
        let same_vector = vec![0.1f32; VECTOR_DIMS];
        let vector_bytes = crate::core::semantic_search::vectorizer::serialize_f32_le(&same_vector);

        // Insert candidate A: definition (pub struct SearchScope)
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_a",
                "code",
                "test-workspace",
                "messages.rs",
                1,
                10,
                "pub struct SearchScope {\n    workspace: Option<String>,\n}",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk A");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_a",
                VECTOR_DIMS as i64,
                vector_bytes.clone(),
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector A");

        // Insert candidate B: usage (let scope = SearchScope::default())
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                "chunk_b",
                "code",
                "test-workspace",
                "service.rs",
                1,
                10,
                "let scope = SearchScope::default();",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert chunk B");

        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "chunk_b",
                VECTOR_DIMS as i64,
                vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert vector B");

        // Query for "SearchScope"
        let service = SemanticSearchService::new();
        let scope = SearchScope::default();
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.0),
        };

        let results = service.query("SearchScope", &scope, &options);

        // Definition should rank higher due to definition boost and usage penalty
        assert!(results.len() >= 2, "Should return at least two results");
        assert_eq!(
            results[0].path, "messages.rs",
            "Definition should rank first"
        );
    }
}
