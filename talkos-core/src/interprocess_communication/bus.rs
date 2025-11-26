// -------------------------------------------------------------
// File: talkos-core/src/interprocess_communication/bus.rs
// -------------------------------------------------------------
// TalkOS IPC Bus (v1.0 - Async-Ready)
//
// The IPC bus is the “traffic cop” between TalkOS processes.
// It receives a top-level IpcMessage, validates direction,
// and dispatches to appropriate handlers.
//
// v1.0 upgrades:
//   • Supports TalkOS IPC Protocol v1.0 message set
//   • Preserves metadata (IpcMeta) end-to-end
//   • Adds memory operations via IPC
//   • Adds session control messages
//   • Adds async-ready inference update lanes
//   • Keeps routing stable even if memory errors occur
//
// NOTE ON ASYNC-READY DESIGN:
//   Inference is still synchronous today (router returns immediately),
//   but the bus now supports inference lifecycle messages so that
//   streaming/local+cloud backends can plug in later without
//   refactoring this contract.
// -------------------------------------------------------------

use crate::core::inference_router::InferenceRouter;
use crate::interprocess_communication::codec;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, LogLevel, MemoryOp, ShellToCoreMessage,
};

// -------------------------------------------------------------
// IPC Error Type
// -------------------------------------------------------------
#[derive(Debug)]
pub enum IpcError {
    CodecFailure(String),
    InvalidDirection(String),
    Unsupported(String),
    RoutingFailure(String),
}

pub type IpcResult<T> = Result<T, IpcError>;

// -------------------------------------------------------------
// Basic Logger (uses chrono for timestamps)
// -------------------------------------------------------------
// We keep this simple in v1.0.
// Later we can route logs into a real logging subsystem.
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
pub struct IpcBus;

impl IpcBus {
    pub fn new() -> Self {
        IpcBus
    }

    // ---------------------------------------------------------
    // PUBLIC: Process one IPC message safely
    // ---------------------------------------------------------
    //
    // Today this returns a single message, but the internals
    // are designed so we can later fan-out streaming updates.
    pub fn process_ipc_message(
        &mut self,
        inbound: IpcMessage,
        router: &InferenceRouter,
    ) -> IpcMessage {
        log_debug(&format!("Inbound IPC message: {:?}", inbound));

        // Encode inbound for logging (JSON serialization)
        if codec::encode(&inbound).is_err() {
            log_error("Failed to encode inbound IPC message.");
            return self.error("Codec encode failure.", None);
        }

        match self.handle_inbound(inbound, router) {
            Ok(response) => {
                // Attempt to encode response (debug only)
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
    fn handle_inbound(
        &mut self,
        inbound: IpcMessage,
        router: &InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match inbound {
            IpcMessage::ShellToCore(msg) => self.handle_shell_to_core(msg, router),

            // Shell should never emit these directions.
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
    // INTERNAL: Handle Shell → Core flow
    // ---------------------------------------------------------
    fn handle_shell_to_core(
        &mut self,
        msg: ShellToCoreMessage,
        router: &InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match msg {
            // -------------------------------------------------
            // User text is routed through the inference router.
            // -------------------------------------------------
            ShellToCoreMessage::UserText { .. } => {
                log_info("Routing Shell → Core user text.");

                // Router already knows how to convert ShellToCoreMessage
                // into a CoreToShellMessage with IDs preserved.
                let out = router.route_shell_message(msg);

                Ok(IpcMessage::CoreToShell(out))
            }

            // -------------------------------------------------
            // Memory operations requested by the shell.
            // -------------------------------------------------
            ShellToCoreMessage::MemoryRequest {
                request_id,
                conversation_id,
                op,
                meta,
            } => {
                log_info("Handling Shell → Core memory request.");

                let memory = router.memory();

                match op {
                    MemoryOp::GetKey { key } => {
                        // v1.1: convert Option<KvEntry> → Option<String>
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
            // Session / lifecycle control.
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

                // For now, reset means clearing KV memory.
                // Later we can introduce scoped per-session buffers.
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

            ShellToCoreMessage::Shutdown {
                conversation_id,
                meta,
            } => Err(IpcError::Unsupported(format!(
                "Shutdown not implemented yet. Conversation ID: {}. Meta: {:?}",
                conversation_id, meta
            ))),
        }
    }

    // ---------------------------------------------------------
    // Produce a structured error message for the shell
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
    // Kept for smoke-tests until we have a real transport loop.
    pub fn start(&mut self, router: &InferenceRouter) {
        log_info("IPC Bus starting… (legacy v0.1 stub)");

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
