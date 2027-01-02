// ============================================================================
// File: talkos-core/src/core/stt/whisper_backend.rs
// Module: Whisper Speech-to-Text (backend)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns speech into text on this computer, with whisper.cpp. It implements
// SpeechToTextBackend for the voice command of the older shell.
//
//   - Private: the sound is not sent anywhere.
//   - How it works: sound is changed to one channel at 16,000 samples a
//     second, collected until there are 7 seconds, and then read in one go.
//   - Model: a file in models/whisper, which has to be downloaded first from
//     https://huggingface.co/ggerganov/whisper.cpp
//     Sizes are tiny, base, small, medium and large.
//   - Limits: only finished text is returned, no partial text. Sound that is
//     still waiting when the backend is shut down is not read.
// ============================================================================

use super::{AudioFrame, STTError, STTResult, SpeechToTextBackend};
use crate::core::fs::repo_root::repo_root;
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

// ============================================================================
// Initialization: Settings
// ============================================================================

/// The settings of the Whisper backend.
#[derive(Debug, Clone)]
pub struct WhisperConfig {
    /// Path to the Whisper model file (e.g., "ggml-base.en.bin")
    pub model_path: PathBuf,

    /// Language code (e.g., "en", "es", "fr") - None for auto-detect
    pub language: Option<String>,

    /// STUB: meant to choose the graphics card. Nothing reads it yet, and the
    /// Whisper library decides by how it was built.
    pub use_gpu: bool,

    /// Number of processor threads that Whisper uses
    pub n_threads: i32,

    /// Enable translation to English (for non-English speech)
    pub translate: bool,

    /// STUB: meant to end a sentence after this much silence, in milliseconds.
    /// Nothing reads it yet.
    pub silence_threshold_ms: u64,
}

impl Default for WhisperConfig {
    /// Returns the settings for the small English model in the TalkOS folder.
    fn default() -> Self {
        Self {
            model_path: repo_root().join("models/whisper/ggml-base.en.bin"),
            language: Some("en".to_string()),
            use_gpu: true,
            n_threads: 4,
            translate: false,
            silence_threshold_ms: 1000,
        }
    }
}

// ============================================================================
// Internal Helpers: Preparing the Sound
// ============================================================================

/// Returns one channel from two, as the average of left and right.
///
/// `stereo_samples` holds left and right in turn (L, R, L, R). A single
/// sample left over at the end is dropped.
fn stereo_to_mono(stereo_samples: &[f32]) -> Vec<f32> {
    stereo_samples
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| (chunk[0] + chunk[1]) / 2.0)
        .collect()
}

/// Returns the sound at another sample rate.
///
/// `input` is one channel at `from_rate` samples a second. If the rate is
/// already right, it comes back as it is. An error means that the resampler
/// did not accept the sound.
fn resample_audio(input: Vec<f32>, from_rate: u32, to_rate: u32) -> Result<Vec<f32>, STTError> {
    if from_rate == to_rate {
        return Ok(input);
    }

    // A long filter (256 points) gives a clean result and costs some time. The
    // cutoff just below 1.0 keeps tones out that the new rate can not hold.
    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };

    // The 2.0 is how far the ratio could be changed later, which is not done
    // here. The 1 is the number of channels.
    let mut resampler = SincFixedIn::<f32>::new(
        to_rate as f64 / from_rate as f64,
        2.0,
        params,
        input.len(),
        1,
    )
    .map_err(|e| STTError::InternalError(format!("Resampler creation failed: {}", e)))?;

    // The resampler wants one list for each channel
    let waves_in = vec![input];

    let waves_out = resampler
        .process(&waves_in, None)
        .map_err(|e| STTError::InternalError(format!("Resampling failed: {}", e)))?;

    // Extract the mono channel
    Ok(waves_out[0].clone())
}

// ============================================================================
// Initialization: The Backend
// ============================================================================

/// The Whisper engine, with the sound that waits to be read.
///
/// `context` is the loaded model, and None before `initialize`. A Mutex around
/// each part lets the trait work with `&self` while the sound comes in on
/// another thread.
pub struct WhisperSTTBackend {
    config: WhisperConfig,
    context: Arc<Mutex<Option<WhisperContext>>>,
    active: Arc<Mutex<bool>>,
    audio_buffer: Arc<Mutex<Vec<f32>>>,
}

