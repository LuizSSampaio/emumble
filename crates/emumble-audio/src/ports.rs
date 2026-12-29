//! Cross-domain trait ports decoupling `emumble-audio` from Mumble/VDO implementations.

use std::time::Instant;

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use crate::traits::{AudioMeterSnapshot, AudioMixerSnapshot};

/// Decoded 48 kHz PCM audio frame belonging to a single remote participant.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerAudioFrame {
    pub user: UserKey,
    pub session_id: u32,
    pub pcm_48khz: Vec<f32>,
    pub channels: u16,
}

/// Runtime health snapshot emitted by an audio engine instance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioEngineHealth {
    pub running: bool,
    pub degraded: bool,
    pub active_input_device: Option<String>,
    pub active_output_device: Option<String>,
    pub capture_active: bool,
    pub playback_active: bool,
    pub underrun_count: u64,
    pub overrun_count: u64,
    pub last_error: Option<String>,
}

/// Pull source for active decoded participant playback frames at 48 kHz.
pub trait VoicePlaybackSource: Send + Sync {
    /// Appends ready 10 ms speaker frames for the current quantum into `out`.
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, now: Instant);
}

/// Push sink for processed 48 kHz mono 10 ms microphone capture frames.
pub trait VoiceCaptureSink: Send + Sync {
    /// Delivers a processed 10 ms mono frame and its current transmission gate state.
    fn push_capture_frame(
        &self,
        pcm_48khz_mono: &[f32],
        transmitting: bool,
    ) -> Result<(), EmumbleError>;
}

/// Auxiliary stereo 48 kHz playback track (e.g., screen-share audio) mixed alongside speakers.
pub trait AuxiliaryAudioTrack: Send + Sync {
    /// Stable identifier for this auxiliary track.
    fn track_id(&self) -> &str;

    /// Linear gain multiplier applied to this track.
    fn gain(&self) -> f32;

    /// Whether this track is currently muted.
    fn is_muted(&self) -> bool;

    /// Whether this track stays audible while self-deafened (e.g. UI sound effects).
    fn audible_when_deafened(&self) -> bool {
        false
    }

    /// Pulls up to `out_interleaved.len()` interleaved stereo 48 kHz samples, returning samples written.
    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize;
}

/// Listener notified of meter, mixer, and engine health updates.
pub trait AudioTelemetryListener: Send + Sync {
    /// Called with updated input/output RMS/peak meters.
    fn on_meter(&self, meter: AudioMeterSnapshot);

    /// Called with updated multi-speaker mixer telemetry.
    fn on_mixer(&self, mixer: AudioMixerSnapshot);

    /// Called when audio engine health or stream status changes.
    fn on_health(&self, status: AudioEngineHealth);
}
