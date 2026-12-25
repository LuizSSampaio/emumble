//! Placeholder audio engine implementation used until Phase 3 backend wiring lands.

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;
use tracing::debug;

use crate::platform::{AudioPlatformInfo, current_platform_audio_info};
use crate::traits::{
    AudioCaptureStatus, AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine,
    AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot, AudioPlaybackStatus,
    AudioStreamConfig, validate_gain,
};

/// Placeholder audio engine implementation used until Phase 3 backend wiring lands.
#[derive(Debug, Default)]
pub struct StubAudioEngine;

impl StubAudioEngine {
    /// Creates a new stub audio engine.
    pub fn new() -> Self {
        Self
    }
}

impl AudioEngine for StubAudioEngine {
    fn list_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        debug!(?direction, "stub audio list_devices invoked");
        Ok(Vec::new())
    }

    fn meter_snapshot(&self) -> AudioMeterSnapshot {
        AudioMeterSnapshot::default()
    }

    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError> {
        debug!(muted, "stub audio set_self_muted invoked");
        Err(AudioError::Unimplemented("set_self_muted").into())
    }

    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError> {
        debug!(deafened, "stub audio set_self_deafened invoked");
        Err(AudioError::Unimplemented("set_self_deafened").into())
    }

    fn engine_state(&self) -> AudioEngineState {
        AudioEngineState::Stopped
    }

    fn capture_status(&self) -> AudioCaptureStatus {
        AudioCaptureStatus::default()
    }

    fn playback_status(&self) -> AudioPlaybackStatus {
        AudioPlaybackStatus::default()
    }

    fn mixer_snapshot(&self) -> AudioMixerSnapshot {
        AudioMixerSnapshot::default()
    }

    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        debug!(gain, "stub audio set_master_gain invoked");
        Err(AudioError::Unimplemented("set_master_gain").into())
    }

    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        debug!(?user, gain, "stub audio set_participant_gain invoked");
        Err(AudioError::Unimplemented("set_participant_gain").into())
    }

    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError> {
        debug!(?user, muted, "stub audio set_participant_muted invoked");
        Err(AudioError::Unimplemented("set_participant_muted").into())
    }

    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError> {
        debug!(active, "stub audio set_ptt_active invoked");
        Err(AudioError::Unimplemented("set_ptt_active").into())
    }

    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError> {
        params.validate()?;
        debug!(?params, "stub audio configure_dsp invoked");
        Err(AudioError::Unimplemented("configure_dsp").into())
    }

    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub audio start_capture invoked");
        Err(AudioError::Unimplemented("start_capture").into())
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        debug!("stub audio stop_capture invoked");
        Err(AudioError::Unimplemented("stop_capture").into())
    }

    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub audio start_playback invoked");
        Err(AudioError::Unimplemented("start_playback").into())
    }

    fn stop_playback(&self) -> Result<(), EmumbleError> {
        debug!("stub audio stop_playback invoked");
        Err(AudioError::Unimplemented("stop_playback").into())
    }

    fn backend_info(&self) -> AudioPlatformInfo {
        current_platform_audio_info()
    }
}