impl WhisperSTTBackend {
    /// Returns a backend with these settings. The model is loaded later, by
    /// `initialize`.
    pub fn new(config: WhisperConfig) -> Self {
        Self {
            config,
            context: Arc::new(Mutex::new(None)),
            active: Arc::new(Mutex::new(false)),
            audio_buffer: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Returns a backend with the default settings.
    pub fn with_defaults() -> Self {
        Self::new(WhisperConfig::default())
    }

    /// Returns a backend for a model of another size.
    ///
    /// `model_size` is "tiny", "base", "small", "medium" or "large". With
    /// `english_only` the English version of it is used. Whether the file is
    /// there shows in `initialize`. This function itself never fails.
    pub fn with_model(model_size: &str, english_only: bool) -> Result<Self, STTError> {
        let model_name = if english_only {
            format!("ggml-{}.en.bin", model_size)
        } else {
            format!("ggml-{}.bin", model_size)
        };

        let config = WhisperConfig {
            model_path: repo_root().join(format!("models/whisper/{}", model_name)),
            ..WhisperConfig::default()
        };

        Ok(Self::new(config))
    }

    /// Reads everything that is waiting and empties the buffer.
    ///
    /// `on_result` is called once with the whole text, and not at all if nothing
    /// was understood. Returns ModelNotLoaded before `initialize`, or the error
    /// of the engine. After an error the sound is still in the buffer.
    fn process_buffer<F>(&self, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult),
    {
        let mut buffer = self
            .audio_buffer
            .lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;

        if buffer.is_empty() {
            return Ok(());
        }

        // The lock keeps the model in place until the reading is done
        let context_lock = self
            .context
            .lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;

        let ctx = context_lock.as_ref().ok_or(STTError::ModelNotLoaded)?;

        // Greedy takes the best word at every step, which is the quickest way
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });

        // Set language if specified
        if let Some(ref lang) = self.config.language {
            params.set_language(Some(lang.as_str()));
        }

        params.set_translate(self.config.translate);
        params.set_n_threads(self.config.n_threads);
        params.set_print_progress(false);
        params.set_print_realtime(false);

        // Whisper gets a copy of the sound
        let audio_data = buffer.clone();

        // Create a state for this transcription
        let mut state = ctx
            .create_state()
            .map_err(|e| STTError::EngineFailure(format!("Failed to create state: {}", e)))?;

        state
            .full(params, &audio_data)
            .map_err(|e| STTError::EngineFailure(format!("Transcription failed: {}", e)))?;

        // Whisper divides its text into segments, about one for each sentence
        let num_segments = state.full_n_segments();

        let mut full_text = String::new();
        for i in 0..num_segments {
            let segment = state.get_segment(i);
            if let Some(Ok(segment_text)) = segment.as_ref().map(|s| s.to_str()) {
                full_text.push_str(segment_text);
                full_text.push(' ');
            }
        }

        let full_text = full_text.trim().to_string();

        // Emit result if we got any text
        if !full_text.is_empty() {
            on_result(STTResult::Final {
                text: full_text,
                timestamp: SystemTime::now(),
            });
        }

        // Clear buffer after processing
        buffer.clear();

        Ok(())
    }
}

// ============================================================================
// Public API: The SpeechToTextBackend Trait
// ============================================================================

