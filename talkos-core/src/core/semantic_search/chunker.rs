// ============================================================================
// File: talkos-core/src/core/semantic_search/chunker.rs
// Module: Semantic Search Chunker
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Cuts files into chunks, the pieces that the search index is made of.
//
//   - Rust files go to `ast_chunker.rs` first, which cuts along the items.
//     Everything else, and Rust files without items, is cut here by lines.
//   - Chunks by lines overlap, so that what stands at a border is whole in at
//     least one of them. Code and docs have their own sizes.
//   - Line numbers count from 1, and the last line belongs to the chunk.
//   - The same file always gives the same chunks with the same ids.
//   - `Chunk` is also used for logs and history, which have their own chunkers.
// ============================================================================

use crate::core::semantic_search::ast_chunker;
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::FileToIndex;
use crate::interprocess_communication::messages::SearchSource;
use std::fs;
use std::path::Path;

// ============================================================================
// Chunking Parameters
// ============================================================================

/// How many lines a chunk of code has, and how many it shares with the next.
const RS_WINDOW_LINES: usize = 80;
const RS_OVERLAP_LINES: usize = 20;

/// The same for documentation.
const MD_WINDOW_LINES: usize = 60;
const MD_OVERLAP_LINES: usize = 15;

// ============================================================================
// Chunk Structure
// ============================================================================

/// A chunk of code or documentation ready for indexing
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Deterministic chunk ID (from ST-0201 scheme)
    pub id: String,
    /// Source type (Code, Docs, etc.)
    pub source: SearchSource,
    /// Workspace name (e.g., "talkos-core")
    pub workspace: String,
    /// Repository-relative path
    pub path: String,
    /// Starting line number (1-based inclusive)
    pub start_line: u32,
    /// Ending line number (1-based inclusive)
    pub end_line: u32,
    /// Chunk text content
    pub text: String,
    /// Timestamp in milliseconds since epoch
    pub updated_at_ms: u64,
    /// Symbol kind (e.g., "fn", "struct", "impl") - None for line chunks
    pub symbol_kind: Option<String>,
    /// Symbol name (e.g., function name, struct name) - None for line chunks
    pub symbol_name: Option<String>,
    /// Module path (e.g., "talkos_core::semantic_search::chunker") - None for line chunks
    pub module_path: Option<String>,

    // Only logs and history have these.
    /// Event start time in UTC milliseconds (logs/history only)
    pub time_start_utc_ms: Option<i64>,
    /// Event end time in UTC milliseconds (logs/history only)
    pub time_end_utc_ms: Option<i64>,
    /// Source subtype discriminator ("runtime"|"build"|"history")
    pub source_subtype: Option<String>,
    /// Byte offset start (logs/history only; i64 for SQLite INTEGER binding)
    pub byte_start: Option<i64>,
    /// Byte offset end (logs/history only; i64 for SQLite INTEGER binding)
    pub byte_end: Option<i64>,
}

// ============================================================================
// Chunking Functions
// ============================================================================

/// Reads a file and cuts it into chunks.
///
/// Returns an error if it can not be read as text. An empty file gives an empty
/// list.
pub fn chunk_file(file: &FileToIndex) -> Result<Vec<Chunk>, String> {
    // Read file ONCE (for both AST and line chunkers)
    let content = fs::read_to_string(&file.abs_path)
        .map_err(|e| format!("Failed to read file {}: {}", file.abs_path.display(), e))?;

    // Try AST chunker for Rust files first
    if file.source == SearchSource::Code && file.path_rel.ends_with(".rs") {
        match ast_chunker::chunk_rust_ast(file, &content) {
            Ok(chunks) if !chunks.is_empty() => {
                // AST chunking succeeded
                return Ok(chunks);
            }
            Ok(_) => {
                // Not reached now, because the AST chunker returns an error when it
                // finds no items. A file that only lists modules is no surprise, so
                // there is no warning for it.
                if !file.path_rel.ends_with("mod.rs") && !file.path_rel.ends_with("lib.rs") {
                    eprintln!(
                        "[WARN] AST chunker found no items in {}. Falling back to line chunker.",
                        file.path_rel
                    );
                }
                // Fall through to line chunker
            }
            Err(e) => {
                // Usually this only means that the file has no items. A file that
                // only lists modules is no surprise, so there is no warning for it.
                if !file.path_rel.ends_with("mod.rs") && !file.path_rel.ends_with("lib.rs") {
                    eprintln!(
                        "[WARN] AST chunking failed for {}: {}. Falling back to line chunker.",
                        file.path_rel, e
                    );
                }
                // Fall through to line chunker
            }
        }
    }

    // Fallback: line-based chunking (for .md files or .rs files with no items/parse errors)
    chunk_lines(file, &content)
}

