// ============================================================================
// File: talkos-shell/src/main.rs
// Module: TalkOS Shell (Interactive Loop)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Developer-facing shell for TalkOS. Provides a simple text interface to
// exercise Core end-to-end with:
//
//   - Text REPL input
//   - IPC message round-trips
//   - Skill execution via /skill
//   - Voice pipeline dev commands (stubbed backends only)
//
// This shell exists only for early dev and debugging. It is not a final UI.
// ============================================================================

use std::io::{self, Write};
use std::sync::Arc;

use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::speech_pipeline::SpeechPipeline;
use talkos_core::core::stt::StubSTTBackend;
use talkos_core::core::voice_input::StubVoiceInputBackend;

// Builtin skills
use talkos_core::core::skills::registry::SkillRegistry;

use talkos_core::core::skills::builtin::echo::EchoSkill;
use talkos_core::core::skills::builtin::help::HelpSkill;
use talkos_core::core::skills::builtin::open_app::OpenAppSkill;
use talkos_core::core::skills::builtin::sys_info::SysInfoSkill;

use talkos_core::core::skills::builtin::system_time::SystemTimeSkill;
use talkos_core::core::skills::builtin::system_list_dir::ListDirSkill;
use talkos_core::core::skills::builtin::system_calc::CalcSkill;
use talkos_core::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use talkos_core::core::skills::builtin::system_weather::WeatherSkill;

use talkos_core::core::skills::builtin::math_eval::MathEvalSkill;
use talkos_core::core::skills::builtin::time_now::TimeNowSkill;
use talkos_core::core::skills::builtin::uuid::UuidSkill;

use talkos_core::interprocess_communication::bus::IpcBus;
use talkos_core::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, ShellToCoreMessage,
};

// ============================================================================
// Lightweight Logging Utilities (Protocol C)
// ----------------------------------------------------------------------------
// Provides small, readable logs consistent with Core output style.
// ============================================================================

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

// ============================================================================
// Core -> Shell Output Handler
// ----------------------------------------------------------------------------
// Prints routed decisions, memory responses, and error messages.
// ============================================================================

fn handle_core_message(msg: CoreToShellMessage) {
    match msg {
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

        CoreToShellMessage::MemoryResponse {
            request_id,
            conversation_id,
            value,
            events_json,
            ..
        } => {
            println!();
            println!("=== Memory Response ===");
            println!("request_id:      {}", request_id);
            println!("conversation_id: {}", conversation_id);
            println!("value:           {:?}", value);
            println!("events_json:     {:?}", events_json);
            println!("=======================");
            println!();
        }

        CoreToShellMessage::LogEvent { level, message, .. } => {
            println!();
            println!("=== Log Event from Core ===");
            println!("level:    {:?}", level);
            println!("message:  {}", message);
            println!("===========================");
            println!();
        }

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

        other => {
            log_debug(&format!("Unhandled CoreToShellMessage: {:?}", other));
        }
    }
}

// ============================================================================
// Voice Path Output Handler
// ----------------------------------------------------------------------------
// Similar to text routing, but invoked only through SpeechPipeline.
// ============================================================================

fn handle_voice_route_decision(decision: RouteDecision) {
    println!();
    println!("=== Voice Route Result ===");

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

    println!("==========================");
    println!();
}

// ============================================================================
// Shell Entrypoint
// ----------------------------------------------------------------------------
// Wires together:
//   - MemoryCache
//   - SkillRegistry (with ALL builtins)
//   - InferenceRouter instances
//   - SpeechPipeline (stub)
//   - IpcBus
//
// Then enters a REPL.
// ============================================================================

