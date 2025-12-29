// ============================================================================
// File: talkos-core/src/core/tts/piper_backend.rs
// Module: Piper TTS Backend Implementation
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Implements TtsBackend trait using Piper (neural TTS) as external binary.
//
// Piper is a fast, local, neural text-to-speech system:
//   - High-quality natural-sounding voices
//   - Runs completely offline (no API calls)
//   - Fast CPU inference using ONNX
//   - Multiple language support
//   - Much better quality than espeak-ng
//
// Requirements:
//   - piper executable in PATH or specified location
//   - ONNX voice model file (.onnx)
//   - ONNX model config file (.onnx.json)
//   - Audio player (Windows: built-in, Linux: aplay)
//
// Download:
//   - Binary: https://github.com/rhasspy/piper/releases
//   - Models: https://github.com/rhasspy/piper/releases/tag/2023.11.14-2
// ============================================================================

use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::fs;

use super::{TtsBackend, TtsError};

// ----------------------------------------------------------------------------
// PiperTtsBackend
// ----------------------------------------------------------------------------
//
// Neural TTS backend using Piper ONNX models.
//
// Features:
//   - Natural-sounding speech (neural network)
//   - Runs completely offline
//   - Fast CPU inference (ONNX Runtime)
//   - Multiple voices/languages available
//   - High quality (~22kHz audio)
//
// Implementation Details:
//   - Pipes text to piper via stdin
//   - Piper outputs WAV file
//   - Plays WAV using platform audio player
//   - Cleans up temporary WAV files
//
// Workflow:
//   1. echo "text" | piper --model model.onnx --output_file temp.wav
//   2. Play temp.wav (PowerShell on Windows, aplay on Linux)
//   3. Delete temp.wav
//
// Limitations:
//   - Requires ONNX model files (~50-100MB per voice)
//   - Slightly slower than espeak (neural inference)
//   - Must have piper binary available
//
// ----------------------------------------------------------------------------

pub struct PiperTtsBackend {
    initialized: Mutex<bool>,
    piper_path: PathBuf,      // Path to piper executable
    model_path: PathBuf,      // Path to .onnx model file
    config_path: PathBuf,     // Path to .onnx.json config file
    temp_dir: PathBuf,        // Directory for temporary WAV files
}

impl PiperTtsBackend {
    /// Create a new Piper backend with specified paths.
    ///
    /// Args:
    ///   piper_path - Path to piper executable (or just "piper" if in PATH)
    ///   model_path - Path to .onnx model file
    ///
    /// The config file (.onnx.json) is expected to be alongside the model file.
    ///
    /// Example:
    /// ```
    /// let tts = PiperTtsBackend::new(
    ///     "models/piper/piper",  // or "models/piper/piper.exe" on Windows
    ///     "models/piper/en_US-lessac-medium.onnx"
    /// );
    /// ```
    pub fn new<P: AsRef<Path>>(piper_path: P, model_path: P) -> Self {
        let model_path_buf = model_path.as_ref().to_path_buf();
        let config_path = Self::derive_config_path(&model_path_buf);
        
        // Use system temp directory for WAV files
        let temp_dir = std::env::temp_dir();

        Self {
            initialized: Mutex::new(false),
            piper_path: piper_path.as_ref().to_path_buf(),
            model_path: model_path_buf,
            config_path,
            temp_dir,
        }
    }

    /// Derive config path from model path.
    ///
    /// Config files are always named the same as the model with .json appended.
    /// e.g., "model.onnx" -> "model.onnx.json"
    fn derive_config_path(model_path: &Path) -> PathBuf {
        let mut config = model_path.as_os_str().to_owned();
        config.push(".json");
        PathBuf::from(config)
    }

    /// Check if piper executable exists and is runnable.
    fn check_piper_available(&self) -> Result<(), TtsError> {
        // Try to run piper --version
        let result = Command::new(&self.piper_path)
            .arg("--version")
            .output();

        match result {
            Ok(output) => {
                if output.status.success() {
                    Ok(())
                } else {
                    Err(TtsError::InitializationFailed(
                        "piper executable found but failed to run. Check installation.".to_string()
                    ))
                }
            }
            Err(e) => Err(TtsError::InitializationFailed(format!(
                "piper executable not found at '{}': {}. Download from: https://github.com/rhasspy/piper/releases",
                self.piper_path.display(),
                e
            ))),
        }
    }

    /// Check if model and config files exist.
    fn check_model_files(&self) -> Result<(), TtsError> {
        // Check model file
        if !self.model_path.exists() {
            return Err(TtsError::InitializationFailed(format!(
                "Model file not found: {}. Download from: https://github.com/rhasspy/piper/releases/tag/2023.11.14-2",
                self.model_path.display()
            )));
        }

        // Check config file
        if !self.config_path.exists() {
            return Err(TtsError::InitializationFailed(format!(
                "Model config file not found: {}. It should be downloaded alongside the .onnx file.",
                self.config_path.display()
            )));
        }

        Ok(())
    }

    /// Generate a unique temporary WAV file path.
    fn get_temp_wav_path(&self) -> PathBuf {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        
        self.temp_dir.join(format!("talkos_tts_{}.wav", timestamp))
    }

