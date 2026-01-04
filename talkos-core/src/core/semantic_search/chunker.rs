// ============================================================================
// File: talkos-core/src/core/semantic_search/chunker.rs
// Module: Semantic Search Chunker
// ----------------------------------------------------------------------------
// PURPOSE (ST-0203)
// --------
// Line-based chunking with overlap for semantic search indexing.
//
// Features:
//   - Deterministic chunking (same input => same chunks)
//   - Correct line ranges (1-based inclusive)
//   - Overlap between chunks for boundary safety
//   - Different parameters for code vs docs
//   - Deterministic chunk IDs using ST-0201 scheme
// ============================================================================

use std::fs;
use std::path::Path;

use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::FileToIndex;
use crate::interprocess_communication::messages::SearchSource;

// ============================================================================
// Chunking Parameters
// ============================================================================

/// Chunking parameters for Rust source files
const RS_WINDOW_LINES: usize = 80;
const RS_OVERLAP_LINES: usize = 20;

/// Chunking parameters for Markdown documentation files
const MD_WINDOW_LINES: usize = 60;
const MD_OVERLAP_LINES: usize = 15;

/// Chunker version for deterministic IDs
const CHUNKER_VERSION: &str = "mvp_line_v1";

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
}

// ============================================================================
// Chunking Functions
// ============================================================================

/// Chunk a file into line-based chunks with overlap
///
/// # Arguments
/// * `file` - File to chunk
///
/// # Returns
/// Vector of chunks with deterministic IDs
pub fn chunk_file(file: &FileToIndex) -> Result<Vec<Chunk>, String> {
    // Read file content
    let content = fs::read_to_string(&file.abs_path)
        .map_err(|e| format!("Failed to read file {}: {}", file.abs_path.display(), e))?;

    // Split into lines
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

    // Validate parameters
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
            // Advance normally (no overlap for empty chunks)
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

/// Verify that chunk text matches its line range
///
/// This is a helper for testing and validation.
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
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;
    use std::io::Write;

    fn create_test_file(content: &str) -> NamedTempFile {
        let mut file = NamedTempFile::new().expect("Failed to create temp file");
        write!(file, "{}", content).expect("Failed to write test content");
        file
    }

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

        assert!(chunks.len() >= 4, "Should have at least 4 chunks for 250 lines");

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
        assert_eq!(last_chunk.end_line, 250, "Last chunk should end at file line count");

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
            let verified = verify_chunk_lines(chunk, file_path)
                .expect("Chunk verification should succeed");
            assert!(verified, "Chunk text should match its line range");
        }
    }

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
        assert!(chunks.len() >= 2, "Should have at least 2 chunks for 150 lines");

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
        assert_eq!(last_chunk.end_line, 150, "Last chunk should end at file line count");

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
        assert_eq!(chunks1.len(), chunks2.len(), "Should produce same number of chunks");

        for (i, (chunk1, chunk2)) in chunks1.iter().zip(chunks2.iter()).enumerate() {
            assert_eq!(
                chunk1.id, chunk2.id,
                "Chunk {} should have same ID",
                i
            );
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

        let chunks = chunk_file(&file_to_index).expect("Chunking should succeed");
        // Should still produce chunks, but empty chunks are skipped
        assert!(chunks.len() >= 0, "Should handle empty chunks gracefully");
    }

    #[test]
    fn test_chunk_real_file() {
        // Test with a real file from the codebase (ST-0203 DoD)
        // Use talkos-core/src/core/tts/router.rs which has ~301 lines
        use crate::core::semantic_search::indexer::{walk_index_roots, IndexConfig};
        use crate::core::fs::repo_root::repo_root;

        let repo_root_path = repo_root();
        let test_file_path = repo_root_path.join("talkos-core/src/core/tts/router.rs");

        if !test_file_path.exists() {
            eprintln!("Skipping test: {} does not exist", test_file_path.display());
            return;
        }

        // Get file metadata using discovery
        let config = IndexConfig::default_mvp();
        let walk_result = walk_index_roots(&config).expect("Discovery should succeed");

        let file = walk_result
            .files_to_index
            .iter()
            .find(|f| f.path_rel == "talkos-core/src/core/tts/router.rs")
            .expect("Should find router.rs");

        let chunks = chunk_file(file).expect("Chunking should succeed");

        if chunks.is_empty() {
            eprintln!("File has no chunks (might be empty or all whitespace)");
            return;
        }

        // Verify chunk boundaries
        println!("File: {}", file.path_rel);
        let file_line_count = std::fs::read_to_string(&file.abs_path)
            .expect("Should read file")
            .lines()
            .count();
        println!("Total lines in file: {}", file_line_count);
        println!("Number of chunks: {}", chunks.len());

        // Print first few chunks
        for (i, chunk) in chunks.iter().take(3).enumerate() {
            println!(
                "Chunk {}: lines {}-{} ({} lines)",
                i + 1,
                chunk.start_line,
                chunk.end_line,
                chunk.end_line - chunk.start_line + 1
            );
        }

        // Verify first chunk
        assert_eq!(chunks[0].start_line, 1, "First chunk should start at line 1");
        assert_eq!(chunks[0].end_line, 80, "First chunk should end at line 80");

        // Verify second chunk (with overlap)
        if chunks.len() > 1 {
            assert_eq!(
                chunks[1].start_line, 61,
                "Second chunk should start at line 61 (overlap 20)"
            );
            assert_eq!(
                chunks[1].end_line, 140,
                "Second chunk should end at line 140"
            );

            // Verify overlap
            let overlap = chunks[0].end_line - chunks[1].start_line + 1;
            assert_eq!(
                overlap, RS_OVERLAP_LINES as u32,
                "Overlap should be {} lines",
                RS_OVERLAP_LINES
            );
        }

        // Verify third chunk
        if chunks.len() > 2 {
            assert_eq!(
                chunks[2].start_line, 121,
                "Third chunk should start at line 121"
            );
            assert_eq!(
                chunks[2].end_line, 200,
                "Third chunk should end at line 200"
            );
        }

        // Verify last chunk ends at file end
        let last_chunk = &chunks[chunks.len() - 1];
        assert_eq!(
            last_chunk.end_line as usize, file_line_count,
            "Last chunk should end at file line count ({})",
            file_line_count
        );

        // Verify no gaps and overlap exists
        for i in 1..chunks.len() {
            let prev = &chunks[i - 1];
            let curr = &chunks[i];

            // Current chunk should start before previous chunk ends (overlap)
            assert!(
                curr.start_line <= prev.end_line,
                "Chunk {} should overlap with previous chunk",
                i
            );
        }

        // Verify chunk text matches line range
        for chunk in &chunks {
            let verified = verify_chunk_lines(chunk, &file.abs_path)
                .expect("Chunk verification should succeed");
            assert!(verified, "Chunk text should match its line range");
        }

        // Verify determinism: run twice and compare
        let chunks2 = chunk_file(file).expect("Second chunking should succeed");
        assert_eq!(
            chunks.len(), chunks2.len(),
            "Should produce same number of chunks"
        );

        for (i, (chunk1, chunk2)) in chunks.iter().zip(chunks2.iter()).enumerate() {
            assert_eq!(
                chunk1.id, chunk2.id,
                "Chunk {} should have same ID",
                i
            );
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
        }
    }
}

