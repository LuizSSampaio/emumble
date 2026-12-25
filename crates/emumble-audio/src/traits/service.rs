//! Multi-speaker mixer snapshots, level metering, and the [`AudioEngine`] trait.

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use super::stream::{
    AudioCaptureStatus, AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngineState,
    AudioPlaybackStatus, AudioStreamConfig,
};
use super::validation::{AudioError, DEFAULT_GAIN, validate_gain};
use crate::platform::AudioPlatformInfo;

/// Desired local mixer gain and mute override for a single participant.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerParticipantGain {
    pub user: UserKey,
    pub gain: f32,
    pub muted: bool,
}

impl MixerParticipantGain {
    /// Constructs a validated participant mixer setting, normalizing `-0.0` gain to `+0.0`.
    pub fn new(user: UserKey, gain: f32, muted: bool) -> Result<Self, AudioError> {
        let gain = validate_gain(gain)?;
        Ok(Self { user, gain, muted })
    }

    /// Validates that `gain` is finite and within `0.0..=2.0`.
    pub fn validate(&self) -> Result<(), AudioError> {
        let _ = validate_gain(self.gain)?;
        Ok(())
    }
}

/// Read-only per-participant mixer channel telemetry.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerChannelState {
    pub user: UserKey,
    pub gain: f32,
    pub muted: bool,
    pub speaking: bool,
    pub rms: f32,
    pub peak: f32,
}

/// Snapshot of the multi-speaker output mixer state.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMixerSnapshot {
    pub master_gain: f32,
    pub self_muted: bool,
    pub self_deafened: bool,
    pub limiter_engaged: bool,
    pub channels: Vec<MixerChannelState>,
}

impl Default for AudioMixerSnapshot {
    fn default() -> Self {
        Self {
            master_gain: DEFAULT_GAIN,
            self_muted: false,
            self_deafened: false,
            limiter_engaged: false,
            channels: Vec::new(),
        }
    }
}

/// Real-time input/output level meter snapshot for UI display.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioMeterSnapshot {
    pub input_rms: f32,
    pub input_peak: f32,
    pub output_rms: f32,
    pub output_peak: f32,
    pub transmitting: bool,
}

/// Dyn-compatible boundary for cross-platform audio I/O, mixing, DSP, and metering.
pub trait AudioEngine: Send + Sync {
    /// Lists available audio devices for the requested direction.
    fn list_devices(&self, direction: AudioDirection)
    -> Result<Vec<AudioDeviceInfo>, EmumbleError>;

    /// Returns the latest input/output RMS and peak level snapshot.
    fn meter_snapshot(&self) -> AudioMeterSnapshot;

    /// Updates local self-mute state.
    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError>;

    /// Updates local self-deafen state.
    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError>;

    /// Returns the current lifecycle state of the engine.
    fn engine_state(&self) -> AudioEngineState;

    /// Returns the current capture stream status snapshot.
    fn capture_status(&self) -> AudioCaptureStatus;

    /// Returns the current playback stream status snapshot.
    fn playback_status(&self) -> AudioPlaybackStatus;

    /// Returns the latest multi-speaker mixer snapshot.
    fn mixer_snapshot(&self) -> AudioMixerSnapshot;

    /// Sets the master output gain multiplier within `0.0..=2.0`.
    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError>;

    /// Sets a participant's local mixer gain multiplier within `0.0..=2.0`.
    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError>;

    /// Sets a participant's local mute state.
    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError>;

    /// Updates the push-to-talk key hold state.
    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError>;

    /// Applies updated voice DSP and transmission gating parameters.
    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError>;

    /// Starts microphone capture using the supplied stream configuration.
    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Stops any active microphone capture stream.
    fn stop_capture(&self) -> Result<(), EmumbleError>;

    /// Starts audio playback using the supplied stream configuration.
    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Stops any active audio playback stream.
    fn stop_playback(&self) -> Result<(), EmumbleError>;

    /// Returns metadata describing the active platform audio backend seam.
    fn backend_info(&self) -> AudioPlatformInfo;
}
