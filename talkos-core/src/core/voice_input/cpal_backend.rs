// ============================================================================
// File: talkos-core/src/core/voice_input/cpal_backend.rs
// Module: CPAL Audio Capture Backend
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This implements the VoiceInputBackend trait using the `cpal` library for
// cross-platform audio capture. CPAL works on:
//   - Linux (ALSA, PulseAudio, JACK)
//   - Windows (WASAPI)
//   - macOS (CoreAudio)
//
// This allows TalkOS to capture microphone input on all major platforms.
// ============================================================================

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, Host, Stream, StreamConfig};

use super::{AudioFrame, VoiceInputBackend, VoiceInputError};

// ----------------------------------------------------------------------------
// Configuration
// ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CpalConfig {
    /// Preferred sample rate (Hz) - common values: 16000, 44100, 48000
    /// Whisper.cpp prefers 16kHz
    pub sample_rate: u32,
    
    /// Number of channels (1 = mono, 2 = stereo)
    /// Speech recognition typically uses mono
    pub channels: u16,
    
    /// Buffer size for each audio frame (in samples)
    /// Smaller = lower latency, more CPU
    /// Larger = higher latency, less CPU
    pub frame_size: usize,
}

impl Default for CpalConfig {
    fn default() -> Self {
        Self {
            sample_rate: 16000,  // Whisper-friendly
            channels: 1,          // Mono for speech
            frame_size: 480,      // 30ms at 16kHz
        }
    }
}

// ----------------------------------------------------------------------------
// CPAL Audio Backend
// ----------------------------------------------------------------------------

pub struct CpalAudioBackend {
    config: CpalConfig,
    host: Host,
    device: Arc<Mutex<Option<Device>>>,
    stream: Arc<Mutex<Option<Stream>>>,
    is_capturing: Arc<Mutex<bool>>,
    audio_buffer: Arc<Mutex<Vec<f32>>>,
}

impl CpalAudioBackend {
    /// Create a new CPAL audio backend with the given configuration
    pub fn new(config: CpalConfig) -> Result<Self, VoiceInputError> {
        let host = cpal::default_host();
        
        Ok(Self {
            config,
            host,
            device: Arc::new(Mutex::new(None)),
            stream: Arc::new(Mutex::new(None)),
            is_capturing: Arc::new(Mutex::new(false)),
            audio_buffer: Arc::new(Mutex::new(Vec::new())),
        })
    }
    
    /// Create with default configuration
    pub fn with_defaults() -> Result<Self, VoiceInputError> {
        Self::new(CpalConfig::default())
    }
    
    /// Get the default input device
    fn get_input_device(&self) -> Result<Device, VoiceInputError> {
        self.host
            .default_input_device()
            .ok_or(VoiceInputError::DeviceUnavailable)
    }
    
    /// List all available input devices
    pub fn list_input_devices(&self) -> Result<Vec<String>, VoiceInputError> {
        let devices = self.host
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
    
    /// Convert samples from i16 to f32 normalized (-1.0 to 1.0)
    fn convert_i16_to_f32(samples: &[i16]) -> Vec<f32> {
        samples
            .iter()
            .map(|&s| s as f32 / i16::MAX as f32)
            .collect()
    }
    
    /// Normalize f32 samples to ensure they're in the range [-1.0, 1.0]
    /// CPAL on Linux provides f32 samples that should already be normalized,
    /// but we ensure proper clamping to prevent clipping/distortion
    fn normalize_f32(samples: &[f32]) -> Vec<f32> {
        samples
            .iter()
            .map(|&s| s.clamp(-1.0, 1.0))
            .collect()
    }
}

impl VoiceInputBackend for CpalAudioBackend {
    fn start_capture<F>(&self, on_frame: F) -> Result<(), VoiceInputError>
    where
        F: Fn(AudioFrame) + Send + Sync + 'static,
    {
        // Get input device
        let device = self.get_input_device()?;
        
        // Get supported config
        let mut supported_configs: Vec<_> = device
            .supported_input_configs()
            .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?
            .collect();

        // Prefer F32 format on Linux for better quality, fallback to I16
        // F32 samples are already normalized and don't need conversion
        let supported_config = supported_configs
            .iter()
            .find(|c| {
                c.sample_format() == cpal::SampleFormat::F32 
                && c.channels() == self.config.channels
            })
            .or_else(|| {
                supported_configs.iter().find(|c| {
                    c.sample_format() == cpal::SampleFormat::F32
                })
            })
            .or_else(|| {
                supported_configs.iter().find(|c| {
                    c.sample_format() == cpal::SampleFormat::I16
                    && c.channels() == self.config.channels
                })
            })
            .or_else(|| {
                supported_configs.iter().find(|c| {
                    c.sample_format() == cpal::SampleFormat::I16
                })
            })
            .ok_or(VoiceInputError::HardwareFailure("No supported sample format (F32 or I16) found".to_string()))?
            .with_sample_rate(cpal::SampleRate(self.config.sample_rate));
        
        let sample_format = supported_config.sample_format();
        let actual_channels = supported_config.channels();
        eprintln!("[AUDIO] Selected sample format: {:?} at {} Hz, {} channels (requested: {})", 
                 sample_format, self.config.sample_rate, actual_channels, self.config.channels);
        
        let stream_config: StreamConfig = supported_config.into();
        
        // Prepare callback data
        let frame_size = self.config.frame_size;
        let sample_rate = self.config.sample_rate;
        let audio_buffer = Arc::clone(&self.audio_buffer);
        let on_frame = Arc::new(on_frame);
        
        // Error callback
        let err_fn = |err| {
            eprintln!("Audio stream error: {}", err);
        };
        
        // Build the input stream based on sample format
        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let audio_buffer = Arc::clone(&audio_buffer);
                let on_frame = Arc::clone(&on_frame);
                
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        // Debug: log sample range for first few callbacks
                        static mut CALLBACK_COUNT: usize = 0;
                        unsafe {
                            if CALLBACK_COUNT < 3 {
                                let min = data.iter().fold(f32::INFINITY, |a, &b| a.min(b));
                                let max = data.iter().fold(f32::NEG_INFINITY, |a, &b| a.max(b));
                                eprintln!("[AUDIO DEBUG] Callback {}: {} samples, range [{:.6}, {:.6}]", 
                                         CALLBACK_COUNT, data.len(), min, max);
                                CALLBACK_COUNT += 1;
                            }
                        }
                        
                        let normalized = Self::normalize_f32(data);
                        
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
                    "U16 sample format not supported yet".to_string()
                ));
            }
            _ => {
                return Err(VoiceInputError::HardwareFailure(
                    "Unsupported sample format".to_string()
                ));
            }
        }
        .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;
        
        // Start the stream
        stream
            .play()
            .map_err(|e| VoiceInputError::HardwareFailure(e.to_string()))?;
        
        // Store device and stream
        *self.device.lock().unwrap() = Some(device);
        *self.stream.lock().unwrap() = Some(stream);
        *self.is_capturing.lock().unwrap() = true;
        
        Ok(())
    }
    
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
    
    fn is_capturing(&self) -> bool {
        *self.is_capturing.lock().unwrap()
    }
}

// ============================================================================
// Helper Functions
// ============================================================================

/// List all available audio input devices on the system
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
                println!("     - {} channels, {}-{} Hz",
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
        let name = device
            .name()
            .unwrap_or_else(|_| "Unknown".to_string());
        println!("\n[OK] Default input device: {}", name);
    }
    
    Ok(())
}

// ============================================================================
// END OF FILE
// ============================================================================