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
//
// LLM INTEGRATION NOTE
// --------------------
// When the router falls back to an InferenceCall, this shell now:
//
//   - Builds a concrete LlmRequest
//   - Shows a debug preview of that request
//   - Sends it to the Ollama-backed LLM client (talkos-llm-ollama crate)
//   - Prints the returned text and basic timing metrics
//
// Flow:
//   InferenceRouter -> InferenceCall -> LlmRequest -> OllamaClient -> LlmResponse
//
// This keeps the LLM wiring explicit and localized to the shell binary.
// ============================================================================

use std::io::{self, Write};
use std::sync::Arc;

use talkos_core::core::ai_router::{LlmClient, LlmRequest};
use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::speech_pipeline::SpeechPipeline;
use talkos_core::core::stt::StubSTTBackend;
use talkos_core::core::voice_input::StubVoiceInputBackend;

// Builtin skills
use talkos_core::core::skills::registry::SkillRegistry;

use talkos_core::core::skills::builtin::echo::EchoSkill;
use talkos_core::core::skills::builtin::open_app::OpenAppSkill;
use talkos_core::core::skills::builtin::sys_info::SysInfoSkill;

use talkos_core::core::skills::builtin::system_time::SystemTimeSkill;
use talkos_core::core::skills::builtin::system_list_dir::ListDirSkill;
use talkos_core::core::skills::builtin::system_calc::CalcSkill;
use talkos_core::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use talkos_core::core::skills::builtin::system_weather::WeatherSkill;

use talkos_core::core::skills::builtin::uuid::UuidSkill;
use talkos_core::core::skills::builtin::help::HelpSkill;

use talkos_core::interprocess_communication::bus::IpcBus;
use talkos_core::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, ShellToCoreMessage,
};

use talkos_llm_ollama::OllamaClient;

// ============================================================================
// Lightweight Logging Utilities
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
// Used for non-routing messages (memory responses, logs, errors).
// RouteResult with skills is handled inline in main so we can execute skills.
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
// LLM Request Helpers
// ----------------------------------------------------------------------------
// build_llm_request: construct the LlmRequest object from routing metadata.
// preview_llm_request: pretty-print the request for debugging.
// ============================================================================

fn build_llm_request(request_id: &str, conversation_id: &str, prompt: &str) -> LlmRequest {
    LlmRequest {
        request_id: request_id.to_string(),
        conversation_id: conversation_id.to_string(),
        model: None,
        prompt: prompt.to_string(),
        max_tokens: None,
        temperature: None,
        top_p: None,
        stop_sequences: Vec::new(),
        stream: false,
    }
}

fn preview_llm_request(req: &LlmRequest) {
    println!("--- LLM Request Preview ---");
    println!("{:#?}", req);
    println!("---------------------------");
}

// ============================================================================
// Shell Entrypoint
// ============================================================================

