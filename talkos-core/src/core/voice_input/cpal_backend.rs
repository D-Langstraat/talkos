// ============================================================================
// File: talkos-core/src/core/voice_input/cpal_backend.rs
// Module: Microphone (cpal backend)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Takes sound from the microphone with the library cpal. It implements
// VoiceInputBackend for the voice command of the older shell.
//
//   - Why cpal: it works on Linux (ALSA), Windows (WASAPI) and macOS
//     (CoreAudio) with the same code.
//   - How it works: cpal calls a function of ours on a thread of its own,
//     each time some samples are there. They are collected and passed on in
//     frames of one fixed size.
//   - Limits: it always uses the default microphone, and only samples of the
//     types f32 and i16.
// ============================================================================

use super::{AudioFrame, VoiceInputBackend, VoiceInputError};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, Host, Stream, StreamConfig};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

// ============================================================================
// Initialization
// ============================================================================

/// How to record: how fast, how many channels, and in which pieces.
#[derive(Debug, Clone)]
pub struct CpalConfig {
    /// Samples a second. Common values are 16000, 44100 and 48000. Whisper
    /// works with 16000.
    pub sample_rate: u32,

    /// Number of channels that is preferred, 1 for mono and 2 for stereo. If the
    /// microphone has no such setting, another number can be used.
    pub channels: u16,

    /// Samples in one frame, of all channels together. Small frames come sooner,
    /// large ones need less work.
    pub frame_size: usize,
}

impl Default for CpalConfig {
    /// Returns settings that fit speech recognition: 16000 samples a second,
    /// one channel, and frames of 30 milliseconds.
    fn default() -> Self {
        Self {
            sample_rate: 16000, // Whisper-friendly
            channels: 1,        // Mono for speech
            frame_size: 480,    // 30ms at 16kHz
        }
    }
}

/// The microphone, and the sound that does not fill a frame yet.
///
/// The stream runs as long as it is kept in here. Dropping it ends the
/// recording.
pub struct CpalAudioBackend {
    config: CpalConfig,
    host: Host,
    device: Arc<Mutex<Option<Device>>>,
    stream: Arc<Mutex<Option<Stream>>>,
    is_capturing: Arc<Mutex<bool>>,
    audio_buffer: Arc<Mutex<Vec<f32>>>,
}

impl CpalAudioBackend {
    /// Returns a backend with these settings. The microphone is not opened yet.
    pub fn new(config: CpalConfig) -> Result<Self, VoiceInputError> {
        let host = cpal::default_host();

        Ok(Self {
            config,
            host,
            device: Arc::new(Mutex::new(None)),
            // cpal streams must stay on the thread that made them; this one
            // never leaves the backend.
            #[allow(clippy::arc_with_non_send_sync)]
            stream: Arc::new(Mutex::new(None)),
            is_capturing: Arc::new(Mutex::new(false)),
            audio_buffer: Arc::new(Mutex::new(Vec::new())),
        })
    }

    /// Returns a backend with the default settings.
    pub fn with_defaults() -> Result<Self, VoiceInputError> {
        Self::new(CpalConfig::default())
    }

    // ============================================================================
    // Internal Helpers
    // ============================================================================

    /// Returns the default microphone, or DeviceUnavailable if there is none.
    fn get_input_device(&self) -> Result<Device, VoiceInputError> {
        self.host
            .default_input_device()
            .ok_or(VoiceInputError::DeviceUnavailable)
    }

    /// Returns the names of all microphones. One without a readable name is left
    /// out.
    pub fn list_input_devices(&self) -> Result<Vec<String>, VoiceInputError> {
        let devices = self
            .host
            .input_devices()
            .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;

        let mut device_names = Vec::new();
        for device in devices {
            if let Ok(name) = device.name() {
                device_names.push(name);
            }
        }

        Ok(device_names)
    }

    /// Returns whole-number samples as decimal ones, from about -1.0 to 1.0.
    fn convert_i16_to_f32(samples: &[i16]) -> Vec<f32> {
        samples
            .iter()
            .map(|&s| s as f32 / i16::MAX as f32)
            .collect()
    }

    /// Returns the samples cut to the range from -1.0 to 1.0. They should be in it
    /// already, and this makes sure.
    fn normalize_f32(samples: &[f32]) -> Vec<f32> {
        samples.iter().map(|&s| s.clamp(-1.0, 1.0)).collect()
    }
}

// ============================================================================
// Public API: The VoiceInputBackend Trait
// ============================================================================

