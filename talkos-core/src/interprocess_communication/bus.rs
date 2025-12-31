// -------------------------------------------------------------
// File: talkos-core/src/interprocess_communication/bus.rs
// -------------------------------------------------------------
// TalkOS IPC Bus (v1.0 - Async-Ready)
// -------------------------------------------------------------
//
// The IPC bus is the traffic cop between TalkOS processes.
//
// It receives a top-level `IpcMessage`, validates the direction
// (who is allowed to talk to whom), and then dispatches the
// inner message to the correct handler.
//
// In this v1.0 design, everything still runs in-process, but the
// public API and enums are shaped to work for a real multi-process
// IPC transport later (sockets, pipes, shared memory, etc.).
//
// Responsibilities:
//   - Validate IPC message direction (Shell/Core/Skills)
//   - Invoke the InferenceRouter for text routing
//   - Provide a memory API via `MemoryOp` messages
//   - Handle basic session lifecycle messages
//   - Emit structured CoreToShell errors on failure
//
// Async-ready design notes:
//   - Today, message handling is synchronous: one inbound
//     `IpcMessage` -> one outbound `IpcMessage`.
//   - The structure, however, already anticipates future streaming
//     updates (partial inference results, progress, etc.).
// -------------------------------------------------------------

use std::sync::Arc;

use crate::core::inference_router::InferenceRouter;
use crate::core::semantic_search::SemanticSearchService;
use crate::interprocess_communication::codec;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, LogLevel, MemoryOp, ShellToCoreMessage,
};

// -------------------------------------------------------------
// IPC Error Type
// -------------------------------------------------------------
//
// Internal error enum used inside the IPC bus. These errors are
// NOT exposed directly across the IPC boundary. Instead, we
// translate them into `CoreToShellMessage::Error`, so the shell
// always receives a well-formed protocol message.
// -------------------------------------------------------------
#[derive(Debug)]
pub enum IpcError {
    /// Serialization / deserialization failure
    CodecFailure(String),

    /// A message was sent along a direction that is not allowed
    /// (for example, Shell tried to send CoreToShellMessage).
    InvalidDirection(String),

    /// A message variant is valid in the protocol, but not yet
    /// implemented in this version of the bus.
    Unsupported(String),

    /// The router or a downstream subsystem reported an error.
    RoutingFailure(String),
}

/// Convenience result alias used inside this module.
pub type IpcResult<T> = Result<T, IpcError>;

