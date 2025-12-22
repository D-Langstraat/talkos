// ============================================================================
// File: talkos-core/examples/test_microphone.rs
// Example: Test Microphone Capture
// ----------------------------------------------------------------------------
// This example tests that your microphone is working and capturing audio.
// It will record for 5 seconds and show you the audio levels.
// ============================================================================

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use talkos_core::core::voice_input::cpal_backend::CpalConfig;
use talkos_core::core::voice_input::{CpalAudioBackend, VoiceInputBackend};

fn main() {
    println!("╔════════════════════════════════════════╗");
    println!("║    TalkOS Microphone Test             ║");
    println!("╚════════════════════════════════════════╝");
    println!();

    // Create audio backend
    println!("Initializing audio backend...");
    let config = CpalConfig {
        sample_rate: 48000,
        channels: 2,        // Blue Snowball is stereo
        frame_size: 1440,
    };
    
    let backend = match CpalAudioBackend::new(config) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("❌ Failed to create audio backend: {:?}", e);
            return;
        }
    };

    println!("✓ Audio backend initialized");
    println!();
    println!("Starting microphone capture...");
    println!("Speak into your microphone!");
    println!();

    let frame_count = Arc::new(AtomicUsize::new(0));

    // Start capturing
    let result = backend.start_capture(move |frame| {
        let count = frame_count.fetch_add(1, Ordering::SeqCst);

        // Calculate average volume
        let avg_volume: f32 = frame.samples.iter().map(|s| s.abs()).sum::<f32>() 
            / frame.samples.len() as f32;

        // Create a simple volume bar
        let bar_length = (avg_volume * 50.0) as usize;
        let bar = "█".repeat(bar_length.min(50));

        println!("Frame {:4} | Volume: {:6.4} | {}", 
            count, avg_volume, bar);
    });

    if let Err(e) = result {
        eprintln!("❌ Failed to start capture: {:?}", e);
        return;
    }

    println!("✓ Recording... (will run for 5 seconds)");
    println!();

    // Record for 5 seconds
    std::thread::sleep(std::time::Duration::from_secs(5));

    // Stop
    println!();
    println!("Stopping...");
    if let Err(e) = backend.stop_capture() {
        eprintln!("❌ Failed to stop: {:?}", e);
    }

    println!();
    println!("✓ Test complete!");
    println!();
    println!("If you saw volume bars move when you spoke,");
    println!("your microphone is working correctly!");
}