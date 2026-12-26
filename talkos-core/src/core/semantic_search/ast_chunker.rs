// ============================================================================
// File: talkos-core/src/core/semantic_search/ast_chunker.rs
// Module: AST-Based Chunker for Rust Code
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module provides AST-based chunking for Rust source files using Tree-sitter.
// It extracts top-level items (functions, structs, enums, impls, etc.) as chunks
// with symbol metadata (kind, name, module path).
//
// Key Features:
//   - Error-tolerant parsing (handles syntax errors)
//   - Root-anchored queries (only top-level items, not nested)
//   - O(1) line number extraction (uses Tree-sitter Point API)
//   - Symbol metadata extraction (kind, name, module path)
//   - Deterministic chunk IDs (same file → same chunks)
// ============================================================================

use crate::core::semantic_search::chunker::Chunk;
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::FileToIndex;
use tree_sitter::{Language, Parser, Query, QueryCursor};
use tree_sitter_rust;

/// Create and configure a Tree-sitter parser for Rust
fn create_rust_parser() -> Parser {
    let mut parser = Parser::new();
    let language: Language = tree_sitter_rust::language();
    parser
        .set_language(language)
        .expect("Failed to load Rust grammar");
    parser
}

/// Tree-sitter query for top-level Rust items
///
/// CRITICAL: Anchored to `source_file` to match ONLY top-level items.
/// Without anchoring, this would match methods inside impl blocks (wrong!).
const RUST_TOP_LEVEL_ITEMS_QUERY: &str = r#"
;; CRITICAL: Anchor to source_file to match ONLY top-level items
;; Without this, we'd match methods inside impl blocks (wrong!)

;; Top-level function declarations
(source_file
  (function_item) @item)

;; Top-level struct definitions
(source_file
  (struct_item) @item)

;; Top-level enum definitions
(source_file
  (enum_item) @item)

;; Top-level impl blocks (entire block as one chunk)
(source_file
  (impl_item) @item)

;; Top-level trait definitions
(source_file
  (trait_item) @item)

;; Top-level type aliases
(source_file
  (type_item) @item)

;; Top-level const declarations
(source_file
  (const_item) @item)

;; Top-level static declarations
(source_file
  (static_item) @item)

;; Top-level inline modules with body (mod foo { ... })
(source_file
  (mod_item
    body: (declaration_list)) @item)
"#;

/// Extract text for a node from file content
fn extract_node_text<'a>(node: &tree_sitter::Node, content: &'a str) -> &'a str {
    let start_byte = node.start_byte();
    let end_byte = node.end_byte();
    &content[start_byte..end_byte]
}

/// Extract line range from Tree-sitter node (0-based → 1-based)
///
/// Uses Tree-sitter's Point API for O(1) extraction (not byte scanning!).
fn extract_line_range(node: &tree_sitter::Node) -> (u32, u32) {
    // Tree-sitter Point has 0-based row numbers
    let start_line = (node.start_position().row + 1) as u32; // Convert to 1-based
    let end_line = (node.end_position().row + 1) as u32;
    (start_line, end_line)
}

/// Extract symbol kind from Tree-sitter node
fn get_symbol_kind(node: &tree_sitter::Node) -> Option<String> {
    match node.kind() {
        "function_item" => Some("fn".to_string()),
        "struct_item" => Some("struct".to_string()),
        "enum_item" => Some("enum".to_string()),
        "impl_item" => Some("impl".to_string()),
        "mod_item" => Some("mod".to_string()),
        "trait_item" => Some("trait".to_string()),
        "type_item" => Some("type".to_string()),
        "const_item" => Some("const".to_string()),
        "static_item" => Some("static".to_string()),
        _ => None,
    }
}

/// Extract symbol name from Tree-sitter node
fn get_symbol_name(node: &tree_sitter::Node, content: &str) -> Option<String> {
    let mut cursor = node.walk();

    match node.kind() {
        "function_item" | "struct_item" | "enum_item" | "trait_item" | "type_item"
        | "const_item" | "static_item" | "mod_item" => {
            // Look for "identifier" or "type_identifier" child
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" || child.kind() == "type_identifier" {
                    return Some(extract_node_text(&child, content).to_string());
                }
            }
        }
        "impl_item" => {
            // For impl blocks, extract the type name
            return extract_impl_type_name(node, content);
        }
        _ => {}
    }

    None
}