// -------------------------------------------------------------
// Basic Logger (console-based)
// -------------------------------------------------------------
//
// For now, the bus logs directly to stdout with a simple
// timestamped prefix. In later versions, this can forward into
// a centralized logging subsystem.
// -------------------------------------------------------------
fn timestamp() -> String {
    use chrono::Local;
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn log_info(msg: &str) {
    println!("[{}][INFO]  {}", timestamp(), msg);
}

fn log_warn(msg: &str) {
    println!("[{}][WARN]  {}", timestamp(), msg);
}

fn log_error(msg: &str) {
    println!("[{}][ERROR] {}", timestamp(), msg);
}

fn log_debug(msg: &str) {
    println!("[{}][DEBUG] {}", timestamp(), msg);
}

// -------------------------------------------------------------
// IPC Bus Type
// -------------------------------------------------------------
//
// The bus holds shared services that handle IPC messages:
//   - semantic_search: Semantic search service (ST-0103)
//   - Future: transport handles, connection pools, metrics / tracing hooks
// -------------------------------------------------------------
pub struct IpcBus {
    /// Semantic search service (shared via Arc for thread safety)
    pub semantic_search: Arc<SemanticSearchService>,
}

impl IpcBus {
    /// Construct a new IPC bus instance.
    ///
    /// Creates a shared SemanticSearchService instance that will be
    /// used for the lifetime of the bus.
    pub fn new() -> Self {
        let semantic_search = Arc::new(SemanticSearchService::new());
        IpcBus { semantic_search }
    }

    // ---------------------------------------------------------
    // PUBLIC: Process one IPC message safely
    // ---------------------------------------------------------
    //
    // This is the main entrypoint used by callers. It:
    //   1) Logs the inbound message
    //   2) Optionally encodes it for debugging / validation
    //   3) Dispatches to a specific handler based on direction
    //   4) Logs and returns a single outbound IpcMessage
    //
    // On any internal error, this function never panics; it
    // instead produces a structured CoreToShell error message.
    // ---------------------------------------------------------
    pub fn process_ipc_message(
        &mut self,
        inbound: IpcMessage,
        router: &InferenceRouter,
    ) -> IpcMessage {
        log_debug(&format!("Inbound IPC message: {:?}", inbound));

        // Attempt to encode inbound message for debug validation.
        // Failure here should NOT crash the process - we log and
        // return a protocol error message instead.
        if codec::encode(&inbound).is_err() {
            log_error("Failed to encode inbound IPC message.");
            return self.error("Codec encode failure.", None);
        }

        match self.handle_inbound(inbound, router) {
            Ok(response) => {
                // Best-effort encode on the outbound side as well.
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

    // ---------------------------------------------------------
    // INTERNAL: Select message handler based on direction
    // ---------------------------------------------------------
    //
    // `IpcMessage` is a top-level enum that distinguishes:
    //   - ShellToCore
    //   - CoreToShell
    //   - CoreToSkills
    //   - SkillsToCore
    //
    // From the bus perspective, only SOME directions are valid
    // for a given entrypoint. In this in-process Shell -> Core
    // usage, we expect only ShellToCore inbound.
// ---------------------------------------------------------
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

    // ---------------------------------------------------------
    // INTERNAL: Handle Shell -> Core flow
    // ---------------------------------------------------------
    //
    // All valid ShellToCore messages are handled here. This is
    // where we bridge from "IPC envelope" into actual TalkOS
    // subsystems like the router and memory engine.
// ---------------------------------------------------------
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
                        // MemoryCache::get now returns Result<Option<KvEntry>, _>
                        // We map KvEntry -> String while swallowing errors.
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
                        // episodic_memory -> Vec<EpisodicEvent> -> JSON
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
            // For now these only emit log events back to the
            // shell. In a multi-session future, they will also
            // drive per-conversation state in the Core.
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

                // For now, "reset" simply wipes KV memory. In the
                // future, this can be scoped to a conversation.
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
            // Shutdown (not yet wired to an actual process
            // manager). We treat this as "unsupported" for now.
            // -------------------------------------------------
            ShellToCoreMessage::Shutdown {
                conversation_id,
                meta,
            } => Err(IpcError::Unsupported(format!(
                "Shutdown not implemented yet. Conversation ID: {}. Meta: {:?}",
                conversation_id, meta
            ))),

            // -------------------------------------------------
            // Semantic Search Request (ST-0103)
            //
            // Shell requests a semantic search over the codebase.
            // The bus routes this to SemanticSearchService which
            // owns the search behavior.
            // -------------------------------------------------
            ShellToCoreMessage::SemanticSearchRequest {
                request_id,
                conversation_id,
                query,
                scope,
                options,
                meta,
            } => {
                log_info("Handling Shell -> Core semantic search request.");

                // Route to SemanticSearchService
                let results = self.semantic_search.query(&query, &scope, &options);

                Ok(IpcMessage::CoreToShell(
                    CoreToShellMessage::SemanticSearchResults {
                        request_id,
                        conversation_id,
                        results,
                        meta,
                    },
                ))
            }
        }
    }

    // ---------------------------------------------------------
    // Produce a structured error message for the shell
    // ---------------------------------------------------------
    //
    // Instead of returning bare strings or panicking, the bus
    // always wraps failures inside a proper protocol-level error
    // message so the Shell can display or log it.
// ---------------------------------------------------------
    fn error(&self, message: &str, meta: Option<IpcMeta>) -> IpcMessage {
        IpcMessage::CoreToShell(CoreToShellMessage::Error {
            request_id: None,
            conversation_id: None,
            message: message.into(),
            meta,
        })
    }

    // ---------------------------------------------------------
    // LEGACY: v0.1 start() demo stub
    // ---------------------------------------------------------
    //
    // This helper is preserved so that the Core binary can still
    // do a quick smoke-test run without a real shell process.
    // It builds a hard-coded user text message, sends it through
    // the bus, and logs the result.
// ---------------------------------------------------------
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
