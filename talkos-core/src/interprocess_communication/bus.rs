// ============================================================================
// File: talkos-core/src/interprocess_communication/bus.rs
// Module: IPC Bus
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Takes a message from the older TalkOS shell, calls the part of the core
// that can answer it, and returns the answer as a message.
//
//   - Text from the user goes to the InferenceRouter.
//   - Questions to the memory go to the MemoryCache of the router.
//   - Searching and indexing go to the SemanticSearchService.
//   - Start and end of a session are only logged.
//   - Direction: only messages from the shell to the core are taken. Every
//     other direction is answered with an error.
//   - Errors come back as a message too, so the shell always gets an answer
//     that it can show.
//   - Limits: shell and core run in one process, and one message gives
//     exactly one answer. While a long one is worked on, the shell waits.
// ============================================================================

use std::sync::Arc;

use crate::core::fs::repo_root::repo_root;
use crate::core::inference_router::InferenceRouter;
use crate::core::semantic_search::service::IndexSummary;
use crate::core::semantic_search::SemanticSearchService;
use crate::interprocess_communication::codec;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, IndexStatus, IpcMessage, IpcMeta, LogLevel, MemoryOp, ShellToCoreMessage,
};

// ============================================================================
// Public API: Errors
// ============================================================================

/// What can go wrong inside the bus. The shell never sees this type: it gets a
/// `CoreToShellMessage::Error` with the text in it.
#[derive(Debug)]
pub enum IpcError {
    /// Serialization / deserialization failure
    CodecFailure(String),

    /// A message was sent along a direction that is not allowed
    /// (for example, Shell tried to send CoreToShellMessage).
    InvalidDirection(String),

    /// The message is valid, but this version of the bus can not
    /// answer it yet.
    Unsupported(String),

    /// The router or a downstream subsystem reported an error.
    RoutingFailure(String),
}

/// Convenience result alias used inside this module.
pub type IpcResult<T> = Result<T, IpcError>;

// ============================================================================
// Internal Helpers: Log Lines
// ============================================================================

