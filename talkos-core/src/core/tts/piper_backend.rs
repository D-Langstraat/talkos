// ============================================================================
// File: talkos-core/src/core/tts/piper_backend.rs
// Module: Piper Voice (backend)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Speaks with Piper, a program that makes a natural voice on this computer.
// It implements TtsBackend for the older shell.
//
//   - How it works: the text goes into piper, which writes a sound file. A
//     player of the system plays that file, and then it is deleted.
//   - Private: nothing leaves the computer. The sound file is in a folder
//     that only the user can enter.
//   - Needs the program piper, a voice file (.onnx, about 30 to 100 MB), the
//     settings of that voice (.onnx.json) next to it, and on Linux the player
//     aplay.
//   - Where to get it: https://github.com/rhasspy/piper/releases
//     The voices are at the release 2023.11.14-2 there.
//   - Limits: the caller waits until the last word is spoken, and the first
//     one comes only when the whole text is done.
// ============================================================================

use super::{TtsBackend, TtsError};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

// ============================================================================
// Initialization
// ============================================================================

/// The Piper voice: the program, its voice file and where the sound goes.
pub struct PiperTtsBackend {
    initialized: Mutex<bool>,
    piper_path: PathBuf,  // Path to piper executable
    model_path: PathBuf,  // Path to .onnx model file
    config_path: PathBuf, // Path to .onnx.json config file
    temp_dir: PathBuf,    // Directory for temporary WAV files
}

impl PiperTtsBackend {
    /// Returns a voice from the paths of the program and of its voice file.
    ///
    /// `piper_path` can be just "piper" if that is in PATH. The settings of the
    /// voice are expected next to the voice file. Nothing is checked before
    /// `initialize`.
    pub fn new<P: AsRef<Path>>(piper_path: P, model_path: P) -> Self {
        let model_path_buf = model_path.as_ref().to_path_buf();
        let config_path = Self::derive_config_path(&model_path_buf);

        // What is said out loud is for nobody else on this computer.
        let temp_dir = crate::core::paths::runtime_dir();

        Self {
            initialized: Mutex::new(false),
            piper_path: piper_path.as_ref().to_path_buf(),
            model_path: model_path_buf,
            config_path,
            temp_dir,
        }
    }

    // ============================================================================
    // Internal Helpers
    // ============================================================================

    /// Returns the path of the settings that belong to a voice file: the same name
    /// with ".json" at the end, so "model.onnx" gives "model.onnx.json".
    fn derive_config_path(model_path: &Path) -> PathBuf {
        let mut config = model_path.as_os_str().to_owned();
        config.push(".json");
        PathBuf::from(config)
    }

    /// Returns Ok if piper can be started, and an error that says where to get it
    /// if not.
    fn check_piper_available(&self) -> Result<(), TtsError> {
        // Asking for the version is a harmless way to try it
        let result = Command::new(&self.piper_path).arg("--version").output();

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

    /// Returns Ok if the voice file and its settings are both there, and an error
    /// that names the missing one if not.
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

    /// Returns the path for a new sound file, with the time in milliseconds in its
    /// name. The file is not made here.
    fn get_temp_wav_path(&self) -> PathBuf {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();

        self.temp_dir.join(format!("talkos_tts_{}.wav", timestamp))
    }

    /// Plays a sound file and returns when it is over, or an error if that did not
    /// work.
    ///
    /// Every system has its own player: PowerShell on Windows, aplay on Linux and
    /// afplay on macOS. The cfg lines keep only one of these parts when TalkOS is
    /// built, and the others are not in the program at all.
    fn play_wav_file(&self, wav_path: &Path) -> Result<(), TtsError> {
        #[cfg(target_os = "windows")]
        {
            // Windows: PlaySync returns when the sound is over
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
                .arg("-q") // Quiet mode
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
            let result = Command::new("afplay").arg(wav_path).output();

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
                "Audio playback not supported on this platform".to_string(),
            ))
        }
    }
}

// ============================================================================
// Public API: The TtsBackend Trait
// ============================================================================

impl TtsBackend for PiperTtsBackend {
    /// Checks that the program and the voice files are there. Returns an error
    /// that says what is missing.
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

    /// Makes the sound, plays it, and returns when it is over.
    ///
    /// An empty text is no error and says nothing. Returns NotInitialized
    /// before `initialize`, or an error if making or playing the sound failed.
    fn speak(&self, text: &str) -> Result<(), TtsError> {
        // Ensure backend is initialized
        if !self.is_initialized() {
            return Err(TtsError::NotInitialized);
        }

        // Skip empty text
        if text.trim().is_empty() {
            return Ok(());
        }

        // Where piper puts the sound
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
            .map_err(|e| {
                TtsError::CommandFailed(format!("Failed to spawn piper process: {}", e))
            })?;

        // Write the text to piper. `take` moves the pipe into this block, so it
        // is closed at its end. Piper takes that as the end of the text.
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).map_err(|e| {
                TtsError::SynthesisFailed(format!("Failed to write text to piper: {}", e))
            })?;
        }

        // Wait for piper to finish generating WAV
        let output = child
            .wait_with_output()
            .map_err(|e| TtsError::CommandFailed(format!("Failed to wait for piper: {}", e)))?;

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
                "Piper did not generate WAV file".to_string(),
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

    /// Returns true after `initialize` worked.
    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    /// Returns the name of this backend.
    fn name(&self) -> &str {
        "Piper"
    }
}

// END OF FILE
