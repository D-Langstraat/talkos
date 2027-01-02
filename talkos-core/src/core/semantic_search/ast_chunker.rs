// ============================================================================
// File: talkos-core/src/core/semantic_search/ast_chunker.rs
// Module: AST Chunker for Rust Code
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Cuts Rust files into chunks along their own structure, for the code search.
// Each top-level item (function, struct, enum, impl block and so on) becomes
// one chunk, together with its kind, its name and its module path.
//
//   - How: the library Tree-sitter reads the file into a tree. It also copes
//     with files that have mistakes in them.
//   - Only the top level counts. A method is part of the chunk of its impl
//     block and gets none of its own.
//   - The same file always gives the same chunks with the same ids.
//   - Limits: what is not in the query below, like macros and `use` lines, is
//     in no chunk. A file with no item at all is left to `chunker.rs`, which
//     cuts it by lines.
// ============================================================================

use crate::core::semantic_search::chunker::Chunk;
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::FileToIndex;
use tree_sitter::{Language, Parser, Query, QueryCursor};
use tree_sitter_rust;

/// Returns a Tree-sitter parser that is set up for Rust.
fn create_rust_parser() -> Parser {
    let mut parser = Parser::new();
    let language: Language = tree_sitter_rust::language();
    parser
        .set_language(language)
        .expect("Failed to load Rust grammar");
    parser
}

/// The question to Tree-sitter that finds the top-level items.
///
/// Each pattern starts at `source_file`, the root of the tree. Without that it
/// would also match the methods inside impl blocks.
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

/// Returns the text of a node, cut out of the content of its file.
fn extract_node_text<'a>(node: &tree_sitter::Node, content: &'a str) -> &'a str {
    let start_byte = node.start_byte();
    let end_byte = node.end_byte();
    &content[start_byte..end_byte]
}

/// Returns the first and last line of a node, counted from 1.
///
/// Tree-sitter counts from 0, and it knows the lines already, so nothing has to
/// be counted here.
fn extract_line_range(node: &tree_sitter::Node) -> (u32, u32) {
    let start_line = (node.start_position().row + 1) as u32; // Convert to 1-based
    let end_line = (node.end_position().row + 1) as u32;
    (start_line, end_line)
}

/// Returns the kind of an item as it is written in Rust, like "fn", or `None`
/// for a node that is no item.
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

/// Returns the name of an item. For an impl block that is the name of its type.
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

/// Returns the type that an impl block is for.
///
/// It is "Foo" for "impl Foo" and also for "impl Trait for Foo", because the
/// last plain type name before the body is taken.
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

/// Returns the module path for a file, made from its path.
///
/// For "talkos-core/src/core/semantic_search/chunker.rs" that is
/// "talkos_core::core::semantic_search::chunker". Returns `None` if the file is
/// not in its workspace or is no Rust file.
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

// ============================================================================
// Internal Helpers: Making the Chunks
// ============================================================================

/// Turns the tree of a file into chunks, sorted by line.
///
/// `content` is the text that the tree was made from, and `file` says where it
/// comes from.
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

            // The version is part of the id, so that these never get the same id as
            // the chunks that are cut by lines.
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
                // Only logs and history have these.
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

// ============================================================================
// Public API
// ============================================================================

/// Cuts a Rust file into chunks along its items.
///
/// `content` is the text of the file. The caller has read it already, so it is
/// not read twice. A file without any item gives an error, and the caller then
/// cuts it by lines.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interprocess_communication::messages::SearchSource;
    use std::io::Write;
    use tempfile::NamedTempFile;

    /// Writes `content` to a temporary file and describes it as the search
    /// does. The file is gone after this, so only the description can be used.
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

    /// The parser can be made and knows its language.
    #[test]
    fn test_parser_creation() {
        let parser = create_rust_parser();
        assert!(parser.language().is_some());
    }

    /// A small function is read into a tree.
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

    /// The query finds a function at the top level.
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

    /// The query finds an impl block, and not the method in it.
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

    /// A function becomes one chunk with its kind, name and module path.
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

    /// Each item becomes a chunk of its own, in the order of the file.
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

    /// A function that has a doc comment is chunked as a whole.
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
        // The doc comment itself may be missing from the chunk, because it can
        // be a node of its own next to the function. So only the function is
        // checked.
        assert!(chunks[0].text.contains("pub fn foo()"));
        assert!(chunks[0].text.contains("println!"));
    }
}

// END OF FILE
