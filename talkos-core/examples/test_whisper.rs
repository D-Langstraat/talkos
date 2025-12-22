// ============================================================================
// File: talkos-core/examples/test_whisper.rs
// Example: Test Whisper Speech-to-Text
// ----------------------------------------------------------------------------
// This example tests the Whisper STT backend by:
// 1. Capturing audio from your microphone
// 2. Feeding it to the Whisper model
// 3. Displaying the transcription results
// 
// Make sure you have the Whisper model downloaded at:
//   whisper-models/ggml-base.en.bin
// ============================================================================

use std::sync::{Arc, Mutex};
use std::time::Duration;

use talkos_core::core::voice_input::cpal_backend::CpalConfig;
use talkos_core::core::voice_input::{CpalAudioBackend, VoiceInputBackend};
use talkos_core::core::stt::{WhisperSTTBackend, SpeechToTextBackend, STTResult};

fn main() {
    println!("╔════════════════════════════════════════╗");
    println!("║    TalkOS Whisper STT Test            ║");
    println!("╚════════════════════════════════════════╝");
    println!();

    // Step 1: Initialize Whisper backend
    println!("Step 1: Initializing Whisper backend...");
    let whisper = Arc::new(WhisperSTTBackend::with_defaults());
    
    match whisper.initialize() {
        Ok(_) => println!("✓ Whisper initialized successfully"),
        Err(e) => {
            eprintln!("❌ Failed to initialize Whisper: {:?}", e);
            eprintln!();
            eprintln!("Make sure you have the model file at:");
            eprintln!("  whisper-models/ggml-base.en.bin");
            return;
        }
    }
    
    println!();

    // Step 2: Initialize microphone
    println!("Step 2: Initializing microphone...");
    let config = CpalConfig {
        sample_rate: 48000,
        channels: 2,        // Blue Snowball is stereo
        frame_size: 1440,
    };
    
    let audio_backend = match CpalAudioBackend::new(config) {
        Ok(b) => {
            println!("✓ Microphone initialized");
            b
        },
        Err(e) => {
            eprintln!("❌ Failed to create audio backend: {:?}", e);
            return;
        }
    };

    println!();

    // Step 3: Set up transcription results collector
    let transcriptions = Arc::new(Mutex::new(Vec::new()));
    let transcriptions_clone = transcriptions.clone();

    // Step 4: Start recording and transcribing
    println!("Step 3: Starting audio capture...");
    println!();
    println!("🎤 SPEAK NOW!");
    println!("   Say something clearly into your microphone.");
    println!("   Recording for 10 seconds...");
    println!();

    let whisper_for_capture = whisper.clone();
    
    let result = audio_backend.start_capture(move |frame| {
        // Feed audio to Whisper
        let transcriptions_ref = transcriptions_clone.clone();
        
        if let Err(e) = whisper_for_capture.feed_audio_frame(frame, move |result| {
            match result {
                STTResult::Partial { text, .. } => {
                    println!("   [Partial] {}", text);
                },
                STTResult::Final { text, .. } => {
                    println!("   [FINAL]   {}", text);
                    let mut trans = transcriptions_ref.lock().unwrap();
                    trans.push(text);
                }
            }
        }) {
            eprintln!("⚠ Error feeding audio to Whisper: {:?}", e);
        }
    });

    if let Err(e) = result {
        eprintln!("❌ Failed to start capture: {:?}", e);
        return;
    }

    // Record for 10 seconds
    std::thread::sleep(Duration::from_secs(10));

    // Stop recording
    println!();
    println!("Stopping recording...");
    if let Err(e) = audio_backend.stop_capture() {
        eprintln!("❌ Failed to stop capture: {:?}", e);
    }

    // Shutdown Whisper
    if let Err(e) = whisper.shutdown() {
        eprintln!("❌ Failed to shutdown Whisper: {:?}", e);
    }

    println!();
    println!("╔════════════════════════════════════════╗");
    println!("║         TRANSCRIPTION RESULTS         ║");
    println!("╚════════════════════════════════════════╝");
    println!();

    let trans = transcriptions.lock().unwrap();
    if trans.is_empty() {
        println!("⚠ No transcriptions detected.");
        println!();
        println!("Troubleshooting:");
        println!("  • Make sure you spoke loudly and clearly");
        println!("  • Check that your microphone is working (run test_microphone)");
        println!("  • Verify the Whisper model is at whisper-models/ggml-base.en.bin");
    } else {
        for (i, text) in trans.iter().enumerate() {
            println!("  [{}] {}", i + 1, text);
        }
    }
    
    println!();
    println!("Test complete!");
}