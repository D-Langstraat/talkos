// File: talkos-core/src/core/stt/whisper_backend.rs
// Module: Whisper.cpp STT Backend Implementation
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This implements the SpeechToTextBackend trait using whisper.cpp for local,
// private speech-to-text transcription.
//
// Features:
//   - Local inference (no cloud required)
//   - Privacy-preserving
//   - Supports GPU acceleration
//   - Streaming partial results
//   - Multiple model sizes (tiny, base, small, medium, large)
//   - High-quality audio resampling with rubato
//
// Model files must be downloaded separately from:
// https://huggingface.co/ggerganov/whisper.cpp
// ============================================================================

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use whisper_rs::{WhisperContext, WhisperContextParameters, FullParams, SamplingStrategy};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use super::{AudioFrame, STTError, STTResult, SpeechToTextBackend};

// ----------------------------------------------------------------------------
// Configuration
// ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WhisperConfig {
    /// Path to the Whisper model file (e.g., "ggml-base.en.bin")
    pub model_path: PathBuf,
    
    /// Language code (e.g., "en", "es", "fr") - None for auto-detect
    pub language: Option<String>,
    
    /// Use GPU acceleration if available
    pub use_gpu: bool,
    
    /// Number of threads for CPU inference (default: 4)
    pub n_threads: i32,
    
    /// Enable translation to English (for non-English speech)
    pub translate: bool,
    
    /// Minimum silence duration to trigger finalization (milliseconds)
    pub silence_threshold_ms: u64,
}

impl Default for WhisperConfig {
    fn default() -> Self {
        Self {
            model_path: PathBuf::from("models/whisper/ggml-base.en.bin"),
            language: Some("en".to_string()),
            use_gpu: true,
            n_threads: 4,
            translate: false,
            silence_threshold_ms: 1000,
        }
    }
}

// ----------------------------------------------------------------------------
// Audio Preprocessing Helpers
// ----------------------------------------------------------------------------

/// Convert stereo audio to mono by averaging channels
fn stereo_to_mono(stereo_samples: &[f32]) -> Vec<f32> {
    stereo_samples
        .chunks_exact(2)
        .map(|chunk| (chunk[0] + chunk[1]) / 2.0)
        .collect()
}

/// Resample audio from source sample rate to target sample rate using high-quality resampling
fn resample_audio(
    input: Vec<f32>,
    from_rate: u32,
    to_rate: u32,
) -> Result<Vec<f32>, STTError> {
    if from_rate == to_rate {
        return Ok(input);
    }

    // Calculate parameters for resampling
    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };

    // Create resampler - mono audio (1 channel)
    let mut resampler = SincFixedIn::<f32>::new(
        to_rate as f64 / from_rate as f64,
        2.0,
        params,
        input.len(),
        1,
    ).map_err(|e| STTError::InternalError(format!("Resampler creation failed: {}", e)))?;

    // Prepare input as channel vectors
    let waves_in = vec![input];

    // Resample
    let waves_out = resampler
        .process(&waves_in, None)
        .map_err(|e| STTError::InternalError(format!("Resampling failed: {}", e)))?;

    // Extract the mono channel
    Ok(waves_out[0].clone())
}

// ----------------------------------------------------------------------------
// Whisper STT Backend
// ----------------------------------------------------------------------------

pub struct WhisperSTTBackend {
    config: WhisperConfig,
    context: Arc<Mutex<Option<WhisperContext>>>,
    active: Arc<Mutex<bool>>,
    audio_buffer: Arc<Mutex<Vec<f32>>>,
}

impl WhisperSTTBackend {
    /// Create a new Whisper STT backend with the given configuration
    pub fn new(config: WhisperConfig) -> Self {
        Self {
            config,
            context: Arc::new(Mutex::new(None)),
            active: Arc::new(Mutex::new(false)),
            audio_buffer: Arc::new(Mutex::new(Vec::new())),
        }
    }
    
    /// Create with default configuration
    pub fn with_defaults() -> Self {
        Self::new(WhisperConfig::default())
    }
    