fn main() {
    log_info("TalkOS Shell starting...");

    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");

    // ------------------------------------------------------------------------
    // Register ALL built-in skills
    // ------------------------------------------------------------------------
    let mut skills = SkillRegistry::new();

    skills.register("system.echo", Arc::new(EchoSkill));
    skills.register("system.help", Arc::new(HelpSkill));
    skills.register("system.open_app", Arc::new(OpenAppSkill));
    skills.register("system.sys_info", Arc::new(SysInfoSkill));

    skills.register("system.time", Arc::new(SystemTimeSkill));
    skills.register("system.list_dir", Arc::new(ListDirSkill));
    skills.register("system.calc", Arc::new(CalcSkill));
    skills.register("system.memory_dump", Arc::new(MemoryDumpSkill { memory: memory.clone() }));
    skills.register("system.weather", Arc::new(WeatherSkill));

    skills.register("system.math_eval", Arc::new(MathEvalSkill));
    skills.register("system.time_now", Arc::new(TimeNowSkill));
    skills.register("system.uuid", Arc::new(UuidSkill));

    let skills = Arc::new(skills);

    // ------------------------------------------------------------------------
    // Routers
    // ------------------------------------------------------------------------
    let router = InferenceRouter::new(memory.clone(), Arc::clone(&skills));
    let voice_router = InferenceRouter::new(memory, Arc::clone(&skills));

    // ------------------------------------------------------------------------
    // Voice Pipeline (stub)
    // ------------------------------------------------------------------------
    let speech_pipeline = SpeechPipeline::new(
        StubVoiceInputBackend::new(),
        StubSTTBackend::new(),
        voice_router,
    );

    // ------------------------------------------------------------------------
    // IPC Bus
    // ------------------------------------------------------------------------
    let mut bus = IpcBus::new();

    let mut request_counter: u64 = 1;
    let conversation_id = "conv-shell-1".to_string();

    log_info("Interactive shell ready. Try:");
    log_info("  /skill list");
    log_info("  /skill system.echo hello world");
    log_info("  /voice on");

    // ------------------------------------------------------------------------
    // REPL
    // ------------------------------------------------------------------------
    loop {
        print!("talkos> ");
        io::stdout().flush().expect("stdout flush failed");

        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            log_error("Failed to read stdin.");
            continue;
        }

        let trimmed = input.trim();

        if trimmed.is_empty() {
            continue;
        }

        if trimmed.eq_ignore_ascii_case("exit")
            || trimmed.eq_ignore_ascii_case("quit")
        {
            log_info("Exiting TalkOS Shell.");
            break;
        }

        // ====================================================================
        // Shell Commands
        // ====================================================================
        if trimmed.starts_with('/') {
            let cmd = trimmed.to_lowercase();

            // /skill list
            if trimmed == "/skill list" {
                println!();
                println!("=== Registered Skills ===");
                for id in skills.list_all() {
                    println!("{}", id);
                }
                println!("=========================");
                println!();
                continue;
            }

            // /skill <id> <args?>
            if trimmed.starts_with("/skill ") {
                let rest = trimmed.trim_start_matches("/skill").trim();

                if rest.is_empty() {
                    log_warn("Usage: /skill <skill_id> [args]");
                    continue;
                }

                let mut parts = rest.splitn(2, ' ');
                let skill_id = parts.next().unwrap().to_string();
                let arg_text = parts.next().unwrap_or("").to_string();

                let args = serde_json::json!({ "raw": arg_text });

                let result = router.execute_skill(&skill_id, args);

                println!();
                println!("=== Skill Execution ===");
                println!("skill_id:      {}", skill_id);
                println!("success:       {}", result.success);
                println!("message:       {}", result.message);
                println!("data:          {}", result.data);
                println!("=======================");
                println!();
                continue;
            }

            // ----------------------------------------------------------------
            // Voice Pipeline Commands
            // ----------------------------------------------------------------
            match cmd.as_str() {
                "/voice on" => {
                    if speech_pipeline.is_running() {
                        log_warn("Voice pipeline already running.");
                    } else {
                        log_info("Starting voice pipeline...");
                        match speech_pipeline.start(|d| handle_voice_route_decision(d)) {
                            Ok(()) => log_info("Voice pipeline started."),
                            Err(e) => log_error(&format!("Voice start error: {:?}", e)),
                        }
                    }
                }

                "/voice off" => {
                    if !speech_pipeline.is_running() {
                        log_warn("Voice pipeline not running.");
                    } else {
                        log_info("Stopping voice pipeline...");
                        match speech_pipeline.stop() {
                            Ok(()) => log_info("Voice pipeline stopped."),
                            Err(e) => log_error(&format!("Voice stop error: {:?}", e)),
                        }
                    }
                }

                "/voice status" => {
                    if speech_pipeline.is_running() {
                        log_info("Voice pipeline status: RUNNING");
                    } else {
                        log_info("Voice pipeline status: STOPPED");
                    }
                }

                _ => log_warn("Unknown command. Try '/skill list' or '/voice on'."),
            }

            continue;
        }

        // ====================================================================
        // Normal user text -> Core routing
        // ====================================================================
        let request_id = format!("req-{}", request_counter);
        request_counter += 1;

        log_debug(&format!(
            "Preparing user text '{}' (request_id={})",
            trimmed, request_id
        ));

        let msg = ShellToCoreMessage::UserText {
            request_id,
            conversation_id: conversation_id.clone(),
            text: trimmed.to_string(),
            meta: Some(IpcMeta {
                timestamp_utc: None,
                source: Some("shell".into()),
                input_mode: Some("text".into()),
                device: None,
                locale: None,
            }),
            extra: serde_json::json!({
                "build": "dev",
                "ui_surface": "shell-cli",
            }),
        };

        let wrapped = IpcMessage::ShellToCore(msg);

        log_info("Sending message to Core...");
        log_debug(&format!("Shell -> Core: {:?}", wrapped));

        let response = bus.process_ipc_message(wrapped, &router);

        log_info("Received Core -> Shell response.");

        match response {
            IpcMessage::CoreToShell(core_msg) => handle_core_message(core_msg),
            other => log_error(&format!("Unexpected IPC direction: {:?}", other)),
        }
    }

    log_info("TalkOS Shell shut down cleanly.");
}

// ============================================================================
// END OF FILE
// ============================================================================
