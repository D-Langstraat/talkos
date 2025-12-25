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
use talkos_core::core::stt::{WhisperSTTBackend, SpeechToTextBackend};
use talkos_core::core::tts::{TtsBackend, PiperTtsBackend, OpenAiTtsBackend, VoiceRouter};
use talkos_core::config::VoiceConfig;
use talkos_core::core::voice_input::CpalAudioBackend;
use talkos_core::core::voice_input::cpal_backend::CpalConfig;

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
// TTS Helper Function
// ============================================================================

/// Speak text using TTS if speech_text is present and TTS is initialized.
fn speak_if_present<T: TtsBackend>(tts: &T, speech_text: &Option<String>) {
    if let Some(text) = speech_text {
        if tts.is_initialized() {
            match tts.speak(text) {
                Ok(()) => { /* TTS completed successfully */ }
                Err(e) => log_error(&format!("TTS failed: {}", e)),
            }
        }
    }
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
    let router = Arc::new(InferenceRouter::new(memory.clone(), Arc::clone(&skills)));

   // ------------------------------------------------------------------------
    // Voice Configuration & TTS Backend
    // ------------------------------------------------------------------------
    log_info("Loading voice/TTS configuration...");

    let voice_config = talkos_core::config::VoiceConfig::from_env();
    voice_config.print_summary();

    // Validate config and show warnings
    let config_warnings = voice_config.validate();
    for warning in &config_warnings {
        log_warn(warning);
    }

    // Initialize Local TTS Backend (Piper - always available)
    log_info("Initializing local TTS backend (Piper)...");
    let piper_exe = r"E:\TalkOSrepo\talkos\models\piper\piper.exe";
    let piper_model = r"E:\TalkOSrepo\talkos\models\piper\en_US-lessac-low.onnx";
    let piper_backend = Arc::new(talkos_core::core::tts::PiperTtsBackend::new(
        piper_exe,
        piper_model,
    )) as Arc<dyn talkos_core::core::tts::TtsBackend>;

    // Initialize Cloud TTS Backend (OpenAI - conditional)
    let cloud_backend: Option<Arc<dyn talkos_core::core::tts::TtsBackend>> =
        if let Some(api_key) = &voice_config.openai_api_key {
            if !voice_config.privacy_never_send_to_cloud {
                log_info("Initializing cloud TTS backend (OpenAI)...");
                Some(Arc::new(talkos_core::core::tts::OpenAiTtsBackend::new(
                    api_key.clone(),
                    voice_config.openai_model.clone(),
                    voice_config.openai_voice.clone(),
                    voice_config.openai_speed,
                )))
            } else {
                log_info("Cloud TTS disabled (privacy setting)");
                None
            }
        } else {
            if voice_config.should_use_cloud() {
                log_warn("Cloud TTS requested but OPENAI_API_KEY not set");
            }
            None
        };

    // Create VoiceRouter (smart backend selector)
    log_info("Creating voice router...");
    let tts = Arc::new(talkos_core::core::tts::VoiceRouter::new(
        voice_config,
        piper_backend,
        cloud_backend,
    ));

    // Initialize the router (initializes both backends)
    match tts.initialize() {
        Ok(()) => log_info("Voice router initialized successfully"),
        Err(e) => {
            log_error(&format!("Voice router initialization failed: {}", e));
            log_warn("TTS may not function correctly");
        }
    }

    // ------------------------------------------------------------------------
    // Voice Pipeline
    // ------------------------------------------------------------------------
    // Initialize real audio backend (Blue Snowball: 48kHz stereo)
let audio_config = CpalConfig {
    sample_rate: 48000,
    channels: 2,
    frame_size: 1440,
};
let audio_backend = CpalAudioBackend::new(audio_config)
    .expect("Failed to initialize microphone");

// Initialize Whisper STT backend
let whisper_backend = WhisperSTTBackend::with_defaults();
whisper_backend.initialize()
    .expect("Failed to initialize Whisper (check whisper-models/ggml-base.en.bin)");

let speech_pipeline = SpeechPipeline::new(
    audio_backend,
    whisper_backend,
);

    // ------------------------------------------------------------------------
    // LLM Client (Ollama-backed)
    // ------------------------------------------------------------------------
    let llm_client = Arc::new(OllamaClient::new("mistral"));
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
                if let Some(speech) = &result.speech_text {
                println!("speech_text:   {}", speech);
                }
                println!("=======================");
                println!();
                // TTS: Speak the result if available
                speak_if_present(&*tts, &result.speech_text);
                continue;
            }

            match cmd.as_str() {
                "/voice on" => {
    if speech_pipeline.is_running() {
        log_warn("Voice pipeline already running.");
    } else {
        log_info("Starting voice pipeline...");
        log_info("Speak your command, then say 'voice off' to execute and stop.");
        let router_clone = Arc::clone(&router);
        let llm_client_clone = Arc::clone(&llm_client);
        let tts_clone = Arc::clone(&tts);  // Clone TTS for the closure

        match speech_pipeline.start(move |transcribed_text| {
            println!("\n[VOICE] Transcribed: {}", transcribed_text);

            // Check for trigger phrase "voice off"
            let text_lower = transcribed_text.to_lowercase();
            if text_lower.contains("voice off") {
                let command_text = text_lower
                    .replace("voice off", "")
                    .trim()
                    .to_string();

                if !command_text.is_empty() {
                    println!("[VOICE] Executing command: {}", command_text);
                    let decision = router_clone.route_text(&command_text);

                    match decision {
                        RouteDecision::SkillCall(skill) => {
                            let result = router_clone.execute_skill(&skill.skill_id, skill.args);
                            println!("[VOICE] Skill: {} -> {}", skill.skill_id, result.message);
                            println!("[VOICE] Result: {}\n", result.data);
                            // TTS: Speak the result in voice mode
                            speak_if_present(&*tts_clone, &result.speech_text);
                        }
                        RouteDecision::InferenceCall(inf) => {
                            println!("[VOICE] Calling LLM...");
                            let request = build_llm_request("voice-req", "voice-conv", &inf.prompt);
                            match llm_client_clone.generate(request) {
                                Ok(response) => {
                                    println!("[VOICE] LLM Response: {}\n", response.text);
                                    // TTS: Speak LLM response in voice mode
                                    if tts_clone.is_initialized() {
                                        match tts_clone.speak(&response.text) {
                                            Ok(()) => { /* TTS completed */ }
                                            Err(e) => eprintln!("TTS error: {}", e),
                                        }
                                    }
                                }
                                Err(e) => {
                                    println!("[VOICE] LLM Error: {:?}\n", e);
                                }
                            }
                        }
                        RouteDecision::Unclear { reason, .. } => {
                            println!("[VOICE] Unclear: {}\n", reason);
                        }
                    }
                }

                println!("[VOICE] Stopping pipeline...\n");
                return false; // STOP listening
            } else {
                println!("[VOICE] Waiting for 'voice off'...\n");
                return true; // KEEP listening
            }
        }) {
            Ok(()) => log_info("Voice pipeline started and completed."),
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
                                // TTS: Speak LLM response
                                if tts.is_initialized() {
                                    match tts.speak(&llm_response.text) {
                                        Ok(()) => { /* TTS completed */ }
                                        Err(e) => log_error(&format!("TTS failed: {}", e)),
                                    }
                                }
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


if let RouteDecision::SkillCall(skill) = decision {
    log_info(&format!("Executing routed skill '{}'...", skill.skill_id));

    let result = router.execute_skill(&skill.skill_id, skill.args.clone());

    println!("=== Skill Execution (routed) ===");
    println!("skill_id:      {}", skill.skill_id);
    println!("success:       {}", result.success);
    println!("message:       {}", result.message);
    println!("data:          {}", result.data);
    if let Some(speech) = &result.speech_text {
    println!("speech_text:   {}", speech);
    }
    println!("================================");
    println!();
    // TTS: Speak the result if available
    speak_if_present(&*tts, &result.speech_text);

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
                 // TTS: Speak LLM fallback response
                if tts.is_initialized() {
                    match tts.speak(&llm_response.text) {
                        Ok(()) => { /* TTS completed */ }
                        Err(e) => log_error(&format!("TTS failed: {}", e)),
                    }
                }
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
