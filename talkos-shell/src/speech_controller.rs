// ============================================================================
// File: talkos-shell/src/speech_controller.rs
// Module: Speech Controller (speaking in the background)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Speaks without making the rest of the shell wait.
//
// `VoiceRouter::speak` only comes back when the sound is over. So one thread
// of its own calls it, and the main loop of talkos-shell goes on meanwhile.
//
//   - The way of a text: `speak` puts it into a channel, the worker thread
//     takes it out and hands it to the VoiceRouter.
//   - One at a time: texts are spoken in the order they were given.
//   - Limit: `stop` can not cut off what is being spoken right now. That would
//     need help from the program that makes the sound.
// ============================================================================

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::thread;
use talkos_core::core::tts::{TtsBackend, VoiceRouter};

/// What is sent to the worker thread. `job_id` only serves to name a text in
/// an error.
#[derive(Debug)]
enum SpeechCommand {
    Speak { job_id: u64, text: String },
    Stop,
}

/// Speaks in a background thread. All of its functions return at once.
pub struct SpeechController {
    tx: Sender<SpeechCommand>,
    job_id: AtomicU64,
    stop_after_current: Arc<AtomicBool>,
}

impl SpeechController {
    /// Creates the controller and starts its thread.
    ///
    /// `tts` does the speaking. It is an Arc, a pointer that several owners
    /// share, because the thread needs it as well. The thread ends when the
    /// controller is dropped, since that closes the channel.
    pub fn new(tts: Arc<VoiceRouter>) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop_after_current = Arc::new(AtomicBool::new(false));

        let stop_flag_clone = Arc::clone(&stop_after_current);

        thread::spawn(move || {
            Self::worker_loop(rx, tts, stop_flag_clone);
        });

        Self {
            tx,
            job_id: AtomicU64::new(0),
            stop_after_current,
        }
    }

    /// Takes one command after the other until the channel is closed.
    ///
    /// This runs in the worker thread, and each text blocks it until it is
    /// spoken. When `stop_after_current` is set, the texts that wait are
    /// dropped.
    fn worker_loop(
        rx: Receiver<SpeechCommand>,
        tts: Arc<VoiceRouter>,
        stop_after_current: Arc<AtomicBool>,
    ) {
        loop {
            match rx.recv() {
                Ok(SpeechCommand::Speak { job_id, text }) => {
                    // The flag is looked at before each text, so one that
                    // waited in the channel is dropped here.
                    if stop_after_current.load(Ordering::SeqCst) {
                        continue;
                    }

                    match TtsBackend::speak(&*tts, &text) {
                        Ok(()) => {
                            // Nothing to do.
                        }
                        Err(e) => {
                            // A text that was not spoken is no reason to end
                            // the thread.
                            eprintln!("TTS error (job {}): {}", job_id, e);
                        }
                    }

                    // `stop` may have been called while that was being spoken.
                    if stop_after_current.load(Ordering::SeqCst) {
                        // Take out all that is waiting, texts and stops alike.
                        loop {
                            match rx.try_recv() {
                                Ok(SpeechCommand::Speak { .. }) => {
                                    // Dropped, and never spoken.
                                }
                                Ok(SpeechCommand::Stop) => {
                                    // This is what is being done already.
                                }
                                Err(_) => {
                                    // The channel is empty now.
                                    break;
                                }
                            }
                        }
                        stop_after_current.store(false, Ordering::SeqCst);
                    }
                }
                Ok(SpeechCommand::Stop) => {
                    // Take out the texts that wait behind this command. The
                    // loop ends at the first thing that is not a text.
                    while let Ok(SpeechCommand::Speak { .. }) = rx.try_recv() {
                        // Dropped, and never spoken.
                    }
                    // The flag is not changed here, only in the branch above.
                }
                Err(_) => {
                    // The controller is gone, and nothing more can come.
                    break;
                }
            }
        }
    }

    /// Puts a text into the queue and returns at once.
    ///
    /// If the worker thread is gone, a line on standard error says so.
    pub fn speak(&self, text: String) {
        let job_id = self.job_id.fetch_add(1, Ordering::Relaxed);

        if let Err(e) = self.tx.send(SpeechCommand::Speak { job_id, text }) {
            // Sending only fails when the thread has ended.
            eprintln!("SpeechController: failed to send speak command: {}", e);
        }
    }

    /// Drops the texts that wait. What is being spoken right now goes on to
    /// its end.
    pub fn stop(&self) {
        self.stop_after_current.store(true, Ordering::SeqCst);

        // The thread may be waiting for a command, so it gets one.
        if let Err(e) = self.tx.send(SpeechCommand::Stop) {
            // Sending only fails when the thread has ended.
            eprintln!("SpeechController: failed to send stop command: {}", e);
        }
    }
}

// END OF FILE