impl SpeechToTextBackend for WhisperSTTBackend {
    /// Loads the model file, which can take some seconds.
    ///
    /// Returns ModelNotLoaded if the file is not there, or EngineFailure if
    /// Whisper can not read it. While it loads, the output of the whole program
    /// is silenced.
    fn initialize(&self) -> Result<(), STTError> {
        // Check if model file exists
        if !self.config.model_path.exists() {
            return Err(STTError::ModelNotLoaded);
        }

        // Create Whisper context parameters
        let ctx_params = WhisperContextParameters::default();

        // The C library prints a lot of details about the model while it loads,
        // straight to stdout and stderr, so Rust can not filter them. Both are
        // pointed at the null device for that time. This counts for the whole
        // process, so what other threads print then is lost as well.
        // Start with WHISPER_DEBUG=1 to see it all.
        let suppress_output = std::env::var("WHISPER_DEBUG").unwrap_or_default() != "1";

        let model_path_str = self
            .config
            .model_path
            .to_str()
            .ok_or(STTError::InternalError("Invalid model path".to_string()))?;

        // dup makes a second number for an open file, which keeps the real output
        // reachable. dup2 then makes the known number (1 or 2) mean another file.
        // Both are plain C calls, which is why they are marked unsafe.
        #[cfg(unix)]
        let (stdout_fd, stderr_fd, stdout_restore, stderr_restore) = if suppress_output {
            use std::fs::File;
            use std::os::unix::io::AsRawFd;

            let null_file = File::open("/dev/null")
                .map_err(|e| STTError::InternalError(format!("Failed to open /dev/null: {}", e)))?;
            let null_fd = null_file.as_raw_fd();

            let stdout_fd = libc::STDOUT_FILENO;
            let stderr_fd = libc::STDERR_FILENO;

            // Save original file descriptors
            let stdout_restore = unsafe { libc::dup(stdout_fd) };
            let stderr_restore = unsafe { libc::dup(stderr_fd) };

            // Redirect stdout and stderr to /dev/null
            unsafe {
                libc::dup2(null_fd, stdout_fd);
                libc::dup2(null_fd, stderr_fd);
            }

            (stdout_fd, stderr_fd, stdout_restore, stderr_restore)
        } else {
            // Don't redirect - let debug output show
            (0, 0, 0, 0)
        };

        // The same for Windows, where the null device is called NUL
        #[cfg(windows)]
        let (_stdout_restore, _stderr_restore) = if suppress_output {
            use std::ffi::CString;
            use std::os::raw::c_char;

            // Use file descriptor redirection to suppress output
            // On Windows, stdout=1 and stderr=2
            const STDOUT_FD: i32 = 1;
            const STDERR_FD: i32 = 2;

            let nul = CString::new("NUL").unwrap();

            unsafe {
                // Save original file descriptors
                let stdout_restore = libc::dup(STDOUT_FD);
                let stderr_restore = libc::dup(STDERR_FD);

                // Open NUL device for writing
                let null_fd = libc::open(nul.as_ptr() as *const c_char, libc::O_WRONLY, 0);

                if null_fd >= 0 {
                    // Redirect stdout and stderr to NUL
                    libc::dup2(null_fd, STDOUT_FD);
                    libc::dup2(null_fd, STDERR_FD);
                    libc::close(null_fd);
                }

                (stdout_restore, stderr_restore)
            }
        } else {
            // Don't redirect - let debug output show
            (0, 0)
        };

        // Load the model (debug output will be suppressed if suppress_output is true)
        // A model that doesn't load is told further down: what is printed has to
        // go to the terminal again in any case.
        let ctx = WhisperContext::new_with_params(model_path_str, ctx_params)
            .map_err(|e| STTError::EngineFailure(format!("Failed to load model: {}", e)));

        // Point stdout and stderr back at what they were
        if suppress_output {
            #[cfg(unix)]
            {
                unsafe {
                    libc::dup2(stdout_restore, stdout_fd);
                    libc::dup2(stderr_restore, stderr_fd);
                    libc::close(stdout_restore);
                    libc::close(stderr_restore);
                }
            }

            #[cfg(windows)]
            {
                // Restore original stdout/stderr
                const STDOUT_FD: i32 = 1;
                const STDERR_FD: i32 = 2;
                unsafe {
                    libc::dup2(_stdout_restore, STDOUT_FD);
                    libc::dup2(_stderr_restore, STDERR_FD);
                    libc::close(_stdout_restore);
                    libc::close(_stderr_restore);
                }
            }
        }

        let ctx = ctx?;

        // Store context
        let mut context_lock = self
            .context
            .lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;
        *context_lock = Some(ctx);

        // Mark as active
        let mut active = self
            .active
            .lock()
            .map_err(|_| STTError::InternalError("Active lock failed".to_string()))?;
        *active = true;

        Ok(())
    }