/// Cuts text into chunks of a fixed number of lines that overlap.
///
/// `content` is the text of `file`, which the caller has read already. Parts
/// that have only blank lines give no chunk.
fn chunk_lines(file: &FileToIndex, content: &str) -> Result<Vec<Chunk>, String> {
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();

    if total_lines == 0 {
        return Ok(vec![]);
    }

    // Determine chunking parameters based on source
    let (window_lines, overlap_lines) = match file.source {
        SearchSource::Code => (RS_WINDOW_LINES, RS_OVERLAP_LINES),
        SearchSource::Docs => (MD_WINDOW_LINES, MD_OVERLAP_LINES),
        _ => {
            // Default to code parameters for unknown sources
            (RS_WINDOW_LINES, RS_OVERLAP_LINES)
        }
    };

    // Each step goes forward by window minus overlap. If that were not above
    // zero, the loop below would never end.
    if overlap_lines >= window_lines {
        return Err(format!(
            "Invalid chunking parameters: overlap_lines ({}) must be < window_lines ({})",
            overlap_lines, window_lines
        ));
    }

    let mut chunks = Vec::new();
    let mut i = 0;

    while i < total_lines {
        // Calculate chunk boundaries
        let start_idx = i;
        let end_idx = (i + window_lines).min(total_lines); // end exclusive

        // Extract chunk lines
        let chunk_lines = &lines[start_idx..end_idx];
        let chunk_text = chunk_lines.join("\n");

        // Skip empty/whitespace-only chunks (but preserve line numbers)
        if chunk_text.trim().is_empty() {
            // Go on in the same way as below, so the line numbers stay right.
            if end_idx == total_lines {
                break;
            }
            i = end_idx - overlap_lines;
            continue;
        }

        // Calculate line numbers (1-based inclusive)
        let start_line = (start_idx + 1) as u32;
        let end_line = end_idx as u32; // end_idx is exclusive, so end_line is inclusive

        // Generate deterministic chunk ID
        let chunk_id = database::generate_chunk_id(
            &file.source,
            &file.workspace,
            &file.path_rel,
            start_line,
            end_line,
        );

        // Create chunk
        let chunk = Chunk {
            id: chunk_id,
            source: file.source.clone(),
            workspace: file.workspace.clone(),
            path: file.path_rel.clone(),
            start_line,
            end_line,
            text: chunk_text,
            updated_at_ms: file.modified_ms,
            symbol_kind: None, // Line chunks have no metadata
            symbol_name: None, // Line chunks have no metadata
            module_path: None, // Line chunks have no metadata
            // Only logs and history have these.
            time_start_utc_ms: None,
            time_end_utc_ms: None,
            source_subtype: None,
            byte_start: None,
            byte_end: None,
        };

        chunks.push(chunk);

        // Check if we've reached the end
        if end_idx == total_lines {
            break;
        }

        // Advance with overlap
        i = end_idx - overlap_lines;
    }

    Ok(chunks)
}