impl VoiceInputBackend for CpalAudioBackend {
    /// Starts to record from the default microphone.
    ///
    /// `on_frame` is called for every full frame, on the thread that cpal made.
    /// Returns an error if there is no microphone, or none of its settings can
    /// be used.
    fn start_capture<F>(&self, on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static,
    {
        // Get input device
        let device = self.get_input_device()?;

        // Get supported config
        let supported_configs: Vec<_> = device
            .supported_input_configs()
            .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?
            .collect();

        // Four tries, best first: f32 with the wanted channels, any f32, i16 with
        // the wanted channels, any i16. f32 needs no conversion.
        let supported_config = supported_configs
            .iter()
            .find(|c| {
                c.sample_format() == cpal::SampleFormat::F32 && c.channels() == self.config.channels
            })
            .or_else(|| {
                supported_configs
                    .iter()
                    .find(|c| c.sample_format() == cpal::SampleFormat::F32)
            })
            .or_else(|| {
                supported_configs.iter().find(|c| {
                    c.sample_format() == cpal::SampleFormat::I16
                        && c.channels() == self.config.channels
                })
            })
            .or_else(|| {
                supported_configs
                    .iter()
                    .find(|c| c.sample_format() == cpal::SampleFormat::I16)
            })
            .ok_or(VoiceInputError::HardwareFailure(
                "No supported sample format (F32 or I16) found".to_string(),
            ))?
            .with_sample_rate(cpal::SampleRate(self.config.sample_rate));

        let sample_format = supported_config.sample_format();
        let actual_channels = supported_config.channels();
        eprintln!(
            "[AUDIO] Selected sample format: {:?} at {} Hz, {} channels (requested: {})",
            sample_format, self.config.sample_rate, actual_channels, self.config.channels
        );

        let stream_config: StreamConfig = supported_config.into();

        // Prepare callback data
        let frame_size = self.config.frame_size;
        let sample_rate = self.config.sample_rate;
        let audio_buffer = Arc::clone(&self.audio_buffer);
        let on_frame = Arc::new(on_frame);

        // Called by cpal when something goes wrong while it records
        let err_fn = |err| {
            eprintln!("Audio stream error: {}", err);
        };

        // The two parts differ only in the type of the samples. Each closure owns
        // its own Arc of the buffer and of `on_frame`, because `move` takes them.
        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let audio_buffer = Arc::clone(&audio_buffer);
                let on_frame = Arc::clone(&on_frame);

                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        let normalized = Self::normalize_f32(data);

                        // Add to buffer
                        let mut buffer = audio_buffer.lock().unwrap();
                        buffer.extend_from_slice(&normalized);

                        // cpal gives any number of samples at a time. As long as there are
                        // enough for a frame, one is cut off the front.
                        while buffer.len() >= frame_size {
                            let frame_samples: Vec<f32> = buffer.drain(..frame_size).collect();

                            let frame = AudioFrame {
                                timestamp: SystemTime::now(),
                                samples: frame_samples,
                                sample_rate,
                            };

                            on_frame(frame);
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let audio_buffer = Arc::clone(&audio_buffer);
                let on_frame = Arc::clone(&on_frame);

                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        let normalized = Self::convert_i16_to_f32(data);

                        // Add to buffer
                        let mut buffer = audio_buffer.lock().unwrap();
                        buffer.extend_from_slice(&normalized);

                        // Emit frames when we have enough samples
                        while buffer.len() >= frame_size {
                            let frame_samples: Vec<f32> = buffer.drain(..frame_size).collect();

                            let frame = AudioFrame {
                                timestamp: SystemTime::now(),
                                samples: frame_samples,
                                sample_rate,
                            };

                            on_frame(frame);
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                return Err(VoiceInputError::HardwareFailure(
                    "U16 sample format not supported yet".to_string(),
                ));
            }
            _ => {
                return Err(VoiceInputError::HardwareFailure(
                    "Unsupported sample format".to_string(),
                ));
            }
        }
        .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;

        // Start the stream
        stream
            .play()
            .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;

        // Keep the stream, or it would stop at the end of this function
        *self.device.lock().unwrap() = Some(device);
        *self.stream.lock().unwrap() = Some(stream);
        *self.is_capturing.lock().unwrap() = true;

        Ok(())
    }

    /// Stops the recording and drops what did not fill a frame. It is no error
    /// if nothing was recording.
    fn stop_capture(&self) -> Result<(), VoiceInputError> {
        // Stop the stream
        if let Some(stream) = self.stream.lock().unwrap().take() {
            stream
                .pause()
                .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;
        }

        // Clear device
        *self.device.lock().unwrap() = None;

        // Clear buffer
        self.audio_buffer.lock().unwrap().clear();

        // Mark as not capturing
        *self.is_capturing.lock().unwrap() = false;

        Ok(())
    }

    /// Returns true from a successful start until the stop.
    fn is_capturing(&self) -> bool {
        *self.is_capturing.lock().unwrap()
    }
}

// ============================================================================
// Public API: Looking at the Microphones
// ============================================================================

/// Prints every microphone with its settings, and which one is the default.
/// Returns an error if the system does not list them.
pub fn list_audio_devices() -> Result<(), VoiceInputError> {
    let host = cpal::default_host();

    println!("Available audio input devices:");
    println!("================================================");

    let devices = host
        .input_devices()
        .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;

    for (i, device) in devices.enumerate() {
        let name = device
            .name()
            .unwrap_or_else(|_| "Unknown Device".to_string());

        println!("  {}. {}", i + 1, name);

        // Show supported configurations
        if let Ok(configs) = device.supported_input_configs() {
            for config in configs {
                println!(
                    "     - {} channels, {}-{} Hz",
                    config.channels(),
                    config.min_sample_rate().0,
                    config.max_sample_rate().0
                );
            }
        }
    }

    println!("================================================");

    // Show default device
    if let Some(device) = host.default_input_device() {
        let name = device.name().unwrap_or_else(|_| "Unknown".to_string());
        println!("\n[OK] Default input device: {}", name);
    }

    Ok(())
}

// END OF FILE