    /// Takes one piece of sound, and reads all of it once there are 7 seconds.
    ///
    /// `on_result` is called with the finished text. Most calls only collect
    /// sound and return at once. The one that fills the buffer waits for
    /// Whisper. Returns an error before `initialize`.
    fn feed_audio_frame<F>(&self, frame: AudioFrame, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static,
    {
        if !self.is_active() {
            return Err(STTError::InternalError(
                "Backend not initialized".to_string(),
            ));
        }

        // Step 1: Make one channel out of two.
        // A frame does not say how many channels it has. An even number of samples
        // is taken for stereo (L, R, L, R, ...), which fits the microphone
        // settings of the shell.
        let mono_samples = if frame.samples.len().is_multiple_of(2) && frame.samples.len() >= 2 {
            stereo_to_mono(&frame.samples)
        } else {
            frame.samples
        };

        // Step 2: Resample to 16kHz (Whisper's expected sample rate)
        let resampled = if frame.sample_rate != 16000 {
            resample_audio(mono_samples, frame.sample_rate, 16000)?
        } else {
            mono_samples
        };

        // Add to buffer
        let mut buffer = self
            .audio_buffer
            .lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;
        buffer.extend_from_slice(&resampled);

        // Below 7 seconds, more sound is collected first. Longer pieces give
        // Whisper more context, and so better text.
        const MIN_SAMPLES: usize = 112000; // 7 seconds at 16kHz
        const MAX_SAMPLES: usize = 480000; // 30 seconds (Whisper's max)

        if buffer.len() >= MIN_SAMPLES {
            // process_buffer locks the buffer itself. A Mutex can not be locked twice
            // by one thread, so this lock has to go first.
            drop(buffer);

            // Process accumulated audio
            self.process_buffer(on_result)?;
        } else if buffer.len() > MAX_SAMPLES {
            // Buffer too large, process and reset
            drop(buffer);
            self.process_buffer(on_result)?;
        }

        Ok(())
    }

    /// Marks the backend as stopped, frees the model and drops the sound that
    /// was not read yet.
    fn shutdown(&self) -> Result<(), STTError> {
        // Mark as inactive
        let mut active = self
            .active
            .lock()
            .map_err(|_| STTError::InternalError("Active lock failed".to_string()))?;
        *active = false;

        // Clear context
        let mut context_lock = self
            .context
            .lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;
        *context_lock = None;

        // Clear buffer
        let mut buffer = self
            .audio_buffer
            .lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;
        buffer.clear();

        Ok(())
    }

    /// Returns true between `initialize` and `shutdown`.
    fn is_active(&self) -> bool {
        self.active.lock().map(|a| *a).unwrap_or(false)
    }
}

// ============================================================================
// Internal Helpers: Getting a Model
// ============================================================================

/// STUB: prints how to download a model by hand. It downloads nothing.
///
/// `model_size` and `english_only` choose the file, as in `with_model`. Makes
/// the folder models/whisper and returns the path where the file has to go.
/// Returns an error text if the folder can not be made.
pub fn download_whisper_model(model_size: &str, english_only: bool) -> Result<PathBuf, String> {
    // Where the model files are
    let base_url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

    let model_name = if english_only {
        format!("ggml-{}.en.bin", model_size)
    } else {
        format!("ggml-{}.bin", model_size)
    };

    let model_url = format!("{}/{}", base_url, model_name);
    let model_path = repo_root().join(format!("models/whisper/{}", model_name));

    let whisper_dir = repo_root().join("models/whisper");
    std::fs::create_dir_all(&whisper_dir)
        .map_err(|e| format!("Failed to create models/whisper directory: {}", e))?;

    println!("Downloading Whisper model: {}", model_name);
    println!("This may take a few minutes...");

    // TODO: download the file here, show how far it is, and check it against
    // a checksum. Until then the user gets the command to do it.
    println!("Download URL: {}", model_url);
    println!("Save to: {:?}", model_path);
    println!("\nManual download:");
    println!("  curl -L {} -o {:?}", model_url, model_path);

    Ok(model_path)
}

// END OF FILE