fn main() {
    log_info("TalkOS Shell starting...");

    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");

    // ------------------------------------------------------------------------
    // Register ALL built-in skills (MUST match Core IDs exactly)
    // ------------------------------------------------------------------------
    let mut skills = SkillRegistry::new();

    skills.register("echo", Arc::new(EchoSkill));
    skills.register("open_app", Arc::new(OpenAppSkill));
    skills.register("sys_info", Arc::new(SysInfoSkill));

    skills.register("system_time", Arc::new(SystemTimeSkill));
    skills.register("list_dir", Arc::new(ListDirSkill));
    skills.register("calc", Arc::new(CalcSkill));
    skills.register(
        "memory_dump",
        Arc::new(MemoryDumpSkill {
            memory: memory.clone(),
        }),
    );
    skills.register("weather", Arc::new(WeatherSkill));

    skills.register("uuid", Arc::new(UuidSkill));
    skills.register("help", Arc::new(HelpSkill));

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
    // LLM Client (Ollama-backed)
    // ------------------------------------------------------------------------
    let llm_client = OllamaClient::new("mistral");
    log_info("Initialized Ollama LLM client with model 'mistral'.");

    // ------------------------------------------------------------------------
    // IPC Bus
    // ------------------------------------------------------------------------
    let mut bus = IpcBus::new();

    let mut request_counter: u64 = 1;
    let conversation_id = "conv-shell-1".to_string();

    log_info("Interactive shell ready. Try:");
    log_info("  /skill list");
    log_info("  /skill echo hello world");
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

        if trimmed.eq_ignore_ascii_case("exit") || trimmed.eq_ignore_ascii_case("quit") {
            log_info("Exiting TalkOS Shell.");
            break;
        }

        // ====================================================================
        // Shell Commands
        // ====================================================================
        if trimmed.starts_with('/') {
            let cmd = trimmed.to_lowercase();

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
            request_id: request_id.clone(),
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
            IpcMessage::CoreToShell(CoreToShellMessage::RouteResult {
                request_id,
                conversation_id,
                decision,
                meta: _meta,
            }) => {
                // First, show the routing decision (same style as handle_core_message)
                println!();
                println!("=== Route Result ===");
                println!("request_id:      {}", request_id);
                println!("conversation_id: {}", conversation_id);

                match &decision {
                    RouteDecision::SkillCall(skill) => {
                        println!("decision:        SkillCall");
                        println!("  skill_id:      {}", skill.skill_id);
                        println!("  args:          {}", skill.args);
                    }
                    RouteDecision::InferenceCall(inf) => {
                        println!("decision:        InferenceCall");
                        println!("  mode:          {:?}", inf.mode);
                        println!("  prompt:        {}", inf.prompt);

                        // Build the LlmRequest, preview it, then call Ollama.
                        let llm_request =
                            build_llm_request(&request_id, &conversation_id, &inf.prompt);

                        preview_llm_request(&llm_request);

                        log_info("Calling Ollama LLM via talkos-llm-ollama...");

                        match llm_client.generate(llm_request) {
                            Ok(llm_response) => {
                                println!("--- LLM Response (Ollama) ---");
                                println!("model_used:      {}", llm_response.model_used);
                                println!("text:            {}", llm_response.text);
                                if let Some(d) = llm_response.total_duration_ms {
                                    println!("total_duration:  {} ms", d);
                                }
                                if let Some(d) = llm_response.load_duration_ms {
                                    println!("load_duration:   {} ms", d);
                                }
                                if let Some(d) = llm_response.eval_duration_ms {
                                    println!("eval_duration:   {} ms", d);
                                }
                                if let Some(count) = llm_response.eval_count {
                                    println!("eval_count:      {}", count);
                                }
                                println!("-----------------------------");
                                println!();
                            }
                            Err(err) => {
                                println!("--- LLM Error (Ollama) ---");
                                println!("error:           {:?}", err);
                                println!("--------------------------");
                                println!();
                            }
                        }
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

                // ============================================================================
// Skill Execution with LLM Fallback Logic
// ============================================================================
// This code replaces the skill execution section in talkos-shell/src/main.rs
// (around line 348-357 in the RouteResult handler)
// ============================================================================

if let RouteDecision::SkillCall(skill) = decision {
    log_info(&format!("Executing routed skill '{}'...", skill.skill_id));

    let result = router.execute_skill(&skill.skill_id, skill.args.clone());

    println!("=== Skill Execution (routed) ===");
    println!("skill_id:      {}", skill.skill_id);
    println!("success:       {}", result.success);
    println!("message:       {}", result.message);
    println!("data:          {}", result.data);
    println!("================================");
    println!();
    
    // ========================================================================
    // LLM Fallback Logic
    // ========================================================================
    // If the skill failed to execute successfully, fall back to LLM.
    // This handles cases where the router was confident it should be a skill
    // (e.g., "what's the square root of 2 plus 2" looks like math)
    // but the skill couldn't actually parse or handle it.
    //
    // The LLM gets the ORIGINAL user text, not the skill's error message.
    // ========================================================================
    if !result.success {
        log_warn(&format!(
            "Skill '{}' failed to execute. Attempting LLM fallback...",
            skill.skill_id
        ));

        // Build LLM request with the original user input
        // Note: `trimmed` is the original user text from earlier in the loop
        let llm_request = build_llm_request(&request_id, &conversation_id, trimmed);

        preview_llm_request(&llm_request);

        log_info("Calling Ollama LLM for fallback resolution...");

        match llm_client.generate(llm_request) {
            Ok(llm_response) => {
                println!("--- LLM Fallback Response ---");
                println!("model_used:      {}", llm_response.model_used);
                println!("text:            {}", llm_response.text);
                if let Some(d) = llm_response.total_duration_ms {
                    println!("total_duration:  {} ms", d);
                }
                println!("-----------------------------");
                println!();
                log_info("LLM fallback succeeded.");
            }
            Err(err) => {
                println!("--- LLM Fallback Failed ---");
                println!("error:           {:?}", err);
                println!("---------------------------");
                println!();
                log_error("Both skill execution and LLM fallback failed.");
            }
        }
    }
}
    }   
            IpcMessage::CoreToShell(core_msg) => {
                // Fallback for memory responses, log events, errors, etc.
                handle_core_message(core_msg);
            }

            other => log_error(&format!("Unexpected IPC direction: {:?}", other)),
        }
    }

    log_info("TalkOS Shell shut down cleanly.");
}

// END OF FILE