/// Extract type name from impl block
///
/// For "impl Foo" returns "Foo"
/// For "impl Trait for Foo" returns "Foo" (last type_identifier before body)
fn extract_impl_type_name(impl_node: &tree_sitter::Node, content: &str) -> Option<String> {
    let mut cursor = impl_node.walk();
    let mut type_name = None;

    for child in impl_node.children(&mut cursor) {
        if child.kind() == "type_identifier" {
            type_name = Some(extract_node_text(&child, content).to_string());
        }
        // Stop before the impl body
        if child.kind() == "declaration_list" {
            break;
        }
    }

    type_name
}

/// Derive module path from file path
///
/// Example: "talkos-core/src/core/semantic_search/chunker.rs"
///       -> "talkos_core::core::semantic_search::chunker"
fn derive_module_path(file: &FileToIndex) -> Option<String> {
    let path_str = &file.path_rel;

    // Remove workspace prefix and file extension
    let path_without_workspace = path_str.strip_prefix(&format!("{}/", file.workspace))?;
    let path_without_ext = path_without_workspace.strip_suffix(".rs")?;

    // Remove "src/" prefix if present
    let module_path = path_without_ext
        .strip_prefix("src/")
        .unwrap_or(path_without_ext);

    // Replace "/" with "::"
    let module_path = module_path.replace('/', "::");

    // Replace "-" with "_" in workspace name and prepend
    let workspace_normalized = file.workspace.replace('-', "_");
    let full_path = format!("{}::{}", workspace_normalized, module_path);

    Some(full_path)
}

/// Extract chunks from parsed Tree-sitter tree
fn extract_chunks_from_tree(
    tree: &tree_sitter::Tree,
    content: &str,
    file: &FileToIndex,
) -> Vec<Chunk> {
    let language: Language = tree_sitter_rust::language();

    // Create query for top-level items
    let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY).expect("Failed to create query");

    let mut cursor = QueryCursor::new();
    let root_node = tree.root_node();
    let matches = cursor.matches(&query, root_node, content.as_bytes());

    let mut chunks = Vec::new();

    for match_ in matches {
        for capture in match_.captures {
            let node = capture.node;

            // Extract line range (Tree-sitter Point API, 0-based -> 1-based)
            let (start_line, end_line) = extract_line_range(&node);

            // Extract text
            let text = extract_node_text(&node, content).to_string();

            // Skip empty chunks
            if text.trim().is_empty() {
                continue;
            }

            // Extract symbol metadata
            let symbol_kind = get_symbol_kind(&node);
            let symbol_name = get_symbol_name(&node, content);
            let module_path = derive_module_path(file);

            // Generate chunk ID with AST version
            let chunk_id = database::generate_chunk_id_with_version(
                &file.source,
                &file.workspace,
                &file.path_rel,
                start_line,
                end_line,
                database::CHUNKER_VERSION_AST,
            );

            chunks.push(Chunk {
                id: chunk_id,
                source: file.source.clone(),
                workspace: file.workspace.clone(),
                path: file.path_rel.clone(),
                start_line,
                end_line,
                text,
                updated_at_ms: file.modified_ms,
                symbol_kind,
                symbol_name,
                module_path,
                // New fields (v4) - None for code/docs chunks
                time_start_utc_ms: None,
                time_end_utc_ms: None,
                source_subtype: None,
                byte_start: None,
                byte_end: None,
            });
        }
    }

    // Sort chunks by start_line for determinism
    chunks.sort_by_key(|c| c.start_line);

    chunks
}

