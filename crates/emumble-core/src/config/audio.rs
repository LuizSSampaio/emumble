#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::config::validation::validate_optional_control_free_text;
use crate::error::{EmumbleError, Result};

pub const MIN_MASTER_OUTPUT_GAIN: f32 = 0.0;
pub const MAX_MASTER_OUTPUT_GAIN: f32 = 2.0;
pub const DEFAULT_MASTER_OUTPUT_GAIN: f32 = 1.0;

pub const DEFAULT_PTT_RELEASE_DELAY_MS: u32 = 150;
pub const MAX_PTT_RELEASE_DELAY_MS: u32 = 5_000;

pub const MIN_VAD_THRESHOLD_DB: f32 = -96.0;
pub const MAX_VAD_THRESHOLD_DB: f32 = 0.0;
pub const DEFAULT_VAD_THRESHOLD_DB: f32 = -40.0;

pub const DEFAULT_VAD_ATTACK_MS: u32 = 20;
pub const MAX_VAD_ATTACK_MS: u32 = 500;

pub const DEFAULT_VAD_HOLD_MS: u32 = 250;
pub const MAX_VAD_HOLD_MS: u32 = 5_000;

pub const MIN_OPUS_BITRATE_BPS: u32 = 6_000;
pub const MAX_OPUS_BITRATE_BPS: u32 = 192_000;
pub const DEFAULT_OPUS_BITRATE_BPS: u32 = 40_000;

pub const DEFAULT_OPUS_FRAME_MS: u16 = 20;
pub const SUPPORTED_OPUS_FRAME_MS: [u16; 2] = [10, 20];

/// Validates and clamps a finite master output gain into `0.0..=2.0`.
///
/// Rejects `NaN`, `+inf`, and `-inf` with [`EmumbleError::Validation`].
pub fn clamp_master_output_gain(gain: f32) -> Result<f32> {
    if !gain.is_finite() {
        return Err(EmumbleError::validation(
            "master_output_gain must be a finite number",
        ));
    }
    Ok(gain.clamp(MIN_MASTER_OUTPUT_GAIN, MAX_MASTER_OUTPUT_GAIN))
}

/// Microphone transmission activation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransmissionMode {
    #[default]
    PushToTalk,
    Vad,
    Continuous,
}

/// Persisted audio device, transmission, DSP, and Opus encoding settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawAudioSettings")]
pub struct AudioSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_device_id: Option<String>,
    pub transmission_mode: TransmissionMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ptt_shortcut: Option<String>,
    pub ptt_release_delay_ms: u32,
    pub vad_threshold_db: f32,
    pub vad_attack_ms: u32,
    pub vad_hold_ms: u32,
    pub aec_enabled: bool,
    pub noise_suppression_enabled: bool,
    pub agc_enabled: bool,
    pub master_output_gain: f32,
    pub opus_bitrate_bps: u32,
    pub opus_frame_ms: u16,
    pub opus_vbr: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            input_device_id: None,
            output_device_id: None,
            transmission_mode: TransmissionMode::default(),
            ptt_shortcut: None,
            ptt_release_delay_ms: DEFAULT_PTT_RELEASE_DELAY_MS,
            vad_threshold_db: DEFAULT_VAD_THRESHOLD_DB,
            vad_attack_ms: DEFAULT_VAD_ATTACK_MS,
            vad_hold_ms: DEFAULT_VAD_HOLD_MS,
            aec_enabled: true,
            noise_suppression_enabled: true,
            agc_enabled: true,
            master_output_gain: DEFAULT_MASTER_OUTPUT_GAIN,
            opus_bitrate_bps: DEFAULT_OPUS_BITRATE_BPS,
            opus_frame_ms: DEFAULT_OPUS_FRAME_MS,
            opus_vbr: true,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct RawAudioSettings {
    input_device_id: Option<String>,
    output_device_id: Option<String>,
    transmission_mode: TransmissionMode,
    ptt_shortcut: Option<String>,
    ptt_release_delay_ms: u32,
    vad_threshold_db: f32,
    vad_attack_ms: u32,
    vad_hold_ms: u32,
    aec_enabled: bool,
    noise_suppression_enabled: bool,
    agc_enabled: bool,
    master_output_gain: f32,
    opus_bitrate_bps: u32,
    opus_frame_ms: u16,
    opus_vbr: bool,
}

impl Default for RawAudioSettings {
    fn default() -> Self {
        let d = AudioSettings::default();
        Self {
            input_device_id: d.input_device_id,
            output_device_id: d.output_device_id,
            transmission_mode: d.transmission_mode,
            ptt_shortcut: d.ptt_shortcut,
            ptt_release_delay_ms: d.ptt_release_delay_ms,
            vad_threshold_db: d.vad_threshold_db,
            vad_attack_ms: d.vad_attack_ms,
            vad_hold_ms: d.vad_hold_ms,
            aec_enabled: d.aec_enabled,
            noise_suppression_enabled: d.noise_suppression_enabled,
            agc_enabled: d.agc_enabled,
            master_output_gain: d.master_output_gain,
            opus_bitrate_bps: d.opus_bitrate_bps,
            opus_frame_ms: d.opus_frame_ms,
            opus_vbr: d.opus_vbr,
        }
    }
}

impl TryFrom<RawAudioSettings> for AudioSettings {
    type Error = EmumbleError;

