// ============================================================================
// File: talkos-core/src/core/speech_pipeline.rs
// Module: Speech Pipeline (Voice Input to Text)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Connects the microphone with speech recognition: it takes sound from a
// voice input backend, gives it to a speech-to-text (STT) backend, and hands
// the text to a callback.
//
//   1. Start the STT backend.
//   2. Start the microphone and pass on every AudioFrame.
//   3. Call the callback with each finished text.
//   4. The callback returns true to go on, or false to be sent no more.
//
//   - How it fits in: the older shell uses it for its voice command. The
//     microphone is in core/voice_input, speech recognition in core/stt.
//   - Why it is generic: it only knows the two traits. A local engine or
//     one in the cloud can be used without a change here.
//   - Limits: only finished texts reach the callback. Partial ones are
//     dropped.
// ============================================================================

use super::stt::{STTError, STTResult, SpeechToTextBackend};
use super::voice_input::{AudioFrame, VoiceInputBackend, VoiceInputError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::SystemTime;

/// What can go wrong in the pipeline: an error of the microphone, an error of
/// the STT engine, or a start or stop at the wrong moment.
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

// ============================================================================
// Public API
// ============================================================================

/// Binds one microphone backend and one STT backend together.
///
/// `BIn` and `BStt` are the types of the two backends. Both sit in an Arc (a
/// shared pointer), because the closure that receives the sound needs an STT
/// backend of its own that lives as long as the capture does. That is what
/// 'static in the bounds stands for.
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
    /// Returns a pipeline with the two given backends. It is not started yet.
    ///
    /// The stub backends work here too, for example in a test without a
    /// microphone.
    #[allow(dead_code)]
    pub fn new(voice_backend: BIn, stt_backend: BStt) -> Self {
        Self {
            voice_backend: Arc::new(voice_backend),
            stt_backend: Arc::new(stt_backend),
            is_running: AtomicBool::new(false),
        }
    }

    /// Starts the STT backend and then the microphone.
    ///
    /// `on_text` is called with every finished text, on the thread of the
    /// microphone backend. It returns true to keep listening. After a false the
    /// frames that still come are ignored.
    ///
    /// Returns AlreadyRunning when the pipeline was started before, or the error
    /// of the backend that did not start.
    #[allow(dead_code)]
    pub fn start<F>(&self, on_text: F) -> Result<(), SpeechPipelineError>
    where
        F: Fn(String) -> bool + Send + Sync + 'static,
    {
        // swap writes the new value and returns the old one in one step, so of two
        // threads that start at the same time only one gets through.
        if self.is_running.swap(true, Ordering::SeqCst) {
            return Err(SpeechPipelineError::AlreadyRunning);
        }

        // Initialize the STT backend first so it is ready to receive frames.
        self.stt_backend
            .initialize()
            .map_err(SpeechPipelineError::Stt)
            // One that didn't start isn't running, so it can be tried again.
            .inspect_err(|_| self.is_running.store(false, Ordering::SeqCst))?;

        let stt_backend = Arc::clone(&self.stt_backend);
        let on_text_arc: Arc<dyn Fn(String) -> bool + Send + Sync> = Arc::new(on_text);

        // The callback clears this flag when it wants no more text.
        let should_continue = Arc::new(AtomicBool::new(true));
        let should_continue_clone = Arc::clone(&should_continue);

        // Not used yet. Kept for measuring delays.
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
                    // Only finished text goes on. Partial text is dropped here.
                    if let STTResult::Final { text, .. } = result {
                        // Call callback and check if we should continue
                        let continue_listening = on_text_cb(text);
                        if !continue_listening {
                            should_continue_inner.store(false, Ordering::SeqCst);
                        }
                    }
                });
            })
            .map_err(SpeechPipelineError::Voice)
            .inspect_err(|_| self.is_running.store(false, Ordering::SeqCst))?;

        // This looks at the flag once, after 100 ms. If the callback already said
        // false by then, everything is shut down here. Later it is up to the
        // caller to call stop.
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !should_continue.load(Ordering::SeqCst) {
            let _ = self.stop();
        }

        Ok(())
    }

    /// Stops the microphone and then the STT backend.
    ///
    /// Returns NotRunning when the pipeline was not started, or the error of the
    /// backend that did not stop.
    #[allow(dead_code)]
    pub fn stop(&self) -> Result<(), SpeechPipelineError> {
        if !self.is_running.swap(false, Ordering::SeqCst) {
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

    /// Returns true from start until stop, also while the frames are ignored.
    #[allow(dead_code)]
    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::SeqCst)
    }
}

// END OF FILE