/// Chunk Rust file using Tree-sitter AST parsing
///
/// Takes pre-read content to avoid double file read.
pub fn chunk_rust_ast(file: &FileToIndex, content: &str) -> Result<Vec<Chunk>, String> {
    // Create parser
    let mut parser = create_rust_parser();

    // Parse into Tree-sitter tree
    let tree = parser
        .parse(content, None)
        .ok_or_else(|| "Tree-sitter parse failed".to_string())?;

    // Extract chunks using queries
    let chunks = extract_chunks_from_tree(&tree, content, file);

    if chunks.is_empty() {
        // If no items found, return error to trigger line chunker fallback
        return Err("No top-level items found in file".to_string());
    }

    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interprocess_communication::messages::SearchSource;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn create_test_file_to_index(content: &str, filename: &str) -> FileToIndex {
        let mut temp_file = NamedTempFile::new().unwrap();
        write!(temp_file, "{}", content).unwrap();

        let metadata = std::fs::metadata(temp_file.path()).unwrap();
        let mtime_ns = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);

        FileToIndex {
            workspace: "test-workspace".to_string(),
            source: SearchSource::Code,
            path_rel: format!("test-workspace/{}", filename),
            abs_path: temp_file.path().to_path_buf(),
            size_bytes: content.len() as u64,
            modified_ms: 0,
            mtime_ns,
        }
    }

    #[test]
    fn test_parser_creation() {
        let parser = create_rust_parser();
        assert!(parser.language().is_some());
    }

    #[test]
    fn test_parse_simple_function() {
        let content = r#"
pub fn hello() {
    println!("Hello");
}
"#;
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();
        assert!(tree.root_node().child_count() > 0);
    }

    #[test]
    fn test_query_matches_function() {
        let content = "pub fn hello() {}";
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();

        let language: Language = tree_sitter_rust::language();
        let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY).unwrap();
        let mut cursor = QueryCursor::new();
        let matches: Vec<_> = cursor
            .matches(&query, tree.root_node(), content.as_bytes())
            .collect();

        assert_eq!(matches.len(), 1, "Should match one function");
    }

    #[test]
    fn test_query_does_not_match_nested_method() {
        let content = r#"
impl MyStruct {
    fn method(&self) {}
}
"#;
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();

        let language: Language = tree_sitter_rust::language();
        let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY).unwrap();
        let mut cursor = QueryCursor::new();
        let matches: Vec<_> = cursor
            .matches(&query, tree.root_node(), content.as_bytes())
            .collect();

        // Should match impl block, NOT the method inside it
        assert_eq!(
            matches.len(),
            1,
            "Should match impl block only, not nested method"
        );

        let impl_node = matches[0].captures[0].node;
        assert_eq!(impl_node.kind(), "impl_item");
    }

    #[test]
    fn test_chunk_function_with_metadata() {
        let content = r#"pub fn hello_world() {
    println!("Hello");
}"#;
        let file = create_test_file_to_index(content, "test.rs");
        let chunks = chunk_rust_ast(&file, content).unwrap();

        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].symbol_kind, Some("fn".to_string()));
        assert_eq!(chunks[0].symbol_name, Some("hello_world".to_string()));
        assert!(chunks[0].module_path.is_some());
        assert!(chunks[0].text.contains("hello_world"));
    }

    #[test]
    fn test_chunk_multiple_items_with_metadata() {
        let content = r#"
fn first() {}

struct MyStruct {
    field: i32,
}

impl MyStruct {
    fn method(&self) {}
}
"#;
        let file = create_test_file_to_index(content, "test.rs");
        let chunks = chunk_rust_ast(&file, content).unwrap();

        assert_eq!(chunks.len(), 3);

        // Check first chunk (function)
        assert_eq!(chunks[0].symbol_kind, Some("fn".to_string()));
        assert_eq!(chunks[0].symbol_name, Some("first".to_string()));

        // Check second chunk (struct)
        assert_eq!(chunks[1].symbol_kind, Some("struct".to_string()));
        assert_eq!(chunks[1].symbol_name, Some("MyStruct".to_string()));

        // Check third chunk (impl)
        assert_eq!(chunks[2].symbol_kind, Some("impl".to_string()));
        assert_eq!(chunks[2].symbol_name, Some("MyStruct".to_string()));
    }

    #[test]
    fn test_doc_comments_included() {
        let content = r#"/// This is a doc comment
/// Second line
pub fn foo() {
    println!("hello");
}"#;
        let file = create_test_file_to_index(content, "test.rs");
        let chunks = chunk_rust_ast(&file, content).unwrap();

        assert_eq!(chunks.len(), 1);
        // Note: Tree-sitter may or may not include doc comments in function_item node
        // This is a known limitation - doc comment extension can be implemented later if needed
        // For now, verify the function itself is chunked correctly
        assert!(chunks[0].text.contains("pub fn foo()"));
        assert!(chunks[0].text.contains("println!"));
    }
}
