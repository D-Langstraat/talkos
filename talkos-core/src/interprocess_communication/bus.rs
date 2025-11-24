// -------------------------------------------------------------
// interprocess_communication/bus.rs
// -------------------------------------------------------------
// TalkOS IPC Bus (v0.3 - Error-Handled Edition)
//
// This module processes IPC messages between:
//   • talkos-shell  → user requests
//   • talkos-core   → routing + inference logic
//   • skills runtime (future)
//
// v0.3 adds:
//   • structured error handling (IpcError)
//   • JSON-based codec integration
//   • basic logging with timestamps + log levels
//
// This builds the foundation for real IPC transports in v0.4+.
// -------------------------------------------------------------

use crate::core::inference_router::{InferenceRouter, RouteDecision};
use crate::interprocess_communication::codec;
use crate::interprocess_communication::messages::{
    CoreToShellMessage,
    IpcMessage,
    ShellToCoreMessage,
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
    pub fn process_ipc_message(
        &mut self,
        inbound: IpcMessage,
        router: InferenceRouter,
    ) -> IpcMessage {
        log_debug(&format!("Inbound IPC message: {:?}", inbound));

        // Encode inbound for logging (JSON serialization)
        if codec::encode(&inbound).is_err() {
            log_error("Failed to encode inbound IPC message.");
            return self.error("Codec encode failure.");
        }

        // Process the message depending on direction and type
        match self.handle_inbound(inbound, router) {
            Ok(response) => {
                // Attempt to encode response (debug only)
                let _ = codec::encode(&response);

                log_debug(&format!("Outbound IPC message: {:?}", response));
                response
            }
            Err(err) => {
                log_error(&format!("IPC error encountered: {:?}", err));
                self.error(&format!("IPC error: {:?}", err))
            }
        }
    }

    // ---------------------------------------------------------
    // INTERNAL: Select message handler based on message type
    // ---------------------------------------------------------
    fn handle_inbound(
        &mut self,
        inbound: IpcMessage,
        router: InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match inbound {
            IpcMessage::ShellToCore(msg) => {
                self.handle_shell_to_core(msg, router)
            }

            IpcMessage::CoreToShell(_) => Err(IpcError::InvalidDirection(
                "Shell should not send CoreToShellMessage".into(),
            )),

            IpcMessage::CoreToSkills(_) |
            IpcMessage::SkillsToCore(_) => Err(IpcError::Unsupported(
                "Skills IPC not implemented in v0.3".into(),
            )),
        }
    }

    // ---------------------------------------------------------
    // INTERNAL: Handle Shell → Core flow
    // ---------------------------------------------------------
    fn handle_shell_to_core(
        &mut self,
        msg: ShellToCoreMessage,
        router: InferenceRouter,
    ) -> IpcResult<IpcMessage> {
        match msg {
            ShellToCoreMessage::UserText {
                request_id,
                conversation_id,
                text,
                meta: _,
            } => {
                log_info("Routing Shell → Core user text.");

                // Route text through the inference router
                let decision = router.route_shell_message(&text);

                Ok(IpcMessage::CoreToShell(
                    CoreToShellMessage::RouteResult {
                        request_id,
                        conversation_id,
                        decision,
                    },
                ))
            }

            ShellToCoreMessage::Shutdown { conversation_id } => Err(
                IpcError::Unsupported(format!(
                    "Shutdown not implemented yet. Conversation ID: {}",
                    conversation_id
                )),
            ),
        }
    }

    // ---------------------------------------------------------
    // Produce a structured error message for the shell
    // ---------------------------------------------------------
    fn error(&self, message: &str) -> IpcMessage {
        IpcMessage::CoreToShell(CoreToShellMessage::Error {
            request_id: None,
            conversation_id: None,
            message: message.into(),
        })
    }

    // ---------------------------------------------------------
    // LEGACY: v0.1 start() demo stub
    // ---------------------------------------------------------
    pub fn start(&mut self, router: InferenceRouter) {
        log_info("IPC Bus starting… (legacy v0.1 stub)");

        let simulated = ShellToCoreMessage::UserText {
            request_id: "req-demo".into(),
            conversation_id: "session-demo".into(),
            text: "hello from shell (stub)".into(),
            meta: serde_json::json!({}),
        };

        let inbound = IpcMessage::ShellToCore(simulated);
        let outbound = self.process_ipc_message(inbound, router);

        log_debug(&format!("Stub output: {:?}", outbound));
    }
}
