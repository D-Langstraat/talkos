// ============================================================================
// File: talkos-shell/src/speech_controller.rs
// Module: SpeechController (Non-blocking TTS Worker)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides non-blocking TTS by running blocking VoiceRouter::speak calls
// in a dedicated worker thread. The main loop can continue while audio plays.
//
// Architecture:
//   Main thread -> SpeechController::speak() -> Channel -> Worker thread -> VoiceRouter::speak()
//
// Usage:
//   let speech = Arc::new(SpeechController::new(Arc::clone(&tts)));
//   speech.speak("Hello".to_string());  // Non-blocking, returns immediately
//   speech.stop();  // Clears queued speech
// ============================================================================

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::thread;
use talkos_core::core::tts::{TtsBackend, TtsError, VoiceRouter};

// ----------------------------------------------------------------------------
// SpeechCommand: Messages sent to the worker thread
// ----------------------------------------------------------------------------
#[derive(Debug)]
enum SpeechCommand {
    Speak { job_id: u64, text: String },
    Stop,
}

// ----------------------------------------------------------------------------
// SpeechController: Non-blocking TTS controller
// ----------------------------------------------------------------------------
/// Controller that manages TTS in a background worker thread.
///
/// All speak() calls are non-blocking - they enqueue text to a worker thread
/// that performs the actual blocking TTS synthesis.
pub struct SpeechController {
    tx: Sender<SpeechCommand>,
    job_id: AtomicU64,
    stop_after_current: Arc<AtomicBool>,
}

impl SpeechController {
    /// Create a new SpeechController with a worker thread.
    ///
    /// Args:
    ///   tts - Arc-wrapped VoiceRouter that will be used by the worker thread
    ///
    /// The worker thread is spawned immediately and will process commands
    /// until the channel is closed (when SpeechController is dropped).
    pub fn new(tts: Arc<VoiceRouter>) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop_after_current = Arc::new(AtomicBool::new(false));

        // Clone the flag for the worker thread
        let stop_flag_clone = Arc::clone(&stop_after_current);

        // Spawn worker thread
        thread::spawn(move || {
            Self::worker_loop(rx, tts, stop_flag_clone);
        });

        Self {
            tx,
            job_id: AtomicU64::new(0),
            stop_after_current,
        }
    }

    /// Worker thread loop that processes speech commands.
    ///
    /// This runs in a separate thread and performs blocking TTS calls.
    /// When stop_after_current is set, it drops queued speech after the
    /// current in-flight speech completes.
    fn worker_loop(
        rx: Receiver<SpeechCommand>,
        tts: Arc<VoiceRouter>,
        stop_after_current: Arc<AtomicBool>,
    ) {
        loop {
            match rx.recv() {
                Ok(SpeechCommand::Speak { job_id, text }) => {
                    // Check if stop flag is set - if so, drop this speech
                    if stop_after_current.load(Ordering::SeqCst) {
                        // Drop this speech, continue loop
                        continue;
                    }

                    // Perform blocking TTS call in worker thread
                    match TtsBackend::speak(&*tts, &text) {
                        Ok(()) => {
                            // TTS completed successfully
                        }
                        Err(e) => {
                            // Log error but don't panic
                            eprintln!("TTS error (job {}): {}", job_id, e);
                        }
                    }

                    // After in-flight speech completes, check stop flag
                    if stop_after_current.load(Ordering::SeqCst) {
                        // Drain all pending commands (drop queued Speaks, ignore Stops)
                        loop {
                            match rx.try_recv() {
                                Ok(SpeechCommand::Speak { .. }) => {
                                    // Drop queued speak commands
                                }
                                Ok(SpeechCommand::Stop) => {
                                    // Ignore Stop commands
                                }
                                Err(_) => {
                                    // No more commands available
                                    break;
                                }
                            }
                        }
                        // Reset the flag after draining
                        stop_after_current.store(false, Ordering::SeqCst);
                    }
                }
                Ok(SpeechCommand::Stop) => {
                    // Drain queued commands (best-effort)
                    while let Ok(SpeechCommand::Speak { .. }) = rx.try_recv() {
                        // Discard queued speak commands
                    }
                    // If flag is set and we're not currently speaking (we received Stop while waiting),
                    // the flag will be cleared after the next speech finishes, or we can clear it now
                    // if there's no speech in progress. However, per requirements, we leave it true
                    // until after current speech finishes. The flag will be cleared in the Speak handler
                    // after speech completes, or if we receive another Speak with flag set, it will be
                    // dropped and we'll continue waiting.
                    // Continue loop to process more commands
                }
                Err(_) => {
                    // Channel closed, worker thread should exit
                    break;
                }
            }
        }
    }

    /// Enqueue text for TTS synthesis (non-blocking).
    ///
    /// This method increments the job ID and sends a Speak command to the
    /// worker thread. It returns immediately without waiting for audio to play.
    ///
    /// Args:
    ///   text - The text to speak
    ///
    /// Returns:
    ///   () - Always returns immediately (never blocks)
    pub fn speak(&self, text: String) {
        let job_id = self.job_id.fetch_add(1, Ordering::Relaxed);

        if let Err(e) = self.tx.send(SpeechCommand::Speak { job_id, text }) {
            // Channel closed (worker thread exited)
            eprintln!("SpeechController: failed to send speak command: {}", e);
        }
    }

    /// Stop after current speech and clear queued speech.
    ///
    /// Sets a flag that prevents any queued speech from playing after the
    /// current in-flight speech completes. This does NOT stop in-flight
    /// playback (that requires backend-level cancellation).
    pub fn stop(&self) {
        // Set the stop flag
        self.stop_after_current.store(true, Ordering::SeqCst);

        // Send Stop command to help drain the queue once we reach a safe point
        if let Err(e) = self.tx.send(SpeechCommand::Stop) {
            // Channel closed (worker thread exited)
            eprintln!("SpeechController: failed to send stop command: {}", e);
        }
    }
}
