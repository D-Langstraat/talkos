// -------------------------------------------------------------
// File: talkos-shell/src/main.rs
// -------------------------------------------------------------
// TalkOS Shell (v0.4 — Interactive Loop)
// -------------------------------------------------------------
//
// This binary acts as a very small, text-based shell for TalkOS.
// It is NOT the final UX; it is a developer-facing REPL that lets
// the team exercise the Core pipeline end-to-end:
//
//   • Read input from stdin
//   • Wrap it in a ShellToCoreMessage::UserText
//   • Send it through the in-process IPC bus
//   • Receive a CoreToShellMessage
//   • Print the router’s decision in a human-readable way
//
// For now, everything runs in a single OS process:
//
//   • MemoryCache (SQLite-backed durable memory)
//   • InferenceRouter (routing + episodic logging)
//   • IpcBus (IPC Protocol v1.0 message hub)
//
// Later, this shell will evolve into:
//
//   • A real CLI shell (multi-session, richer commands)
//   • A bridge to voice I/O
//   • A test harness for skills + inference engines
// -------------------------------------------------------------

use std::io::{self, Write};

use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::interprocess_communication::bus::IpcBus;
use talkos_core::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, ShellToCoreMessage,
};

// -------------------------------------------------------------
// Simple Shell Logger
// -------------------------------------------------------------
// The shell uses the same timestamped logging style as the Core
// IPC bus so logs feel consistent when reading combined output.
// This is intentionally minimal: it prints directly to stdout.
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
// Core → Shell message printer
// -------------------------------------------------------------
// This helper turns strongly-typed CoreToShellMessage variants
// into readable console output. It deliberately exposes the
// routing decision and memory behavior so developers can see
// how the Core is thinking without needing a debugger.
fn handle_core_message(msg: CoreToShellMessage) {
    match msg {
        // -----------------------------------------------------
        // Router decision for a user utterance
        // -----------------------------------------------------
        CoreToShellMessage::RouteResult {
            request_id,
            conversation_id,
            decision,
            ..
        } => {
            println!();
            println!("=== Route Result ===");
            println!("request_id:      {}", request_id);
            println!("conversation_id: {}", conversation_id);

            match decision {
                RouteDecision::SkillCall(skill) => {
                    println!("decision:        SkillCall");
                    println!("  skill_id:      {}", skill.skill_id);
                    println!("  args:          {}", skill.args);
                }
                RouteDecision::InferenceCall(inf) => {
                    println!("decision:        InferenceCall");
                    println!("  mode:          {:?}", inf.mode);
                    println!("  prompt:        {}", inf.prompt);
                }
                RouteDecision::Unclear {
                    reason,
                    suggested_followup,
                } => {
                    println!("decision:        Unclear");
                    println!("  reason:        {}", reason);
                    if let Some(fu) = suggested_followup {
                        println!("  suggestion:    {}", fu);
                    }
                }
            }

            println!("====================");
            println!();
        }

        // -----------------------------------------------------
        // Memory query/command responses
        // -----------------------------------------------------
        CoreToShellMessage::MemoryResponse {
            request_id,
            conversation_id,
            value,
            events_json,
            ..
        } => {
            println!();
            println!("=== Memory Response ===");

            // NOTE:
            // In the current protocol version, request_id is a plain String.
            // If we later make it optional, this print can be updated to
            // mirror the Error variant’s debug-style printing.
            println!("request_id:      {}", request_id);
            println!("conversation_id: {}", conversation_id);
            println!("value:           {:?}", value);
            println!("events_json:     {:?}", events_json);
            println!("=======================");
            println!();
        }

        // -----------------------------------------------------
        // Log events from Core (informational only)
        // -----------------------------------------------------
        CoreToShellMessage::LogEvent { level, message, .. } => {
            println!();
            println!("=== Log Event from Core ===");
            println!("level:    {:?}", level);
            println!("message:  {}", message);
            println!("===========================");
            println!();
        }

        // -----------------------------------------------------
        // Structured errors from Core
        // -----------------------------------------------------
        CoreToShellMessage::Error {
            message,
            request_id,
            conversation_id,
            ..
        } => {
            println!();
            println!("=== Core Error ===");
            println!("message:         {}", message);
            println!("request_id:      {:?}", request_id);
            println!("conversation_id: {:?}", conversation_id);
            println!("==================");
            println!();
        }

        // -----------------------------------------------------
        // Future-proofing for new CoreToShell variants
        // -----------------------------------------------------
        other => {
            log_debug(&format!(
                "Unhandled CoreToShellMessage variant: {:?}",
                other
            ));
        }
    }
}

