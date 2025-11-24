// -------------------------------------------------------------
// talkos-shell/src/main.rs
// -------------------------------------------------------------
// TalkOS Shell (v0.2)
// -------------------------------------------------------------
// Adds basic logging with timestamps + log levels so that
// shell behavior matches the IPC Bus logging style.
//
// Future versions will:
//   • capture live user input (REPL)
//   • stream microphone audio → STT
//   • manage full session context
//
// For now, the shell simulates sending one message to Core,
// logs each step, and prints the Core → Shell response.
// -------------------------------------------------------------

use talkos_core::interprocess_communication::messages::{
    ShellToCoreMessage,
    IpcMessage,
    CoreToShellMessage,
};

use talkos_core::core::memory::MemoryCache;
use talkos_core::core::inference_router::InferenceRouter;
use talkos_core::interprocess_communication::bus::IpcBus;

// -------------------------------------------------------------
// Simple Shell Logger (mirrors IPC Bus logger)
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
// SHELL ENTRYPOINT
// -------------------------------------------------------------
fn main() {
    log_info("TalkOS Shell starting…");

    // Create router + memory (temporary: shell + core same binary)
    let memory = MemoryCache::new();
    let router = InferenceRouter::new(memory);

    // ---------------------------------------------------------
    // Build a Shell → Core message
    // ---------------------------------------------------------
    let user_text = "hello from shell (real)";

    log_debug(&format!("Preparing user message: {}", user_text));

    let msg = ShellToCoreMessage::UserText {
        request_id: "req-shell-1".into(),
        conversation_id: "conv-shell-1".into(),
        text: user_text.to_string(),
        meta: serde_json::json!({
            "source": "shell",
            "input_mode": "text"
        }),
    };

    let wrapped = IpcMessage::ShellToCore(msg);

    log_info("Sending message to Core…");
    log_debug(&format!("Shell → Core message: {:?}", wrapped));

    // ---------------------------------------------------------
    // Send message into IPC bus
    // ---------------------------------------------------------
    let mut bus = IpcBus::new();
    let response = bus.process_ipc_message(wrapped, router);

    log_info("Received Core → Shell response.");
    log_debug(&format!("Response: {:?}", response));

    log_info("TalkOS Shell done.");
}
