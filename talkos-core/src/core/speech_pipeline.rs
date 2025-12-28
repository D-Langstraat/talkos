// ============================================================================
// File: talkos-core/src/core/speech_pipeline.rs
// Module: Speech Pipeline (Voice Input -> STT -> Text)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module coordinates the flow of data from the microphone (voice input
// backend) into the speech-to-text (STT) backend.
//
// High-level flow:
//
//   1. Start capturing audio from the default input device.
//   2. Stream AudioFrame values into an STT engine.
//   3. Emit transcribed text via callback for routing and execution.
//   4. Callback returns bool: true to continue, false to stop.
//
// The implementation is backend-agnostic. It does not know whether the STT
// engine is local (e.g., Whisper.cpp) or remote (cloud APIs). It simply
// connects the voice input + STT layers and exposes a clean, minimal control
// interface for starting, stopping, and checking status.
// ============================================================================

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use std::time::SystemTime;

use super::stt::{SpeechToTextBackend, STTError, STTResult};
use super::voice_input::{AudioFrame, VoiceInputBackend, VoiceInputError};

// ----------------------------------------------------------------------------
// SpeechPipelineError
// ----------------------------------------------------------------------------
//
// Unified error type for the speech pipeline. This wraps errors coming from
// the voice input and STT backends, plus simple lifecycle issues like
// attempting to start an already-running pipeline.
//
#[derive(Debug)]
pub enum SpeechPipelineError {
    /// Underlying microphone / voice input failure.
    Voice(VoiceInputError),

    /// Underlying STT engine failure.
    Stt(STTError),

    /// Attempted to start the pipeline when it is already running.
    AlreadyRunning,

    /// Attempted to stop or interact with a pipeline that is not running.
    NotRunning,
}

// ----------------------------------------------------------------------------
// SpeechPipeline
// ----------------------------------------------------------------------------
//
// The SpeechPipeline type binds together:
//   - A voice input backend (microphone, audio driver)
//   - An STT backend (local/remote transcription engine)
//   - A callback that receives transcribed text strings
//
// It is generic over the concrete backend types so different implementations
// can be swapped in without changing the core logic.
//
// NOTE:
//  - The backends are stored inside Arc so they can be safely
//    captured in the 'static closures required for streaming callbacks.
//  - The pipeline itself is lightweight and can be shared across tasks.
//
#[allow(dead_code)]
pub struct SpeechPipeline<BIn, BStt>
where
    BIn: VoiceInputBackend + 'static,
    BStt: SpeechToTextBackend + 'static,
{
    voice_backend: Arc<BIn>,
    stt_backend: Arc<BStt>,
    is_running: AtomicBool,
}

impl<BIn, BStt> SpeechPipeline<BIn, BStt>
where
    BIn: VoiceInputBackend + 'static,
    BStt: SpeechToTextBackend + 'static,
{
    /// Create a new speech pipeline from the provided backends.
    ///
    /// Typical usage:
    ///   - Wrap real backends (e.g., CPAL + Whisper)
    ///   - Or use the stub backends during early development
    #[allow(dead_code)]
    pub fn new(voice_backend: BIn, stt_backend: BStt) -> Self {
        Self {
            voice_backend: Arc::new(voice_backend),
            stt_backend: Arc::new(stt_backend),
            is_running: AtomicBool::new(false),
        }
    }

    /// Start the speech pipeline.
    ///
    /// This will:
    ///   1. Initialize the STT backend.
    ///   2. Start capturing audio from the voice backend.
    ///   3. For each AudioFrame, feed it into the STT engine.
    ///   4. Emit transcribed text strings via the callback.
    ///
    /// The on_text callback receives:
    ///   - Finalized text strings from STTResult::Final
    ///   - Should return `true` to keep listening, `false` to stop the pipeline
    ///   - Partial results are currently ignored but can later be used
    ///     for live UI captioning or pre-emptive hints.
    #[allow(dead_code)]
    pub fn start<F>(&self, on_text: F) -> Result<(), SpeechPipelineError>
    where
        F: Fn(String) -> bool + Send + Sync + 'static,
    {
        // Ensure we only start once.
        if self
            .is_running
            .swap(true, Ordering::SeqCst)
        {
            return Err(SpeechPipelineError::AlreadyRunning);
        }

        // Initialize the STT backend first so it is ready to receive frames.
        self.stt_backend
            .initialize()
            .map_err(SpeechPipelineError::Stt)?;

        let stt_backend = Arc::clone(&self.stt_backend);
        let on_text_arc: Arc<dyn Fn(String) -> bool + Send + Sync> = Arc::new(on_text);
        
        // Create a flag that the callback can set to request stopping
        let should_continue = Arc::new(AtomicBool::new(true));
        let should_continue_clone = Arc::clone(&should_continue);

        // Prepare a timestamp for debugging or correlation if needed later.
        let _pipeline_start_time: SystemTime = SystemTime::now();

        // Start capturing audio from the voice backend.
        let voice_backend = Arc::clone(&self.voice_backend);

        voice_backend
            .start_capture(move |frame: AudioFrame| {
                // Check if we should stop
                if !should_continue_clone.load(Ordering::SeqCst) {
                    return; // Stop processing new frames
                }
                
                let stt_backend = Arc::clone(&stt_backend);
                let on_text_cb = Arc::clone(&on_text_arc);
                let should_continue_inner = Arc::clone(&should_continue_clone);

                // Feed each frame into the STT engine.
                let _ = stt_backend.feed_audio_frame(frame, move |result: STTResult| {
                    // Only finalized STT results are returned as text
                    if let STTResult::Final { text, .. } = result {
                        // Call callback and check if we should continue
                        let continue_listening = on_text_cb(text);
                        if !continue_listening {
                            should_continue_inner.store(false, Ordering::SeqCst);
                        }
                    }
                });
            })
            .map_err(SpeechPipelineError::Voice)?;

        // Wait a moment to allow the stop signal to propagate, then actually stop
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !should_continue.load(Ordering::SeqCst) {
            let _ = self.stop();
        }

        Ok(())
    }

    /// Stop the speech pipeline.
    ///
    /// This will:
    ///   - Stop audio capture from the voice backend.
    ///   - Shut down the STT backend.
    #[allow(dead_code)]
    pub fn stop(&self) -> Result<(), SpeechPipelineError> {
        if !self
            .is_running
            .swap(false, Ordering::SeqCst)
        {
            return Err(SpeechPipelineError::NotRunning);
        }

        self.voice_backend
            .stop_capture()
            .map_err(SpeechPipelineError::Voice)?;

        self.stt_backend
            .shutdown()
            .map_err(SpeechPipelineError::Stt)?;

        Ok(())
    }

    /// Returns true if the pipeline is currently running.
    #[allow(dead_code)]
    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::SeqCst)
    }
}

// ============================================================================
// END OF FILE
// ============================================================================