// -------------------------------------------------------------
// SHELL ENTRYPOINT
// -------------------------------------------------------------
// The main() function wires together the core subsystems and
// then enters a simple read–eval–print loop (REPL).
//
// Design notes:
//   • One fixed conversation_id for now ("conv-shell-1").
//   • request_id increments per user message for traceability.
//   • All errors from stdin are logged and the loop continues.
// -------------------------------------------------------------
fn main() {
    log_info("TalkOS Shell starting…");

    // ---------------------------------------------------------
    // Core wiring:
    //   • MemoryCache (SQLite-backed durable memory)
//   • InferenceRouter (uses MemoryCache internally)
//   • IpcBus (message dispatch + logging)
// ---------------------------------------------------------
    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");
    let router = InferenceRouter::new(memory);
    let mut bus = IpcBus::new();

    // Simple single-conversation model for v0.4.
    let mut request_counter: u64 = 1;
    let conversation_id = "conv-shell-1".to_string();

    log_info("Interactive shell ready. Type 'exit' or 'quit' to leave.");

    // ---------------------------------------------------------
    // Main REPL loop
    // ---------------------------------------------------------
    loop {
        // Shell prompt
        print!("talkos> ");
        io::stdout().flush().expect("Failed to flush stdout");

        // Read a line from stdin
        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            log_error("Failed to read input from stdin.");
            continue;
        }

        let trimmed = input.trim();

        // Ignore empty lines so the shell does not feel "noisy"
        if trimmed.is_empty() {
            continue;
        }

        // Exit commands (case-insensitive)
        if trimmed.eq_ignore_ascii_case("exit")
            || trimmed.eq_ignore_ascii_case("quit")
        {
            log_info("Exiting TalkOS Shell.");
            break;
        }

        // Build a unique request_id for this message so logs and
        // downstream systems can correlate decisions and memory.
        let request_id = format!("req-{}", request_counter);
        request_counter += 1;

        log_debug(&format!(
            "Preparing user message '{}' (request_id={})",
            trimmed, request_id
        ));

        // -----------------------------------------------------
        // Construct Shell → Core message
        // -----------------------------------------------------
        let msg = ShellToCoreMessage::UserText {
            request_id,
            conversation_id: conversation_id.clone(),
            text: trimmed.to_string(),

            // IPC Protocol v1.0 meta: optional, but keeps room
            // for device, locale, and richer routing hints.
            meta: Some(IpcMeta {
                timestamp_utc: None,
                source: Some("shell".into()),
                input_mode: Some("text".into()),
                device: None,
                locale: None,
            }),

            // Free-form JSON for UI/build metadata.
            extra: serde_json::json!({
                "build": "dev",
                "ui_surface": "shell-cli"
            }),
        };

        let wrapped = IpcMessage::ShellToCore(msg);

        log_info("Sending message to Core…");
        log_debug(&format!("Shell → Core message: {:?}", wrapped));

        // -----------------------------------------------------
        // Run message through the in-process IPC bus
        // -----------------------------------------------------
        let response = bus.process_ipc_message(wrapped, &router);

        log_info("Received Core → Shell response.");

        match response {
            IpcMessage::CoreToShell(core_msg) => handle_core_message(core_msg),
            other => log_error(&format!("Unexpected IPC direction: {:?}", other)),
        }
    }

    log_info("TalkOS Shell shut down cleanly.");
}