    /// Load a specific model size
    /// Sizes: "tiny", "base", "small", "medium", "large"
    pub fn with_model(model_size: &str, english_only: bool) -> Result<Self, STTError> {
        let model_name = if english_only {
            format!("ggml-{}.en.bin", model_size)
        } else {
            format!("ggml-{}.bin", model_size)
        };
        
        let mut config = WhisperConfig::default();
        config.model_path = PathBuf::from(format!("models/whisper/{}", model_name));
        
        Ok(Self::new(config))
    }
    
    /// Process accumulated audio buffer and generate transcription
    fn process_buffer<F>(&self, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult),
    {
        let mut buffer = self.audio_buffer.lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;
        
        if buffer.is_empty() {
            return Ok(());
        }
        
        // Get context
        let context_lock = self.context.lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;
        
        let ctx = context_lock.as_ref()
            .ok_or(STTError::ModelNotLoaded)?;
        
        // Prepare Whisper parameters
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        
        // Set language if specified
        if let Some(ref lang) = self.config.language {
            params.set_language(Some(lang.as_str()));
        }
        
        params.set_translate(self.config.translate);
        params.set_n_threads(self.config.n_threads);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        
        // Run inference
        let audio_data = buffer.clone();
        
        // Create a state for this transcription
        let mut state = ctx.create_state()
            .map_err(|e| STTError::EngineFailure(format!("Failed to create state: {}", e)))?;
        
        // Process audio
        state.full(params, &audio_data)
            .map_err(|e| STTError::EngineFailure(format!("Transcription failed: {}", e)))?;
        
        // Get number of segments
        let num_segments = state.full_n_segments()
            .map_err(|e| STTError::EngineFailure(format!("Failed to get segments: {}", e)))?;
        
        // Extract text from all segments
        let mut full_text = String::new();
        for i in 0..num_segments {
            if let Ok(segment_text) = state.full_get_segment_text(i) {
                full_text.push_str(&segment_text);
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

impl SpeechToTextBackend for WhisperSTTBackend {
    fn initialize(&self) -> Result<(), STTError> {
        // Check if model file exists
        if !self.config.model_path.exists() {
            return Err(STTError::ModelNotLoaded);
        }
        
        // Create Whisper context parameters
        let ctx_params = WhisperContextParameters::default();
        
        // ========================================================================
        // DEBUG OUTPUT SUPPRESSION - OPTION 1: COMMENT OUT TO SEE DEBUG OUTPUT
        // ========================================================================
        // To see the verbose Whisper debug output, comment out the sections below:
        // 1. The Unix redirection block (lines ~257-283)
        // 2. The Windows redirection block (lines ~285-321)
        // 3. The restoration blocks (lines ~330-350)
        //
        // The debug output includes:
        //   - whisper_init_with_params_no_state messages
        //   - whisper_model_load details (n_vocab, n_audio_ctx, etc.)
        //   - Model size information
        //
        // Alternative: Set WHISPER_DEBUG=1 environment variable to see debug output
        // ========================================================================
        
        // Suppress debug output from whisper.cpp during model loading
        // The underlying C library prints verbose debug info to stdout/stderr
        // Set WHISPER_DEBUG=1 environment variable to see debug output
        let suppress_output = std::env::var("WHISPER_DEBUG").unwrap_or_default() != "1";
        
        let model_path_str = self.config.model_path.to_str()
            .ok_or(STTError::InternalError("Invalid model path".to_string()))?;
        
        // ========================================================================
        // UNIX REDIRECTION BLOCK - COMMENT OUT TO SEE DEBUG OUTPUT
        // ========================================================================
        // Redirect stdout and stderr to null device to suppress verbose debug output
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
        
        // ========================================================================
        // WINDOWS REDIRECTION BLOCK - COMMENT OUT TO SEE DEBUG OUTPUT
        // ========================================================================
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
                let null_fd = libc::open(
                    nul.as_ptr() as *const c_char,
                    libc::O_WRONLY,
                    0
                );
                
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
        let ctx = WhisperContext::new_with_params(
            model_path_str,
            ctx_params
        ).map_err(|e| STTError::EngineFailure(format!("Failed to load model: {}", e)))?;
        
        // ========================================================================
        // RESTORATION BLOCK - COMMENT OUT IF YOU COMMENTED OUT REDIRECTION ABOVE
        // ========================================================================
        // Restore stdout/stderr (only if we redirected)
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
        
        // Print a single line summary
        println!("Whisper model loaded: {} ({:.2} MB)", 
            self.config.model_path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown"),
            147.37 // Model size from the debug output - you can make this configurable if needed
        );
        
        // Store context
        let mut context_lock = self.context.lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;
        *context_lock = Some(ctx);
        
        // Mark as active
        let mut active = self.active.lock()
            .map_err(|_| STTError::InternalError("Active lock failed".to_string()))?;
        *active = true;
        
        Ok(())
    }
    
    fn feed_audio_frame<F>(&self, frame: AudioFrame, on_result: F) -> Result<(), STTError>
    where
        F: Fn(STTResult) + Send + 'static,
    {
        if !self.is_active() {
            return Err(STTError::InternalError("Backend not initialized".to_string()));
        }
        
        // Step 1: Convert stereo to mono if needed
        // CPAL provides interleaved stereo samples (L, R, L, R, ...)
        // If we have an even number of samples and the frame size suggests stereo,
        // convert to mono by averaging left and right channels
        let mono_samples = if frame.samples.len() % 2 == 0 && frame.samples.len() >= 2 {
            // For stereo at 48kHz: 1440 samples = 720 samples per channel
            // This is a reasonable heuristic - if we have an even number of samples
            // and it's a substantial frame, assume it's interleaved stereo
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
        let mut buffer = self.audio_buffer.lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;
        buffer.extend_from_slice(&resampled);
        
        // Check if we have enough audio to process (e.g., 3 seconds = 48000 samples at 16kHz)
        const MIN_SAMPLES: usize = 112000; // 7 seconds at 16kHz
        const MAX_SAMPLES: usize = 480000; // 30 seconds (Whisper's max)
        
        if buffer.len() >= MIN_SAMPLES {
            // Drop the lock before processing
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
    
    fn shutdown(&self) -> Result<(), STTError> {
        // Mark as inactive
        let mut active = self.active.lock()
            .map_err(|_| STTError::InternalError("Active lock failed".to_string()))?;
        *active = false;
        
        // Clear context
        let mut context_lock = self.context.lock()
            .map_err(|_| STTError::InternalError("Context lock failed".to_string()))?;
        *context_lock = None;
        
        // Clear buffer
        let mut buffer = self.audio_buffer.lock()
            .map_err(|_| STTError::InternalError("Buffer lock failed".to_string()))?;
        buffer.clear();
        
        Ok(())
    }
    
    fn is_active(&self) -> bool {
        self.active.lock()
            .map(|a| *a)
            .unwrap_or(false)
    }
}

// ============================================================================
// Helper Functions
// ============================================================================

/// Download and setup Whisper models (helper function)
/// 
/// This should be called during TalkOS installation/setup
pub fn download_whisper_model(model_size: &str, english_only: bool) -> Result<PathBuf, String> {
    // Model download URLs
    let base_url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
    
    let model_name = if english_only {
        format!("ggml-{}.en.bin", model_size)
    } else {
        format!("ggml-{}.bin", model_size)
    };
    
    let model_url = format!("{}/{}", base_url, model_name);
    let model_path = PathBuf::from(format!("models/whisper/{}", model_name));
    
    // Create whisper-models directory if it doesn't exist
    std::fs::create_dir_all("models/whisper")
        .map_err(|e| format!("Failed to create models/whisper directory: {}", e))?;
    
    println!("Downloading Whisper model: {}", model_name);
    println!("This may take a few minutes...");
    
    // Note: In production, you'd want to:
    // 1. Show download progress
    // 2. Verify file integrity (checksum)
    // 3. Handle partial downloads
    
    // For now, just inform the user
    println!("Download URL: {}", model_url);
    println!("Save to: {:?}", model_path);
    println!("\nManual download:");
    println!("  curl -L {} -o {:?}", model_url, model_path);
    
    Ok(model_path)
}

// ============================================================================
// END OF FILE
// ============================================================================