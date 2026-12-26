//! Pure DTO conversions between `emumble_audio` snapshots and `emumble_core` events.

use emumble_audio::{
    AudioDeviceDirection, AudioDeviceInfo, AudioDspParams, AudioEngine, AudioEngineHealth,
    AudioEngineState, AudioMixerSnapshot, AudioTransmissionMode,
};
use emumble_core::config::{AudioSettings, TransmissionMode};
use emumble_core::{
    AudioDeviceDirectionDto, AudioDeviceDto, AudioEngineHealthDto, AudioMixerTelemetryDto,
    SpeakerLevelDto,
};

pub(super) fn float_to_bp(level: f32) -> u16 {
    if !level.is_finite() || level <= 0.0 {
        return 0;
    }
    (level.clamp(0.0, 1.0) * 10_000.0).round() as u16
}

pub(super) fn gain_to_millis(gain: f32) -> u16 {
    if !gain.is_finite() || gain < 0.0 {
        return 1_000;
    }
    (gain.clamp(0.0, 2.0) * 1_000.0).round() as u16
}

/// Converts persisted [`AudioSettings`] into real-time [`AudioDspParams`].
pub fn audio_settings_to_dsp_params(settings: &AudioSettings) -> AudioDspParams {
    AudioDspParams {
        aec_enabled: settings.aec_enabled,
        noise_suppression_enabled: settings.noise_suppression_enabled,
        agc_enabled: settings.agc_enabled,
        transmission_mode: match settings.transmission_mode {
            TransmissionMode::PushToTalk => AudioTransmissionMode::PushToTalk,
            TransmissionMode::Vad => AudioTransmissionMode::VoiceActivity,
            TransmissionMode::Continuous => AudioTransmissionMode::Continuous,
        },
        vad_threshold_db: settings.vad_threshold_db,
        vad_attack_ms: settings.vad_attack_ms,
        vad_hold_ms: settings.vad_hold_ms,
        ptt_release_delay_ms: settings.ptt_release_delay_ms,
    }
}

/// Converts an `emumble-audio` [`AudioDeviceInfo`] into a UI-safe [`AudioDeviceDto`].
pub fn device_info_to_dto(info: AudioDeviceInfo) -> AudioDeviceDto {
    AudioDeviceDto {
        id: info.id,
        name: info.name,
        direction: match info.direction {
            AudioDeviceDirection::Input => AudioDeviceDirectionDto::Input,
            AudioDeviceDirection::Output => AudioDeviceDirectionDto::Output,
        },
        is_default: info.is_default,
        sample_rate_hz: info.sample_rate_hz,
        channels: info.channels,
    }
}

/// Converts an [`AudioEngineHealth`] snapshot into an [`AudioEngineHealthDto`].
pub fn health_to_dto(health: AudioEngineHealth) -> AudioEngineHealthDto {
    AudioEngineHealthDto {
        running: health.running,
        degraded: health.degraded,
        active_input_device: health.active_input_device,
        active_output_device: health.active_output_device,
        capture_active: health.capture_active,
        playback_active: health.playback_active,
        underrun_count: health.underrun_count,
        overrun_count: health.overrun_count,
        last_error: health.last_error,
    }
}

/// Converts an [`AudioMixerSnapshot`] into an [`AudioMixerTelemetryDto`].
pub fn mixer_to_dto(snap: AudioMixerSnapshot) -> AudioMixerTelemetryDto {
    let speakers = snap
        .channels
        .into_iter()
        .map(|ch| SpeakerLevelDto {
            user: ch.user,
            gain_millis: gain_to_millis(ch.gain),
            muted: ch.muted,
            speaking: ch.speaking,
            rms_bp: float_to_bp(ch.rms),
            peak_bp: float_to_bp(ch.peak),
        })
        .collect();
    AudioMixerTelemetryDto {
        master_gain_millis: gain_to_millis(snap.master_gain),
        self_muted: snap.self_muted,
        self_deafened: snap.self_deafened,
        limiter_engaged: snap.limiter_engaged,
        speakers,
    }
}

/// Builds a [`AudioEngineHealthDto`] directly from an [`AudioEngine`] trait object.
pub fn snapshot_engine_health(engine: &dyn AudioEngine) -> AudioEngineHealthDto {
    let state = engine.engine_state();
    let cap = engine.capture_status();
    let pb = engine.playback_status();
    AudioEngineHealthDto {
        running: matches!(
            state,
            AudioEngineState::Running | AudioEngineState::Degraded
        ),
        degraded: state == AudioEngineState::Degraded,
        active_input_device: cap.device_id,
        active_output_device: pb.device_id,
        capture_active: cap.active,
        playback_active: pb.active,
        underrun_count: cap.underrun_count + pb.underrun_count,
        overrun_count: cap.overrun_count,
        last_error: None,
    }
}