/// Returns true if the text of a chunk is still what stands in the file at its
/// lines.
///
/// Only the tests use this. A file that can not be read, or that is shorter
/// than the chunk says, is an error.
pub fn verify_chunk_lines(chunk: &Chunk, file_path: &Path) -> Result<bool, String> {
    let content = fs::read_to_string(file_path)
        .map_err(|e| format!("Failed to read file {}: {}", file_path.display(), e))?;

    let lines: Vec<&str> = content.lines().collect();

    // Check bounds
    if chunk.start_line as usize > lines.len() || chunk.end_line as usize > lines.len() {
        return Err(format!(
            "Chunk line range {}..{} exceeds file length {}",
            chunk.start_line,
            chunk.end_line,
            lines.len()
        ));
    }

    // Extract expected lines (1-based to 0-based conversion)
    let start_idx = (chunk.start_line - 1) as usize;
    let end_idx = chunk.end_line as usize; // end_line is inclusive, so end_idx is exclusive

    let expected_lines = &lines[start_idx..end_idx];
    let expected_text = expected_lines.join("\n");

    Ok(expected_text == chunk.text)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    /// Returns a temporary file with this content. It is deleted when the value
    /// is dropped, so the test has to hold on to it.
    fn create_test_file(content: &str) -> NamedTempFile {
        let mut file = NamedTempFile::new().expect("Failed to create temp file");
        write!(file, "{}", content).expect("Failed to write test content");
        file
    }

    /// Describes a file as the search does. `abs_path` has to exist, because
    /// its size and time are read.
    fn create_file_to_index(
        source: SearchSource,
        workspace: &str,
        path_rel: &str,
        abs_path: &Path,
        modified_ms: u64,
    ) -> FileToIndex {
        let metadata = std::fs::metadata(abs_path).expect("Failed to get file metadata");
        let mtime_ns = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        FileToIndex {
            workspace: workspace.to_string(),
            source,
            path_rel: path_rel.to_string(),
            abs_path: abs_path.to_path_buf(),
            size_bytes: metadata.len(),
            modified_ms,
            mtime_ns,
        }
    }

    /// A file of 250 lines gives chunks of 80 lines that overlap by 20, up to
    /// its last line.
    #[test]
    fn test_chunk_rust_file_boundaries() {
        // Create a test file with ~250 lines
        let mut content = String::new();
        for i in 1..=250 {
            content.push_str(&format!("// Line {}\n", i));
        }

        let file = create_test_file(&content);
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Code,
            "talkos-core",
            "talkos-core/src/test.rs",
            file_path,
            1000000,
        );

        let chunks = chunk_file(&file_to_index).expect("Chunking should succeed");

        // Verify chunk boundaries
        // Chunk 1: 1-80 (lines 0-79, 0-based)
        // Chunk 2: 61-140 (overlap 20, lines 60-139)
        // Chunk 3: 121-200 (overlap 20, lines 120-199)
        // Chunk 4: 181-250 (overlap 20, lines 180-249)

        assert!(
            chunks.len() >= 4,
            "Should have at least 4 chunks for 250 lines"
        );

        // Verify first chunk
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 80);
        assert_eq!(chunks[0].text.lines().count(), 80);

        // Verify second chunk (with overlap)
        assert_eq!(chunks[1].start_line, 61);
        assert_eq!(chunks[1].end_line, 140);
        assert_eq!(chunks[1].text.lines().count(), 80);

        // Verify third chunk
        assert_eq!(chunks[2].start_line, 121);
        assert_eq!(chunks[2].end_line, 200);
        assert_eq!(chunks[2].text.lines().count(), 80);

        // Verify last chunk ends at file end
        let last_chunk = &chunks[chunks.len() - 1];
        assert_eq!(
            last_chunk.end_line, 250,
            "Last chunk should end at file line count"
        );

        // Verify no gaps and overlap exists
        for i in 1..chunks.len() {
            let prev = &chunks[i - 1];
            let curr = &chunks[i];

            // Current chunk should start before previous chunk ends (overlap)
            assert!(
                curr.start_line <= prev.end_line,
                "Chunk {} should overlap with previous chunk (start: {}, prev_end: {})",
                i,
                curr.start_line,
                prev.end_line
            );

            // Verify overlap is correct (20 lines for Rust)
            let overlap = prev.end_line - curr.start_line + 1;
            assert_eq!(
                overlap, RS_OVERLAP_LINES as u32,
                "Overlap should be {} lines, got {}",
                RS_OVERLAP_LINES, overlap
            );
        }

        // Verify chunk text matches line range
        for chunk in &chunks {
            let verified =
                verify_chunk_lines(chunk, file_path).expect("Chunk verification should succeed");
            assert!(verified, "Chunk text should match its line range");
        }
    }

    /// A document gives chunks of 60 lines that overlap by 15.
    #[test]
    fn test_chunk_markdown_file_boundaries() {
        // Create a test markdown file with ~150 lines
        let mut content = String::new();
        for i in 1..=150 {
            content.push_str(&format!("Line {}\n", i));
        }

        let file = create_test_file(&content);
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Docs,
            "talkos-core",
            "talkos-core/src/test.md",
            file_path,
            1000000,
        );

        let chunks = chunk_file(&file_to_index).expect("Chunking should succeed");

        // Verify markdown uses different parameters (60 lines, 15 overlap)
        assert!(
            chunks.len() >= 2,
            "Should have at least 2 chunks for 150 lines"
        );

        // Verify first chunk
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 60);
        assert_eq!(chunks[0].text.lines().count(), 60);

        // Verify second chunk (with overlap)
        assert_eq!(chunks[1].start_line, 46); // 60 - 15 + 1
        assert_eq!(chunks[1].end_line, 105);
        assert_eq!(chunks[1].text.lines().count(), 60);

        // Verify last chunk ends at file end
        let last_chunk = &chunks[chunks.len() - 1];
        assert_eq!(
            last_chunk.end_line, 150,
            "Last chunk should end at file line count"
        );

        // Verify overlap is correct (15 lines for Markdown)
        if chunks.len() > 1 {
            let overlap = chunks[0].end_line - chunks[1].start_line + 1;
            assert_eq!(
                overlap, MD_OVERLAP_LINES as u32,
                "Overlap should be {} lines, got {}",
                MD_OVERLAP_LINES, overlap
            );
        }
    }

    /// Cutting the same file twice gives the same chunks and ids.
    #[test]
    fn test_chunk_deterministic() {
        // Create a test file
        let mut content = String::new();
        for i in 1..=100 {
            content.push_str(&format!("// Line {}\n", i));
        }

        let file = create_test_file(&content);
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Code,
            "talkos-core",
            "talkos-core/src/test.rs",
            file_path,
            1000000,
        );

        // Chunk twice
        let chunks1 = chunk_file(&file_to_index).expect("First chunking should succeed");
        let chunks2 = chunk_file(&file_to_index).expect("Second chunking should succeed");

        // Should produce identical chunks
        assert_eq!(
            chunks1.len(),
            chunks2.len(),
            "Should produce same number of chunks"
        );

        for (i, (chunk1, chunk2)) in chunks1.iter().zip(chunks2.iter()).enumerate() {
            assert_eq!(chunk1.id, chunk2.id, "Chunk {} should have same ID", i);
            assert_eq!(
                chunk1.start_line, chunk2.start_line,
                "Chunk {} should have same start_line",
                i
            );
            assert_eq!(
                chunk1.end_line, chunk2.end_line,
                "Chunk {} should have same end_line",
                i
            );
            assert_eq!(
                chunk1.text, chunk2.text,
                "Chunk {} should have same text",
                i
            );
        }
    }

    /// An empty file gives no chunks.
    #[test]
    fn test_chunk_empty_file() {
        let file = create_test_file("");
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Code,
            "talkos-core",
            "talkos-core/src/empty.rs",
            file_path,
            1000000,
        );

        let chunks = chunk_file(&file_to_index).expect("Chunking should succeed");
        assert_eq!(chunks.len(), 0, "Empty file should produce no chunks");
    }

    /// A file that is shorter than one chunk gives exactly one.
    #[test]
    fn test_chunk_small_file() {
        // File smaller than window size
        let content = "// Line 1\n// Line 2\n// Line 3\n";
        let file = create_test_file(content);
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Code,
            "talkos-core",
            "talkos-core/src/small.rs",
            file_path,
            1000000,
        );

        let chunks = chunk_file(&file_to_index).expect("Chunking should succeed");
        assert_eq!(chunks.len(), 1, "Small file should produce one chunk");
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 3);
    }

    /// A file with blank lines in it is cut without an error.
    #[test]
    fn test_chunk_skips_empty_chunks() {
        // Create file with empty lines in the middle
        let content = "// Line 1\n\n\n\n// Line 5\n";
        let file = create_test_file(content);
        let file_path = file.path();

        let file_to_index = create_file_to_index(
            SearchSource::Code,
            "talkos-core",
            "talkos-core/src/empty_lines.rs",
            file_path,
            1000000,
        );

        // Must not fail on a file that is mostly blank.
        chunk_file(&file_to_index).expect("Chunking should succeed");
    }
}

// END OF FILE