/// Returns the local date and time for the start of a log line.
fn timestamp() -> String {
    use chrono::Local;
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Prints a line about normal work.
fn log_info(msg: &str) {
    println!("[{}][INFO]  {}", timestamp(), msg);
}

/// Prints a line about something unusual that is no error.
fn log_warn(msg: &str) {
    println!("[{}][WARN]  {}", timestamp(), msg);
}

/// Prints a line about an error.
fn log_error(msg: &str) {
    println!("[{}][ERROR] {}", timestamp(), msg);
}

/// Prints a line that only helps to find mistakes in the program.
fn log_debug(msg: &str) {
    println!("[{}][DEBUG] {}", timestamp(), msg);
}

// ============================================================================
// Initialization
// ============================================================================

/// The bus, with the search service that it keeps for its whole life.
pub struct IpcBus {
    /// Semantic search service (shared via Arc for thread safety)
    pub semantic_search: Arc<SemanticSearchService>,
}

impl Default for IpcBus {
    /// Returns the same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl IpcBus {
    /// Returns a bus with a search service of its own.
    pub fn new() -> Self {
        let semantic_search = Arc::new(SemanticSearchService::new());
        IpcBus { semantic_search }
    }

    // ============================================================================
    // Public API: One Message In, One Message Out
    // ============================================================================

    /// Answers one message.
    ///
    /// `inbound` is the message, and `router` gives access to the models, the
    /// skills and the memory. The answer always goes to the shell. If something
    /// fails, it is an error message with the reason in it.
    pub fn process_ipc_message(
        &mut self,
        inbound: IpcMessage,
        router: &InferenceRouter,
    ) -> IpcMessage {
        log_debug(&format!("Inbound IPC message: {:?}", inbound));

        // Encoding shows whether the message could also be sent to another
        // process. The bytes themselves are not used.
        if codec::encode(&inbound).is_err() {
            log_error("Failed to encode inbound IPC message.");
            return self.error("Codec encode failure.", None);
        }

        match self.handle_inbound(inbound, router) {
            Ok(response) => {
                // The same check for the answer, where a failure is ignored.
                let _ = codec::encode(&response);

                log_debug(&format!("Outbound IPC message: {:?}", response));
                response
            }
            Err(err) => {
                log_error(&format!("IPC error encountered: {:?}", err));
                self.error(&format!("IPC error: {:?}", err), None)
            }
        }
    }

    // ============================================================================
    // Internal Helpers: Who May Speak
    // ============================================================================

    /// Passes a message from the shell on, and refuses every other direction.
    ///
    /// The bus is only called by the shell. So a message that says it comes from
    /// the core or from a skill has no business here.
    fn handle_inbound(
        &mut self,
        inbound: IpcMessage,
        router: &InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match inbound {
            IpcMessage::ShellToCore(msg) => self.handle_shell_to_core(msg, router),

            // Any attempt to send these directions as inbound into
            // this function is considered a protocol violation.
            IpcMessage::CoreToShell(_) => Err(IpcError::InvalidDirection(
                "Shell should not send CoreToShellMessage".into(),
            )),
            IpcMessage::CoreToSkills(_) => Err(IpcError::InvalidDirection(
                "Shell should not send CoreToSkillsMessage".into(),
            )),
            IpcMessage::SkillsToCore(_) => Err(IpcError::InvalidDirection(
                "Shell should not send SkillsToCoreMessage".into(),
            )),
        }
    }

    // ============================================================================
    // Internal Helpers: Requests of the Shell
    // ============================================================================

    /// Answers every request that the shell can make, one arm for each kind.
    ///
    /// Returns the answer, or an IpcError that `process_ipc_message` turns into an
    /// error message.
    fn handle_shell_to_core(
        &mut self,
        msg: ShellToCoreMessage,
        router: &InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match msg {
            // -------------------------------------------------
            // User text - the main inference entrypoint.
            //
            // Shell sends a structured user message, which is
            // then routed via InferenceRouter. The router
            // returns a `RouteDecision` wrapped inside a
            // `CoreToShellMessage::RouteResult`.
            // -------------------------------------------------
            ShellToCoreMessage::UserText { .. } => {
                log_info("Routing Shell -> Core user text.");

                let out = router.route_shell_message(msg);
                Ok(IpcMessage::CoreToShell(out))
            }

            // -------------------------------------------------
            // Memory operations (Shell -> Core -> MemoryCache).
            //
            // The shell can use this to:
            //   - get/set/delete KV memory
            //   - clear all KV entries
            //   - query recent episodic events
            //
            // All operations are *best-effort* - failures in the
            // memory layer never crash the bus. Instead, we
            // return empty / None values when errors occur.
            // -------------------------------------------------
            ShellToCoreMessage::MemoryRequest {
                request_id,
                conversation_id,
                op,
                meta,
            } => {
                log_info("Handling Shell -> Core memory request.");

                let memory = router.memory();

                match op {
                    MemoryOp::GetKey { key } => {
                        // A key that is not there and an error both give None.
                        let value = memory
                            .get(&key)
                            .ok()
                            .and_then(|opt| opt.map(|entry| entry.value));

                        Ok(IpcMessage::CoreToShell(
                            CoreToShellMessage::MemoryResponse {
                                request_id,
                                conversation_id,
                                value,
                                events_json: None,
                                meta,
                            },
                        ))
                    }

                    MemoryOp::SetKey { key, value } => {
                        // The shell is not told if this fails.
                        let _ = memory.set(&key, &value);

                        Ok(IpcMessage::CoreToShell(
                            CoreToShellMessage::MemoryResponse {
                                request_id,
                                conversation_id,
                                value: None,
                                events_json: None,
                                meta,
                            },
                        ))
                    }

                    MemoryOp::DeleteKey { key } => {
                        let _ = memory.delete(&key);

                        Ok(IpcMessage::CoreToShell(
                            CoreToShellMessage::MemoryResponse {
                                request_id,
                                conversation_id,
                                value: None,
                                events_json: None,
                                meta,
                            },
                        ))
                    }

                    MemoryOp::ClearKv => {
                        let _ = memory.clear();

                        Ok(IpcMessage::CoreToShell(
                            CoreToShellMessage::MemoryResponse {
                                request_id,
                                conversation_id,
                                value: None,
                                events_json: None,
                                meta,
                            },
                        ))
                    }

                    MemoryOp::RecentEvents { limit } => {
                        // The events go out as JSON, because their form belongs to
                        // the memory and not to the protocol.
                        let events = memory.recent_events(limit).unwrap_or_default();
                        let events_json = serde_json::to_value(events).ok();

                        Ok(IpcMessage::CoreToShell(
                            CoreToShellMessage::MemoryResponse {
                                request_id,
                                conversation_id,
                                value: None,
                                events_json,
                                meta,
                            },
                        ))
                    }
                }
            }

            // -------------------------------------------------
            // Session / lifecycle control messages.
            //
            // These only write a line and send it back to the shell.
            // ResetSession also empties the memory.
            // -------------------------------------------------
            ShellToCoreMessage::StartSession {
                conversation_id,
                meta,
            } => {
                log_info(&format!("StartSession: {}", conversation_id));

                Ok(IpcMessage::CoreToShell(CoreToShellMessage::LogEvent {
                    level: LogLevel::Info,
                    message: format!("Session started: {}", conversation_id),
                    meta,
                }))
            }

            ShellToCoreMessage::EndSession {
                conversation_id,
                meta,
            } => {
                log_info(&format!("EndSession: {}", conversation_id));

                Ok(IpcMessage::CoreToShell(CoreToShellMessage::LogEvent {
                    level: LogLevel::Info,
                    message: format!("Session ended: {}", conversation_id),
                    meta,
                }))
            }

            ShellToCoreMessage::ResetSession {
                conversation_id,
                meta,
            } => {
                log_info(&format!("ResetSession: {}", conversation_id));

                // This forgets the keys of all conversations, because the
                // memory does not know which one a key belongs to.
                let _ = router.memory().clear();

                Ok(IpcMessage::CoreToShell(CoreToShellMessage::LogEvent {
                    level: LogLevel::Info,
                    message: format!("Session reset: {}", conversation_id),
                    meta,
                }))
            }

            ShellToCoreMessage::ClearMemory {
                request_id,
                conversation_id,
                meta,
            } => {
                log_warn(&format!("ClearMemory requested: {}", conversation_id));

                let _ = router.memory().clear();

                Ok(IpcMessage::CoreToShell(
                    CoreToShellMessage::MemoryResponse {
                        request_id,
                        conversation_id,
                        value: None,
                        events_json: None,
                        meta,
                    },
                ))
            }

            // -------------------------------------------------
            // Shutdown: nothing here can stop the program yet, so the
            // shell gets an error.
            // -------------------------------------------------
            ShellToCoreMessage::Shutdown {
                conversation_id,
                meta,
            } => Err(IpcError::Unsupported(format!(
                "Shutdown not implemented yet. Conversation ID: {}. Meta: {:?}",
                conversation_id, meta
            ))),

            // -------------------------------------------------
            // Semantic Search Request (ST-0304)
            //
            // Shell requests a semantic search over the codebase.
            // The bus routes this to SemanticSearchService which
            // owns the search behavior.
            //
            // The service answers an error with an empty list. A panic is
            // caught here as well, so that one bad search does not end the
            // whole program. AssertUnwindSafe is a promise to the compiler
            // that nothing half changed is used after a panic.
            // -------------------------------------------------
            ShellToCoreMessage::SemanticSearchRequest {
                request_id,
                conversation_id,
                query,
                scope,
                options,
                meta,
            } => {
                // Log request (ST-0304: request_id, query, results_count)
                log_info(&format!(
                    "Semantic search request: request_id={}, query=\"{}\"",
                    request_id, query
                ));

                // Search, and take an empty list if it panics
                let (results, skipped_invalid_vectors) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        self.semantic_search
                            .query_with_stats(&query, &scope, &options)
                    }))
                    .unwrap_or_else(|_| {
                        log_error(&format!(
                            "Semantic search panicked for request_id={}, query=\"{}\"",
                            request_id, query
                        ));
                        (vec![], 0)
                    });

                // Log skipped invalid vectors summary with request_id (ST-0304F)
                if skipped_invalid_vectors > 0 {
                    log_info(&format!(
                        "semantic_search skipped_invalid_vectors={} request_id={}",
                        skipped_invalid_vectors, request_id
                    ));
                }

                // Log results count
                log_info(&format!(
                    "Semantic search response: request_id={}, results_count={}",
                    request_id,
                    results.len()
                ));

                Ok(IpcMessage::CoreToShell(
                    CoreToShellMessage::SemanticSearchResults {
                        request_id,
                        conversation_id,
                        results,
                        meta,
                    },
                ))
            }

            ShellToCoreMessage::SemanticIndexRequest {
                request_id,
                conversation_id,
                target,
                meta,
            } => {
                // Log request (ST-0403, ST-0802)
                log_info(&format!(
                    "Semantic index request: request_id={}, target={:?}",
                    request_id, target
                ));

                // ST-0802: Dispatch on target for targeted indexing
                let start_time = std::time::Instant::now();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    match target.as_deref() {
                        Some("logs") => self
                            .semantic_search
                            .index_logs()
                            .map(IndexSummary::of_chunks),
                        Some("history") => self
                            .semantic_search
                            .index_history()
                            .map(IndexSummary::of_chunks),
                        Some("chat") | Some("chat_summary") => self
                            .semantic_search
                            .index_chats(&router.memory())
                            .map(IndexSummary::of_chunks),
                        None => {
                            // ST-0890.1: code and docs first, then what the user
                            // produced. One of the latter failing must not hide
                            // the rest, so it is logged and the others go on.
                            let summary = self.semantic_search.build_index(&repo_root())?;
                            for (name, result) in [
                                ("logs", self.semantic_search.index_logs()),
                                ("history", self.semantic_search.index_history()),
                                ("chats", self.semantic_search.index_chats(&router.memory())),
                            ] {
                                if let Err(e) = result {
                                    eprintln!("[WARN] could not index {name}: {e:?}");
                                }
                            }
                            Ok(summary)
                        }
                        Some(other) => Err(
                            crate::core::semantic_search::service::IndexError::Discovery(format!(
                                "Unknown target: {}",
                                other
                            )),
                        ),
                    }
                }));

                // There are three outcomes: it worked, it returned an error, or
                // it panicked. The outer Result is from catch_unwind.
                let (status, files_indexed, chunks_written, vectors_written) = match result {
                    Ok(Ok(summary)) => {
                        let duration_ms = start_time.elapsed().as_millis() as u64;
                        log_info(&format!(
                            "Semantic index response: request_id={}, files_processed={}, chunks_upserted={}, vectors_upserted={}, duration_ms={}",
                            request_id,
                            summary.files_processed,
                            summary.chunks_upserted,
                            summary.vectors_upserted,
                            duration_ms
                        ));
                        (
                            IndexStatus::Ok,
                            summary.files_processed,
                            summary.chunks_upserted,
                            summary.vectors_upserted,
                        )
                    }
                    Ok(Err(e)) => {
                        let error_msg = format!("{}", e);
                        log_error(&format!(
                            "Semantic index failed: request_id={}, error={}",
                            request_id, error_msg
                        ));
                        (IndexStatus::Err(error_msg), 0, 0, 0)
                    }
                    Err(_) => {
                        let error_msg = "Indexing panicked".to_string();
                        log_error(&format!(
                            "Semantic index panicked: request_id={}",
                            request_id
                        ));
                        (IndexStatus::Err(error_msg), 0, 0, 0)
                    }
                };

                let duration_ms = start_time.elapsed().as_millis() as u64;

                Ok(IpcMessage::CoreToShell(
                    CoreToShellMessage::SemanticIndexResults {
                        request_id,
                        conversation_id,
                        status,
                        files_indexed,
                        chunks_written,
                        vectors_written,
                        duration_ms,
                        meta,
                    },
                ))
            }
        }
    }

    /// Returns an error message for the shell, with this text. It names no request,
    /// because here it is not known which one failed.
    fn error(&self, message: &str, meta: Option<IpcMeta>) -> IpcMessage {
        IpcMessage::CoreToShell(CoreToShellMessage::Error {
            request_id: None,
            conversation_id: None,
            message: message.into(),
            meta,
        })
    }

    // ============================================================================
    // Integration Points: A Try Without a Shell
    // ============================================================================

    /// STUB: sends one fixed message through the bus and prints the answer, to see
    /// that it works. Nothing calls it now.
    pub fn start(&mut self, router: &InferenceRouter) {
        log_info("IPC Bus starting... (legacy v0.1 stub)");

        let simulated = ShellToCoreMessage::UserText {
            request_id: "req-demo".into(),
            conversation_id: "session-demo".into(),
            text: "hello from shell (stub)".into(),
            meta: None,
            extra: serde_json::json!({ "source": "shell" }),
        };

        let inbound = IpcMessage::ShellToCore(simulated);
        let outbound = self.process_ipc_message(inbound, router);

        log_debug(&format!("Stub output: {:?}", outbound));
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::inference_router::InferenceRouter;
    use crate::interprocess_communication::messages::{
        CoreToShellMessage, SearchOptions, SearchScope,
    };

    /// Returns a router with no skills and the memory at its default place.
    fn create_test_router() -> InferenceRouter {
        use crate::core::memory::MemoryCache;
        use crate::core::skills::registry::SkillRegistry;
        use std::sync::Arc;

        // The memory is opened at its default place
        let memory = MemoryCache::new().expect("Failed to create test memory cache");

        // Create an empty skill registry
        let skills = Arc::new(SkillRegistry::new());

        InferenceRouter::new(memory, skills)
    }

    /// A search through the bus comes back with the number of its request, and
    /// every result has a text and a path.
    ///
    /// It uses the index that this computer has. Without one there are no results,
    /// and only the way there and back is tested.
    #[test]
    fn test_ipc_roundtrip_returns_results() {
        let mut bus = IpcBus::new();
        let router = create_test_router();

        // Create a semantic search request
        let request_id = "test-request-1".to_string();
        let conversation_id = "test-conv-1".to_string();
        let query = "tts backend".to_string();

        let request = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            query: query.clone(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let inbound = IpcMessage::ShellToCore(request);
        let response = bus.process_ipc_message(inbound, &router);

        // Verify response structure
        match response {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                request_id: resp_request_id,
                conversation_id: _resp_conv_id,
                results,
                ..
            }) => {
                // Verify request_id round-trips
                assert_eq!(resp_request_id, request_id, "request_id should round-trip");

                // If we have results, verify they have required fields
                if !results.is_empty() {
                    assert!(
                        !results[0].snippet.is_empty(),
                        "First result should have non-empty snippet"
                    );
                    assert!(
                        !results[0].path.is_empty(),
                        "First result should have non-empty path"
                    );
                }
                // Note: We don't assert results.len() > 0 because the index may not exist
                // in the test environment. The important thing is that the IPC round-trip works.
            }
            _ => panic!("Expected SemanticSearchResults, got {:?}", response),
        }
    }

    /// A search that finds nothing returns an empty list and does not crash.
    ///
    /// It uses the index of this computer, which may be missing or may have
    /// results. Both are fine here.
    #[test]
    fn test_missing_index_returns_empty_no_crash() {
        let mut bus = IpcBus::new();
        let router = create_test_router();

        let request_id = "test-request-2".to_string();
        let conversation_id = "test-conv-2".to_string();

        let request = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            query: "test query".to_string(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let inbound = IpcMessage::ShellToCore(request);
        let response = bus.process_ipc_message(inbound, &router);

        // Should return empty results, not panic or error
        match response {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                request_id: resp_request_id,
                results,
                ..
            }) => {
                assert_eq!(resp_request_id, request_id, "request_id should match");
                // Without an index this is empty
                assert!(
                    results.is_empty() || results.iter().all(|r| !r.snippet.is_empty()),
                    "Results should be empty or valid"
                );
            }
            IpcMessage::CoreToShell(CoreToShellMessage::Error { .. }) => {
                // Error message is also acceptable (though empty results preferred)
                // The key is that we don't panic
            }
            _ => panic!("Unexpected response type: {:?}", response),
        }
    }

    /// The same search twice gives the same results in the same order.
    ///
    /// It uses the index of this computer. Without one there is nothing to
    /// compare.
    #[test]
    fn test_deterministic_ordering_preserved_over_ipc() {
        let mut bus = IpcBus::new();
        let router = create_test_router();

        let request_id_1 = "test-request-3a".to_string();
        let request_id_2 = "test-request-3b".to_string();
        let conversation_id = "test-conv-3".to_string();
        let query = "test query".to_string();

        // Send first request
        let request1 = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id_1.clone(),
            conversation_id: conversation_id.clone(),
            query: query.clone(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let response1 = bus.process_ipc_message(IpcMessage::ShellToCore(request1), &router);

        // Send second request (same query)
        let request2 = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id_2.clone(),
            conversation_id: conversation_id.clone(),
            query: query.clone(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let response2 = bus.process_ipc_message(IpcMessage::ShellToCore(request2), &router);

        // Extract results from both responses
        let results1 = match response1 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results,
            _ => vec![],
        };

        let results2 = match response2 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results,
            _ => vec![],
        };

        // If we have results, verify deterministic ordering
        if !results1.is_empty() && !results2.is_empty() {
            assert_eq!(
                results1.len(),
                results2.len(),
                "Results should have same length"
            );

            // Verify ordering and key fields match
            for (r1, r2) in results1.iter().zip(results2.iter()) {
                assert_eq!(r1.path, r2.path, "Paths should match");
                assert_eq!(r1.start_line, r2.start_line, "Start lines should match");
                assert_eq!(r1.end_line, r2.end_line, "End lines should match");
                // Allow small floating point differences in score
                assert!(
                    (r1.score - r2.score).abs() < 1e-5,
                    "Scores should match: {} vs {}",
                    r1.score,
                    r2.score
                );
            }
        }
        // If both are empty, that's also deterministic
    }

    /// A search through the bus returns an answer and does not panic.
    ///
    /// STUB: the part that catches a panic is not tested, because the service here
    /// does not panic.
    #[test]
    fn test_panic_behavior_caught() {
        // TODO: give the bus a service that panics, and check that the answer
        // is an empty list.

        let mut bus = IpcBus::new();
        let router = create_test_router();

        let request_id = "test-panic-1".to_string();
        let conversation_id = "test-conv-panic".to_string();

        // A normal request, which the service can answer
        let request = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            query: "test".to_string(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let inbound = IpcMessage::ShellToCore(request);

        // If the service did panic, the bus would have to catch it
        let response = bus.process_ipc_message(inbound, &router);

        // Verify we got a response (not a panic)
        match response {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                request_id: resp_request_id,
                ..
            }) => {
                assert_eq!(resp_request_id, request_id, "request_id should match");
                // Results can be empty (if no index) or populated
            }
            _ => panic!("Expected SemanticSearchResults, got {:?}", response),
        }
    }

    /// A vector of the wrong length in the database is skipped, and the good one
    /// next to it is still found.
    #[test]
    fn test_wrong_dims_version_skipped() {
        use crate::core::semantic_search::database;
        use crate::core::semantic_search::vectorizer::{VECTOR_DIMS, VECTOR_VERSION};
        use rusqlite::params;
        use std::fs;
        use tempfile::TempDir;

        // Create a temporary database
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join("test_semantic_search.sqlite");

        // Create the database file
        fs::File::create(&db_path).expect("Failed to create test DB");

        // Open connection and create schema
        let conn = rusqlite::Connection::open(&db_path).expect("Failed to open test DB");

        // Create tables (simplified schema for test)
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

        // Insert a chunk with correct dims/version
        let correct_chunk_id = "correct-chunk-1";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                correct_chunk_id,
                "code",
                "test-workspace",
                "test.rs",
                1,
                10,
                "fn test() { println!(\"hello\"); }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert correct chunk");

        // Insert vector with correct dims/version
        let correct_vector = vec![0.1f32; VECTOR_DIMS];
        let correct_vector_bytes =
            crate::core::semantic_search::vectorizer::serialize_f32_le(&correct_vector);
        conn.execute(
            "INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                correct_chunk_id,
                VECTOR_DIMS as i64,
                correct_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert correct vector");

        // Insert a chunk with WRONG dims
        let wrong_dims_chunk_id = "wrong-dims-chunk-1";
        conn.execute(
            "INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                wrong_dims_chunk_id,
                "code",
                "test-workspace",
                "test2.rs",
                1,
                10,
                "fn wrong() { }",
                "2024-01-01T00:00:00Z"
            ],
        ).expect("Failed to insert wrong dims chunk");

        // Insert vector with WRONG dims (e.g., 2048 instead of 4096)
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
                wrong_dims_chunk_id,
                wrong_dims as i64,
                wrong_vector_bytes,
                VECTOR_VERSION as i64,
                "2024-01-01T00:00:00Z"
            ],
        )
        .expect("Failed to insert wrong dims vector");

        // Now test fetch_candidates - it should skip the wrong-dims candidate
        let scope = SearchScope {
            sources: None,
            workspace: None,
            path_prefix: None,
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        // Called directly with our own connection, so the index of this
        // computer is not touched
        let (candidates, _) = database::fetch_candidates(&conn, &scope, VECTOR_VERSION)
            .expect("fetch_candidates should not fail");

        // Should only return the correct candidate, not the wrong-dims one
        assert_eq!(candidates.len(), 1, "Should only return correct candidate");
        assert_eq!(
            candidates[0].chunk_id, correct_chunk_id,
            "Should return correct chunk"
        );
        assert_eq!(candidates[0].dims, VECTOR_DIMS, "Dims should match");
    }

    /// The same search twice gives the same results, also after they went to JSON
    /// and back.
    ///
    /// It uses the index of this computer.
    #[test]
    fn test_end_to_end_determinism_survives_serialization() {
        let mut bus = IpcBus::new();
        let router = create_test_router();

        let request_id_1 = "test-determinism-1".to_string();
        let request_id_2 = "test-determinism-2".to_string();
        let conversation_id = "test-conv-determinism".to_string();
        let query = "tts backend router".to_string();

        // Send first request
        let request1 = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id_1.clone(),
            conversation_id: conversation_id.clone(),
            query: query.clone(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let response1 = bus.process_ipc_message(IpcMessage::ShellToCore(request1), &router);

        // Send second request (identical)
        let request2 = ShellToCoreMessage::SemanticSearchRequest {
            request_id: request_id_2.clone(),
            conversation_id: conversation_id.clone(),
            query: query.clone(),
            scope: SearchScope::default(),
            options: SearchOptions::default(),
            meta: None,
        };

        let response2 = bus.process_ipc_message(IpcMessage::ShellToCore(request2), &router);

        // Extract results from both responses (clone to avoid move)
        let results1 = match &response1 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results.clone(),
            _ => vec![],
        };

        let results2 = match &response2 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results.clone(),
            _ => vec![],
        };

        // Verify byte-for-byte identical results
        assert_eq!(
            results1.len(),
            results2.len(),
            "Results should have same length"
        );

        // Verify each result is byte-for-byte identical in key fields
        for (i, (r1, r2)) in results1.iter().zip(results2.iter()).enumerate() {
            assert_eq!(
                r1.path, r2.path,
                "Result {}: paths should match exactly: {:?} vs {:?}",
                i, r1.path, r2.path
            );
            assert_eq!(
                r1.start_line, r2.start_line,
                "Result {}: start_line should match exactly: {} vs {}",
                i, r1.start_line, r2.start_line
            );
            assert_eq!(
                r1.end_line, r2.end_line,
                "Result {}: end_line should match exactly: {} vs {}",
                i, r1.end_line, r2.end_line
            );
            // Decimal numbers are compared with a tiny tolerance
            assert!(
                (r1.score - r2.score).abs() < 1e-6,
                "Result {}: scores should match exactly: {} vs {}",
                i,
                r1.score,
                r2.score
            );
            assert_eq!(
                r1.snippet, r2.snippet,
                "Result {}: snippets should match exactly: {:?} vs {:?}",
                i, r1.snippet, r2.snippet
            );
            assert_eq!(
                r1.source, r2.source,
                "Result {}: sources should match exactly: {:?} vs {:?}",
                i, r1.source, r2.source
            );
            assert_eq!(
                r1.workspace, r2.workspace,
                "Result {}: workspaces should match exactly: {:?} vs {:?}",
                i, r1.workspace, r2.workspace
            );
        }

        // Verify serialization round-trip preserves determinism
        use crate::interprocess_communication::codec;
        let serialized1 = codec::encode(&response1).expect("Should serialize response1");
        let serialized2 = codec::encode(&response2).expect("Should serialize response2");

        // Deserialize and verify results are still identical
        let deserialized1: IpcMessage =
            codec::decode(&serialized1).expect("Should deserialize response1");
        let deserialized2: IpcMessage =
            codec::decode(&serialized2).expect("Should deserialize response2");

        let results1_after_serde = match deserialized1 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results,
            _ => vec![],
        };

        let results2_after_serde = match deserialized2 {
            IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                results, ..
            }) => results,
            _ => vec![],
        };

        // Verify results are still identical after serialization
        assert_eq!(
            results1_after_serde.len(),
            results2_after_serde.len(),
            "Results should have same length after serialization"
        );

        for (i, (r1, r2)) in results1_after_serde
            .iter()
            .zip(results2_after_serde.iter())
            .enumerate()
        {
            assert_eq!(
                r1.path, r2.path,
                "After serde, result {} paths should match",
                i
            );
            assert_eq!(
                r1.start_line, r2.start_line,
                "After serde, result {} start_line should match",
                i
            );
            assert_eq!(
                r1.end_line, r2.end_line,
                "After serde, result {} end_line should match",
                i
            );
            assert!(
                (r1.score - r2.score).abs() < 1e-6,
                "After serde, result {} scores should match: {} vs {}",
                i,
                r1.score,
                r2.score
            );
            assert_eq!(
                r1.snippet, r2.snippet,
                "After serde, result {} snippets should match",
                i
            );
        }
    }

    /// Searches for names from the code of TalkOS find the file they are in.
    ///
    /// The test builds an index of this repository in a temporary folder. Then it
    /// asks for 10 names, and at least 7 have to have their file among the first 5
    /// results. The list of names and files is `acceptance_queries` below.
    ///
    /// It takes long, so it only runs when asked for.
    #[test]
    #[ignore] // Ignored by default - run manually with: cargo test -- --ignored
    fn test_m1_acceptance_repo_docs_search() {
        use crate::core::fs::repo_root::repo_root;
        use crate::core::semantic_search::SemanticSearchService;
        use tempfile::TempDir;

        // Step 1: Create temp directory for index DB
        let temp_dir = TempDir::new().expect("Failed to create temp directory");
        let temp_db_path = temp_dir.path().join("semantic_search.sqlite");

        // The guard points TalkOS to this database through an environment
        // variable, and puts that back when it goes out of use, also after a
        // panic.
        use crate::core::semantic_search::database::tests::TestDbPathGuard;
        let _guard = TestDbPathGuard::new(&temp_db_path);

        // Step 2: Run indexing at the start of the test (ST-0595: use centralized repo_root)
        let repo_root_path = repo_root();
        let service = SemanticSearchService::new();

        let index_start = std::time::Instant::now();
        let index_result = service.build_index(&repo_root_path);
        let index_duration_ms = index_start.elapsed().as_millis() as u64;

        // Assert indexing succeeded
        let (_files_indexed, _chunks_written, _vectors_written) = match index_result {
            Ok(summary) => {
                assert!(
                    summary.files_processed > 0,
                    "Index should process at least one file"
                );
                assert!(
                    summary.chunks_upserted > 0,
                    "Index should create at least one chunk"
                );
                assert!(
                    summary.vectors_upserted > 0,
                    "Index should create at least one vector"
                );

                // Print index summary
                eprintln!(
                    "INDEX: files={} chunks={} vectors={} time={}ms",
                    summary.files_processed,
                    summary.chunks_upserted,
                    summary.vectors_upserted,
                    index_duration_ms
                );

                (
                    summary.files_processed,
                    summary.chunks_upserted,
                    summary.vectors_upserted,
                )
            }
            Err(e) => {
                panic!("Index build failed: {}", e);
            }
        };

        // Step 3: Run the 10 acceptance queries against the fresh index
        let mut bus = IpcBus::new();
        let router = create_test_router();

        // Define acceptance queries with expected file suffixes (using ends_with matching)
        let acceptance_queries: Vec<(&str, &str)> = vec![
            ("SemanticSearchService", "service.rs"),
            ("build_index", "service.rs"),
            ("SemanticSearchRequest", "messages.rs"),
            ("SemanticSearchResults", "messages.rs"),
            ("SearchScope", "messages.rs"),
            ("SearchOptions", "messages.rs"),
            ("fetch_candidates", "database.rs"),
            ("vectorize_text", "vectorizer.rs"),
            ("format_snippet", "service.rs"),
            ("SemanticIndexRequest", "messages.rs"),
        ];

        // Track results
        let mut pass_count = 0;
        let mut results: Vec<(String, bool, Option<usize>, String)> = Vec::new();

        // Run each acceptance query
        for (query, expected_suffix) in &acceptance_queries {
            let request_id = format!("acceptance-{}", query);
            let conversation_id = "acceptance-test".to_string();

            let search_request = ShellToCoreMessage::SemanticSearchRequest {
                request_id: request_id.clone(),
                conversation_id: conversation_id.clone(),
                query: query.to_string(),
                scope: SearchScope::default(),
                options: SearchOptions {
                    top_k: 5, // Check top 5 results
                    min_score: Some(0.0),
                },
                meta: None,
            };

            let search_response =
                bus.process_ipc_message(IpcMessage::ShellToCore(search_request), &router);

            // Check if correct file appears in top 5 (using ends_with matching)
            let mut found = false;
            let mut best_rank: Option<usize> = None;
            let mut best_path = String::new();

            match search_response {
                IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                    results: search_results,
                    ..
                }) => {
                    for (idx, result) in search_results.iter().take(5).enumerate() {
                        if result.path.ends_with(expected_suffix) {
                            found = true;
                            best_rank = Some(idx + 1);
                            best_path = result.path.clone();
                            break;
                        }
                    }

                    // If not found in top 5, record the top result path for debugging
                    if !found && !search_results.is_empty() {
                        best_path = search_results[0].path.clone();
                    }
                }
                _ => {
                    // Unexpected response type
                }
            }

            if found {
                pass_count += 1;
            }

            results.push((query.to_string(), found, best_rank, best_path));
        }

        // Step 4: Score threshold and print compact report
        let threshold = 7;
        let passed = pass_count >= threshold;

        // Print compact report
        eprintln!("\n=== ST-0490B M1 Acceptance Test Results ===");
        eprintln!("Pass threshold: {}/10", threshold);
        eprintln!("Actual pass count: {}/10", pass_count);
        eprintln!("Status: {}\n", if passed { "PASS" } else { "FAIL" });

        for (query, found, rank_opt, path) in &results {
            if *found {
                eprintln!("PASS {} rank={} path={}", query, rank_opt.unwrap(), path);
            } else {
                eprintln!("FAIL {} top1={}", query, path);
            }
        }
        eprintln!("==========================================\n");

        // Assert pass threshold
        // Note: TestDbPathGuard will clean up environment variable on drop
        assert!(
            passed,
            "M1 Acceptance Test failed: {}/10 queries passed (threshold: {}/10)",
            pass_count, threshold
        );
    }
}

// END OF FILE
