// ============================================================================
// File: talkos-core/src/core/tts/openai_backend.rs
// Module: OpenAI TTS Backend Implementation (FIXED - No Hanging)
// ----------------------------------------------------------------------------
// CHANGES: Fixed Windows MP3 playback to use MediaPlayer instead of WMPlayer COM
// ============================================================================

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use super::{TtsBackend, TtsError};

// ----------------------------------------------------------------------------
// Constants
// ----------------------------------------------------------------------------

const OPENAI_TTS_ENDPOINT: &str = "https://api.openai.com/v1/audio/speech";
const DEFAULT_MODEL: &str = "tts-1";
const DEFAULT_VOICE: &str = "alloy";
const DEFAULT_SPEED: f32 = 1.0;
const REQUEST_TIMEOUT_SECS: u64 = 30;

// Valid OpenAI voice options
const VALID_VOICES: &[&str] = &["alloy", "echo", "fable", "onyx", "nova", "shimmer"];

// Valid OpenAI model options
const VALID_MODELS: &[&str] = &["tts-1", "tts-1-hd"];

// ----------------------------------------------------------------------------
// OpenAiTtsBackend
// ----------------------------------------------------------------------------
pub struct OpenAiTtsBackend {
    initialized: Mutex<bool>,
    api_key: String,
    model: String,
    voice: String,
    speed: f32,
    temp_dir: PathBuf,
}

impl OpenAiTtsBackend {
    pub fn new(api_key: String, model: String, voice: String, speed: f32) -> Self {
        let temp_dir = std::env::temp_dir();

        Self {
            initialized: Mutex::new(false),
            api_key,
            model,
            voice,
            speed: speed.clamp(0.25, 4.0),
            temp_dir,
        }
    }

    #[allow(dead_code)]
    pub fn with_defaults(api_key: String) -> Self {
        Self::new(
            api_key,
            DEFAULT_MODEL.to_string(),
            DEFAULT_VOICE.to_string(),
            DEFAULT_SPEED,
        )
    }

    fn validate_config(&self) -> Result<(), TtsError> {
        if self.api_key.is_empty() {
            return Err(TtsError::InitializationFailed(
                "OpenAI API key is empty".to_string(),
            ));
        }

        if !self.api_key.starts_with("sk-") {
            return Err(TtsError::InitializationFailed(
                "OpenAI API key must start with 'sk-'".to_string(),
            ));
        }

        if !VALID_MODELS.contains(&self.model.as_str()) {
            return Err(TtsError::InitializationFailed(format!(
                "Invalid model '{}'. Must be one of: {:?}",
                self.model, VALID_MODELS
            )));
        }

        if !VALID_VOICES.contains(&self.voice.as_str()) {
            return Err(TtsError::InitializationFailed(format!(
                "Invalid voice '{}'. Must be one of: {:?}",
                self.voice, VALID_VOICES
            )));
        }

        if self.speed < 0.25 || self.speed > 4.0 {
            return Err(TtsError::InitializationFailed(format!(
                "Invalid speed {}. Must be between 0.25 and 4.0",
                self.speed
            )));
        }

        Ok(())
    }

    fn get_temp_mp3_path(&self) -> PathBuf {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();

        self.temp_dir
            .join(format!("talkos_openai_tts_{}.mp3", timestamp))
    }

    fn synthesize_to_file(&self, text: &str) -> Result<PathBuf, TtsError> {
        let request_body = serde_json::json!({
            "model": self.model,
            "input": text,
            "voice": self.voice,
            "speed": self.speed,
            "response_format": "mp3"
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|e| {
                TtsError::SynthesisFailed(format!("Failed to build HTTP client: {}", e))
            })?;

        let response = client
            .post(OPENAI_TTS_ENDPOINT)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send();

        let response = match response {
            Ok(resp) => {
                if resp.status().is_success() {
                    resp
                } else {
                    let status = resp.status();
                    let error_text = resp
                        .text()
                        .unwrap_or_else(|_| "Failed to read error response".to_string());

                    return Err(TtsError::SynthesisFailed(format!(
                        "OpenAI API error (HTTP {}): {}",
                        status, error_text
                    )));
                }
            }
            Err(err) => {
                return Err(TtsError::SynthesisFailed(format!(
                    "OpenAI API network error: {}. Check internet connection.",
                    err
                )));
            }
        };

        let audio_data = response
            .bytes()
            .map_err(|e| TtsError::SynthesisFailed(format!("Failed to read audio data: {}", e)))?;

        let mp3_path = self.get_temp_mp3_path();
        fs::write(&mp3_path, &audio_data)
            .map_err(|e| TtsError::SynthesisFailed(format!("Failed to write MP3 file: {}", e)))?;

        Ok(mp3_path)
    }

    /// FIXED: Play MP3 using MediaPlayer (won't hang like WMPlayer COM)
    fn play_mp3_file(&self, mp3_path: &PathBuf) -> Result<(), TtsError> {
        #[cfg(target_os = "windows")]
        {
            // Windows: Use PowerShell MediaPlayer (PresentationCore assembly)
            // This is more reliable than COM objects and won't hang
            let ps_script = format!(
                r#"Add-Type -AssemblyName presentationCore
$mediaPlayer = New-Object system.windows.media.mediaplayer
$mediaPlayer.open('{}')
$mediaPlayer.Play()
Start-Sleep -Milliseconds 500
while($mediaPlayer.NaturalDuration.HasTimeSpan -eq $false) {{ Start-Sleep -Milliseconds 100 }}
$duration = $mediaPlayer.NaturalDuration.TimeSpan.TotalSeconds
Start-Sleep -Seconds $duration
$mediaPlayer.Stop()
$mediaPlayer.Close()"#,
                mp3_path.display()
            );

            let result = Command::new("powershell")
                .arg("-NoProfile")
                .arg("-Command")
                .arg(&ps_script)
                .output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        Err(TtsError::SynthesisFailed(format!(
                            "Failed to play MP3 file: {}",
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
            let result = Command::new("mpg123").arg("-q").arg(mp3_path).output();

            match result {
                Ok(output) => {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        Err(TtsError::SynthesisFailed(format!(
                            "mpg123 failed: {}. Install with: sudo apt install mpg123",
                            stderr
                        )))
                    }
                }
                Err(e) => Err(TtsError::CommandFailed(format!(
                    "Failed to execute mpg123: {}. Install with: sudo apt install mpg123",
                    e
                ))),
            }
        }

        #[cfg(target_os = "macos")]
        {
            let result = Command::new("afplay").arg(mp3_path).output();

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

impl TtsBackend for OpenAiTtsBackend {
    fn initialize(&self) -> Result<(), TtsError> {
        self.validate_config()?;

        let mut init = self.initialized.lock().unwrap();
        *init = true;

        Ok(())
    }

    fn speak(&self, text: &str) -> Result<(), TtsError> {
        if !self.is_initialized() {
            return Err(TtsError::NotInitialized);
        }

        if text.trim().is_empty() {
            return Ok(());
        }

        let mp3_path = self.synthesize_to_file(text)?;

        let play_result = self.play_mp3_file(&mp3_path);

        if let Err(e) = fs::remove_file(&mp3_path) {
            eprintln!("Warning: Failed to delete temporary MP3 file: {}", e);
        }

        play_result
    }

    fn is_initialized(&self) -> bool {
        *self.initialized.lock().unwrap()
    }

    fn name(&self) -> &str {
        "OpenAI"
    }
}

// END OF FILE
