use super::{
    AudioSettings, MAX_MASTER_OUTPUT_GAIN, MAX_OPUS_BITRATE_BPS, MAX_PTT_RELEASE_DELAY_MS,
    MAX_VAD_ATTACK_MS, MAX_VAD_HOLD_MS, MAX_VAD_THRESHOLD_DB, MIN_MASTER_OUTPUT_GAIN,
    MIN_OPUS_BITRATE_BPS, MIN_VAD_THRESHOLD_DB, SUPPORTED_OPUS_FRAME_MS,
};
use crate::error::{EmumbleError, Result};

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

fn validate_optional_audio_text(field: &str, value: Option<&str>) -> Result<()> {
    if let Some(s) = value {
        if s.chars().any(char::is_control) {
            return Err(EmumbleError::validation(format!(
                "{field} cannot contain control characters"
            )));
        }
        if s.trim().is_empty() {
            return Err(EmumbleError::validation(format!(
                "{field} cannot be empty or whitespace-only when set"
            )));
        }
    }
    Ok(())
}

impl AudioSettings {
    /// Validates all device IDs, shortcuts, finite float bounds, timing limits,
    /// and supported Opus presets.
    pub fn validate(&self) -> Result<()> {
        validate_optional_audio_text("input_device_id", self.input_device_id.as_deref())?;
        validate_optional_audio_text("output_device_id", self.output_device_id.as_deref())?;
        validate_optional_audio_text("ptt_shortcut", self.ptt_shortcut.as_deref())?;

        if self.ptt_release_delay_ms > MAX_PTT_RELEASE_DELAY_MS {
            return Err(EmumbleError::validation(format!(
                "ptt_release_delay_ms must be <= {MAX_PTT_RELEASE_DELAY_MS}, got {}",
                self.ptt_release_delay_ms
            )));
        }
        if !self.vad_threshold_db.is_finite() {
            return Err(EmumbleError::validation(
                "vad_threshold_db must be a finite number",
            ));
        }
        if !(MIN_VAD_THRESHOLD_DB..=MAX_VAD_THRESHOLD_DB).contains(&self.vad_threshold_db) {
            return Err(EmumbleError::validation(format!(
                "vad_threshold_db must be in {MIN_VAD_THRESHOLD_DB}..={MAX_VAD_THRESHOLD_DB}, got {}",
                self.vad_threshold_db
            )));
        }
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
        if !self.master_output_gain.is_finite() {
            return Err(EmumbleError::validation(
                "master_output_gain must be a finite number",
            ));
        }
        if !(MIN_MASTER_OUTPUT_GAIN..=MAX_MASTER_OUTPUT_GAIN).contains(&self.master_output_gain) {
            return Err(EmumbleError::validation(format!(
                "master_output_gain must be in {MIN_MASTER_OUTPUT_GAIN}..={MAX_MASTER_OUTPUT_GAIN}, got {}",
                self.master_output_gain
            )));
        }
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
        validate_optional_audio_text("input_device_id", self.input_device_id.as_deref())?;
        validate_optional_audio_text("output_device_id", self.output_device_id.as_deref())?;
        validate_optional_audio_text("ptt_shortcut", self.ptt_shortcut.as_deref())?;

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