    fn try_from(raw: RawAudioSettings) -> Result<Self> {
        let settings = Self {
            input_device_id: raw.input_device_id,
            output_device_id: raw.output_device_id,
            transmission_mode: raw.transmission_mode,
            ptt_shortcut: raw.ptt_shortcut,
            ptt_release_delay_ms: raw.ptt_release_delay_ms,
            vad_threshold_db: raw.vad_threshold_db,
            vad_attack_ms: raw.vad_attack_ms,
            vad_hold_ms: raw.vad_hold_ms,
            aec_enabled: raw.aec_enabled,
            noise_suppression_enabled: raw.noise_suppression_enabled,
            agc_enabled: raw.agc_enabled,
            master_output_gain: raw.master_output_gain,
            opus_bitrate_bps: raw.opus_bitrate_bps,
            opus_frame_ms: raw.opus_frame_ms,
            opus_vbr: raw.opus_vbr,
        };
        settings.validate()?;
        Ok(settings)
    }
}

fn validate_optional_texts(settings: &AudioSettings) -> Result<()> {
    validate_optional_control_free_text("input_device_id", settings.input_device_id.as_deref())?;
    validate_optional_control_free_text("output_device_id", settings.output_device_id.as_deref())?;
    validate_optional_control_free_text("ptt_shortcut", settings.ptt_shortcut.as_deref())
}

fn validate_finite_range(field: &str, value: f32, min: f32, max: f32) -> Result<()> {
    if !value.is_finite() {
        return Err(EmumbleError::validation(format!(
            "{field} must be a finite number"
        )));
    }
    if !(min..=max).contains(&value) {
        return Err(EmumbleError::validation(format!(
            "{field} must be in {min}..={max}, got {value}"
        )));
    }
    Ok(())
}

impl AudioSettings {
    /// Validates all device IDs, shortcuts, finite float bounds, timing limits,
    /// and supported Opus presets.
    pub fn validate(&self) -> Result<()> {
        validate_optional_texts(self)?;

        if self.ptt_release_delay_ms > MAX_PTT_RELEASE_DELAY_MS {
            return Err(EmumbleError::validation(format!(
                "ptt_release_delay_ms must be <= {MAX_PTT_RELEASE_DELAY_MS}, got {}",
                self.ptt_release_delay_ms
            )));
        }
        validate_finite_range(
            "vad_threshold_db",
            self.vad_threshold_db,
            MIN_VAD_THRESHOLD_DB,
            MAX_VAD_THRESHOLD_DB,
        )?;
        if self.vad_attack_ms > MAX_VAD_ATTACK_MS {
            return Err(EmumbleError::validation(format!(
                "vad_attack_ms must be <= {MAX_VAD_ATTACK_MS}, got {}",
                self.vad_attack_ms
            )));
        }
        if self.vad_hold_ms > MAX_VAD_HOLD_MS {
            return Err(EmumbleError::validation(format!(
                "vad_hold_ms must be <= {MAX_VAD_HOLD_MS}, got {}",
                self.vad_hold_ms
            )));
        }
        validate_finite_range(
            "master_output_gain",
            self.master_output_gain,
            MIN_MASTER_OUTPUT_GAIN,
            MAX_MASTER_OUTPUT_GAIN,
        )?;
        if !(MIN_OPUS_BITRATE_BPS..=MAX_OPUS_BITRATE_BPS).contains(&self.opus_bitrate_bps) {
            return Err(EmumbleError::validation(format!(
                "opus_bitrate_bps must be in {MIN_OPUS_BITRATE_BPS}..={MAX_OPUS_BITRATE_BPS}, got {}",
                self.opus_bitrate_bps
            )));
        }
        if !SUPPORTED_OPUS_FRAME_MS.contains(&self.opus_frame_ms) {
            return Err(EmumbleError::validation(format!(
                "opus_frame_ms must be one of {SUPPORTED_OPUS_FRAME_MS:?}, got {}",
                self.opus_frame_ms
            )));
        }
        Ok(())
    }

    /// Returns a copy with finite numeric fields clamped into valid ranges.
    ///
    /// Still rejects non-finite floats (`NaN`, `±inf`), unsupported `opus_frame_ms`,
    /// and invalid optional text fields.
    pub fn clamped(&self) -> Result<Self> {
        validate_optional_texts(self)?;

        if !self.vad_threshold_db.is_finite() {
            return Err(EmumbleError::validation(
                "vad_threshold_db must be a finite number",
            ));
        }
        if !SUPPORTED_OPUS_FRAME_MS.contains(&self.opus_frame_ms) {
            return Err(EmumbleError::validation(format!(
                "opus_frame_ms must be one of {SUPPORTED_OPUS_FRAME_MS:?}, got {}",
                self.opus_frame_ms
            )));
        }

        let out = Self {
            input_device_id: self.input_device_id.clone(),
            output_device_id: self.output_device_id.clone(),
            transmission_mode: self.transmission_mode,
            ptt_shortcut: self.ptt_shortcut.clone(),
            ptt_release_delay_ms: self.ptt_release_delay_ms.min(MAX_PTT_RELEASE_DELAY_MS),
            vad_threshold_db: self
                .vad_threshold_db
                .clamp(MIN_VAD_THRESHOLD_DB, MAX_VAD_THRESHOLD_DB),
            vad_attack_ms: self.vad_attack_ms.min(MAX_VAD_ATTACK_MS),
            vad_hold_ms: self.vad_hold_ms.min(MAX_VAD_HOLD_MS),
            aec_enabled: self.aec_enabled,
            noise_suppression_enabled: self.noise_suppression_enabled,
            agc_enabled: self.agc_enabled,
            master_output_gain: clamp_master_output_gain(self.master_output_gain)?,
            opus_bitrate_bps: self
                .opus_bitrate_bps
                .clamp(MIN_OPUS_BITRATE_BPS, MAX_OPUS_BITRATE_BPS),
            opus_frame_ms: self.opus_frame_ms,
            opus_vbr: self.opus_vbr,
        };
        out.validate()?;
        Ok(out)
    }
}
