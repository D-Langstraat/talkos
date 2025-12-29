# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed
- **Build System**: Fixed cargo build errors by resolving missing dependencies (`rusqlite`, `reqwest`, `dirs`) and correcting Cargo.toml structure. Dependencies were incorrectly placed after `[target.'cfg(windows)'.dependencies]` section, causing them to not be recognized.
- **TTS Configuration**: Fixed `.env` file line endings (converted from Windows CRLF to Unix LF) to ensure environment variables load correctly on Linux. This resolved TTS defaulting to local Piper instead of OpenAI API.
- **Audio Capture (Linux)**: Fixed audio quality issues on Linux by:
  - Preferring F32 sample format over I16 for better precision
  - Implementing proper F32 normalization with clamping to [-1.0, 1.0] range
  - Adding channel configuration matching to ensure requested channel count is respected
  - Improving stereo-to-mono conversion in Whisper backend
  - Adding debug output for sample format and value ranges

### Changed
- **open_app.rs**: Refactored to remove all Windows-specific code, making it Linux/Ubuntu-only:
  - Removed all `#[cfg(target_os = "windows")]` blocks
  - Removed macOS-specific code
  - Simplified to use `nohup` for background app launching
  - Improved error messages with installation hints
- **Cargo.toml**: Reorganized dependencies to fix duplicate entries and ensure proper section ordering

### Added
- **open_app.rs**: Added new application shortcuts:
  - `brave` → launches Brave browser
  - `snap-store` / `snap store` → launches Ubuntu App Center
- **Audio Debugging**: Added debug output to CPAL backend showing:
  - Selected sample format and channel count
  - Sample value ranges in first few callbacks for troubleshooting
- **Tools Directory**: Created `tools/` directory structure for third-party binaries

### Infrastructure
- **Ollama Integration**: Verified and fixed Ollama LLM connection issues
- **Dependencies**: Added missing `mpg123` requirement documentation for OpenAI TTS playback on Linux

## Notes
- Audio capture now properly handles F32 samples from CPAL on Linux
- All Windows-specific code removed from open_app skill
- Project successfully migrated to Ubuntu/Linux development environment