    /// Play a WAV file using the platform's audio player.
    ///
    /// - Windows: Uses PowerShell's Start-Process with -Wait
    /// - Linux/Unix: Uses aplay (ALSA player)
    /// - macOS: Uses afplay
    fn play_wav_file(&self, wav_path: &Path) -> Result<(), TtsError> {
        #[cfg(target_os = "windows")]
        {
            // Windows: Use PowerShell to play the WAV file
            // Start-Process blocks until playback completes with -Wait flag
            let result = Command::new("powershell")
                .arg("-Command")
                .arg(format!(
                    "(New-Object Media.SoundPlayer '{}').PlaySync()",
                    wav_path.display()
                ))
                .output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        Err(TtsError::SynthesisFailed(format!(
                            "Failed to play WAV file: {}",
                            stderr
                        )))
                    }
                }
                Err(e) => Err(TtsError::CommandFailed(format!(
                    "Failed to execute PowerShell audio player: {}",
                    e
                ))),
            }
        }

        #[cfg(target_os = "linux")]
        {
            // Linux: Use aplay (ALSA player)
            let result = Command::new("aplay")
                .arg("-q")  // Quiet mode
                .arg(wav_path)
                .output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        Err(TtsError::SynthesisFailed(format!(
                            "aplay failed: {}. Install with: sudo apt install alsa-utils",
                            stderr
                        )))
                    }
                }
                Err(e) => Err(TtsError::CommandFailed(format!(
                    "Failed to execute aplay: {}. Install with: sudo apt install alsa-utils",
                    e
                ))),
            }
        }

        #[cfg(target_os = "macos")]
        {
            // macOS: Use afplay (built-in)
            let result = Command::new("afplay")
                .arg(wav_path)
                .output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        Err(TtsError::SynthesisFailed(format!(
                            "afplay failed: {}",
                            stderr
                        )))
                    }
                }
                Err(e) => Err(TtsError::CommandFailed(format!(
                    "Failed to execute afplay: {}",
                    e
                ))),
            }
        }

        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            Err(TtsError::SynthesisFailed(
                "Audio playback not supported on this platform".to_string()
            ))
        }
    }
}

impl TtsBackend for PiperTtsBackend {
    fn initialize(&self) -> Result<(), TtsError> {
        // Check that piper executable exists
        self.check_piper_available()?;

        // Check that model and config files exist
        self.check_model_files()?;

        // Mark as initialized
        let mut init = self.initialized.lock().unwrap();
        *init = true;

        Ok(())
    }

    fn speak(&self, text: &str) -> Result<(), TtsError> {
        // Ensure backend is initialized
        if !self.is_initialized() {
            return Err(TtsError::NotInitialized);
        }

        // Skip empty text
        if text.trim().is_empty() {
            return Ok(());
        }

        // Generate temporary WAV file path
        let wav_path = self.get_temp_wav_path();

        // Start piper process
        // Command: echo "text" | piper --model model.onnx --output_file output.wav
        let mut child = Command::new(&self.piper_path)
            .arg("--model")
            .arg(&self.model_path)
            .arg("--config")
            .arg(&self.config_path)
            .arg("--output_file")
            .arg(&wav_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| TtsError::CommandFailed(format!(
                "Failed to spawn piper process: {}",
                e
            )))?;

        // Write text to piper's stdin
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes())
                .map_err(|e| TtsError::SynthesisFailed(format!(
                    "Failed to write text to piper: {}",
                    e
                )))?;
        }

        // Wait for piper to finish generating WAV
        let output = child.wait_with_output()
            .map_err(|e| TtsError::CommandFailed(format!(
                "Failed to wait for piper: {}",
                e
            )))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            
            // Clean up WAV file if it was created
            let _ = fs::remove_file(&wav_path);
            
            return Err(TtsError::SynthesisFailed(format!(
                "Piper synthesis failed: {}",
                stderr
            )));
        }

        // Check if WAV file was created
        if !wav_path.exists() {
            return Err(TtsError::SynthesisFailed(
                "Piper did not generate WAV file".to_string()
            ));
        }

        // Play the WAV file
        let play_result = self.play_wav_file(&wav_path);

        // Clean up temporary WAV file
        if let Err(e) = fs::remove_file(&wav_path) {
            eprintln!("Warning: Failed to delete temporary WAV file: {}", e);
        }

        // Return playback result
        play_result
    }

    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    fn name(&self) -> &str {
        "Piper"
    }
}

// ============================================================================
// USAGE EXAMPLES
// ============================================================================
//
// Basic usage (piper in PATH):
// ```
// let tts = PiperTtsBackend::new(
//     "piper",
//     "models/en_US-lessac-medium.onnx"
// );
// tts.initialize()?;
// tts.speak("Hello, world!")?;
// ```
//
// Custom piper path:
// ```
// let tts = PiperTtsBackend::new(
//     "models/piper/piper",  // or "models/piper/piper.exe" on Windows
//     "models/piper/en_US-amy-medium.onnx"
// );
// tts.initialize()?;
// tts.speak("This sounds much better than espeak!")?;
// ```
//
// Error handling:
// ```
// match tts.speak("Hello") {
//     Ok(()) => println!("Speech completed"),
//     Err(TtsError::NotInitialized) => eprintln!("TTS not initialized!"),
//     Err(e) => eprintln!("TTS error: {}", e),
// }
// ```
//
// ============================================================================
// RECOMMENDED VOICE MODELS
// ============================================================================
//
// High Quality (English):
//   - en_US-lessac-medium.onnx (male, clear, ~63MB)
//   - en_US-amy-medium.onnx (female, natural, ~63MB)
//   - en_GB-alan-medium.onnx (British male, ~63MB)
//
// Fast/Lightweight:
//   - en_US-lessac-low.onnx (male, faster, ~28MB)
//   - en_US-amy-low.onnx (female, faster, ~28MB)
//
// Download models from:
//   https://github.com/rhasspy/piper/releases/tag/2023.11.14-2
//
// Each model requires both files:
//   - model_name.onnx (neural network)
//   - model_name.onnx.json (configuration)
//
// ============================================================================
// END OF FILE
// ============================================================================