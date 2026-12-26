use serde::{Deserialize, Serialize};

use crate::config::{AudioSettings, TransmissionMode};
use crate::error::{EmumbleError, Result};
use crate::ids::UserKey;

const BP_SCALE: f32 = 10_000.0;
const CENTI_DB_MIN: f32 = -96.0;
const CENTI_DB_MAX: f32 = 0.0;
const DEFAULT_DBFS_CENTI: i16 = -9_600;

/// Quantizes a normalized linear level `0.0..=1.0` to basis points `0..=10_000`.
pub(crate) fn linear_to_bp(level: f32) -> u16 {
    if !level.is_finite() || level <= 0.0 {
        return 0;
    }
    (level.clamp(0.0, 1.0) * BP_SCALE).round() as u16
}

fn bp_to_linear(bp: u16) -> f32 {
    f32::from(bp.min(10_000)) / BP_SCALE
}

fn rms_to_dbfs_centi(rms: f32) -> i16 {
    let clamped_rms = if rms.is_finite() { rms.max(1e-6) } else { 1e-6 };
    let dbfs = (20.0 * clamped_rms.log10()).clamp(CENTI_DB_MIN, CENTI_DB_MAX);
    (dbfs * 100.0).round() as i16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioDeviceDirectionDto {
    Input,
    Output,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioDeviceDto {
    pub id: String,
    pub name: String,
    pub direction: AudioDeviceDirectionDto,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioMeterDto {
    pub input_rms_bp: u16,
    pub input_peak_bp: u16,
    pub output_rms_bp: u16,
    pub output_peak_bp: u16,
    pub input_dbfs_centi: i16,
    pub transmitting: bool,
    pub vad_open: bool,
    pub ptt_active: bool,
    pub limiter_engaged: bool,
}

impl Default for AudioMeterDto {
    fn default() -> Self {
        Self {
            input_rms_bp: 0,
            input_peak_bp: 0,
            output_rms_bp: 0,
            output_peak_bp: 0,
            input_dbfs_centi: DEFAULT_DBFS_CENTI,
            transmitting: false,
            vad_open: false,
            ptt_active: false,
            limiter_engaged: false,
        }
    }
}

impl AudioMeterDto {
    #[allow(clippy::too_many_arguments)]
    pub fn from_linear(
        input_rms: f32,
        input_peak: f32,
        output_rms: f32,
        output_peak: f32,
        transmitting: bool,
        vad_open: bool,
        ptt_active: bool,
        limiter_engaged: bool,
    ) -> Self {
        Self {
            input_rms_bp: linear_to_bp(input_rms),
            input_peak_bp: linear_to_bp(input_peak),
            output_rms_bp: linear_to_bp(output_rms),
            output_peak_bp: linear_to_bp(output_peak),
            input_dbfs_centi: rms_to_dbfs_centi(input_rms),
            transmitting,
            vad_open,
            ptt_active,
            limiter_engaged,
        }
    }

    pub fn input_rms(&self) -> f32 {
        bp_to_linear(self.input_rms_bp)
    }

    pub fn input_peak(&self) -> f32 {
        bp_to_linear(self.input_peak_bp)
    }

    pub fn output_rms(&self) -> f32 {
        bp_to_linear(self.output_rms_bp)
    }

    pub fn output_peak(&self) -> f32 {
        bp_to_linear(self.output_peak_bp)
    }

    pub fn input_dbfs(&self) -> f32 {
        f32::from(self.input_dbfs_centi.clamp(DEFAULT_DBFS_CENTI, 0)) / 100.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpeakerLevelDto {
    pub user: UserKey,
    pub gain_millis: u16,
    pub muted: bool,
    pub speaking: bool,
    pub rms_bp: u16,
    pub peak_bp: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioMixerTelemetryDto {
    pub master_gain_millis: u16,
    pub self_muted: bool,
    pub self_deafened: bool,
    pub limiter_engaged: bool,
    pub speakers: Vec<SpeakerLevelDto>,
}

impl Default for AudioMixerTelemetryDto {
    fn default() -> Self {
        Self {
            master_gain_millis: 1_000,
            self_muted: false,
            self_deafened: false,
            limiter_engaged: false,
            speakers: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "status", content = "payload", rename_all = "snake_case")]
pub enum PttRegistrationStatusDto {
    #[default]
    Unbound,
    PendingPortal {
        shortcut: String,
    },
    Active {
        shortcut: String,
        global: bool,
    },
    PortalUnsupported {
        shortcut: String,
        reason: String,
    },
    PortalDenied {
        shortcut: String,
        reason: String,
    },
    Error {
        shortcut: String,
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioEngineHealthDto {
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSettingsUpdateDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_device_id: Option<String>,
    pub transmission_mode: TransmissionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ptt_shortcut: Option<String>,
    pub ptt_release_delay_ms: u32,
    pub vad_threshold_centi_db: i16,
    pub vad_attack_ms: u32,
    pub vad_hold_ms: u32,
    pub aec_enabled: bool,
    pub noise_suppression_enabled: bool,
    pub agc_enabled: bool,
    pub master_output_gain_millis: u16,
    pub opus_bitrate_bps: u32,
    pub opus_frame_ms: u16,
    pub opus_vbr: bool,
}

impl Default for AudioSettingsUpdateDto {
    fn default() -> Self {
        let def = AudioSettings::default();
        Self {
            input_device_id: def.input_device_id,
            output_device_id: def.output_device_id,
            transmission_mode: def.transmission_mode,
            ptt_shortcut: def.ptt_shortcut,
            ptt_release_delay_ms: def.ptt_release_delay_ms,
            vad_threshold_centi_db: (def.vad_threshold_db * 100.0).round() as i16,
            vad_attack_ms: def.vad_attack_ms,
            vad_hold_ms: def.vad_hold_ms,
            aec_enabled: def.aec_enabled,
            noise_suppression_enabled: def.noise_suppression_enabled,
            agc_enabled: def.agc_enabled,
            master_output_gain_millis: (def.master_output_gain * 1000.0).round() as u16,
            opus_bitrate_bps: def.opus_bitrate_bps,
            opus_frame_ms: def.opus_frame_ms,
            opus_vbr: def.opus_vbr,
        }
    }
}

impl TryFrom<&AudioSettings> for AudioSettingsUpdateDto {
    type Error = EmumbleError;

    fn try_from(settings: &AudioSettings) -> Result<Self> {
        settings.validate()?;
        Ok(Self {
            input_device_id: settings.input_device_id.clone(),
            output_device_id: settings.output_device_id.clone(),
            transmission_mode: settings.transmission_mode,
            ptt_shortcut: settings.ptt_shortcut.clone(),
            ptt_release_delay_ms: settings.ptt_release_delay_ms,
            vad_threshold_centi_db: (settings.vad_threshold_db * 100.0).round() as i16,
            vad_attack_ms: settings.vad_attack_ms,
            vad_hold_ms: settings.vad_hold_ms,
            aec_enabled: settings.aec_enabled,
            noise_suppression_enabled: settings.noise_suppression_enabled,
            agc_enabled: settings.agc_enabled,
            master_output_gain_millis: (settings.master_output_gain * 1000.0).round() as u16,
            opus_bitrate_bps: settings.opus_bitrate_bps,
            opus_frame_ms: settings.opus_frame_ms,
            opus_vbr: settings.opus_vbr,
        })
    }
}

impl AudioSettingsUpdateDto {
    pub fn to_audio_settings(&self) -> Result<AudioSettings> {
        let settings = AudioSettings {
            input_device_id: self.input_device_id.clone(),
            output_device_id: self.output_device_id.clone(),
            transmission_mode: self.transmission_mode,
            ptt_shortcut: self.ptt_shortcut.clone(),
            ptt_release_delay_ms: self.ptt_release_delay_ms,
            vad_threshold_db: f32::from(self.vad_threshold_centi_db) / 100.0,
            vad_attack_ms: self.vad_attack_ms,
            vad_hold_ms: self.vad_hold_ms,
            aec_enabled: self.aec_enabled,
            noise_suppression_enabled: self.noise_suppression_enabled,
            agc_enabled: self.agc_enabled,
            master_output_gain: f32::from(self.master_output_gain_millis) / 1000.0,
            opus_bitrate_bps: self.opus_bitrate_bps,
            opus_frame_ms: self.opus_frame_ms,
            opus_vbr: self.opus_vbr,
        };
        settings.validate()?;
        Ok(settings)
    }
}
