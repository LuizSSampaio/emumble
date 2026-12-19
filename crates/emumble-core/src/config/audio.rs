use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

pub const MIN_MASTER_OUTPUT_GAIN: f32 = 0.0;
pub const MAX_MASTER_OUTPUT_GAIN: f32 = 2.0;
pub const DEFAULT_MASTER_OUTPUT_GAIN: f32 = 1.0;

pub const DEFAULT_PTT_RELEASE_DELAY_MS: u32 = 150;
pub const MAX_PTT_RELEASE_DELAY_MS: u32 = 5_000;

pub const MIN_VAD_THRESHOLD_DB: f32 = -96.0;
pub const MAX_VAD_THRESHOLD_DB: f32 = 0.0;
pub const DEFAULT_VAD_THRESHOLD_DB: f32 = -40.0;

pub const DEFAULT_VAD_HOLD_MS: u32 = 250;
pub const MAX_VAD_HOLD_MS: u32 = 5_000;

pub const MIN_OPUS_BITRATE_BPS: u32 = 6_000;
pub const MAX_OPUS_BITRATE_BPS: u32 = 192_000;
pub const DEFAULT_OPUS_BITRATE_BPS: u32 = 40_000;

pub const DEFAULT_OPUS_FRAME_MS: u16 = 20;
pub const SUPPORTED_OPUS_FRAME_MS: [u16; 2] = [10, 20];

/// Microphone transmission activation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransmissionMode {
    #[default]
    PushToTalk,
    Vad,
    Continuous,
}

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
    pub vad_hold_ms: u32,
    pub aec_enabled: bool,
    pub noise_suppression_enabled: bool,
    pub agc_enabled: bool,
    pub master_output_gain: f32,
    pub opus_bitrate_bps: u32,
    pub opus_frame_ms: u16,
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
            vad_hold_ms: DEFAULT_VAD_HOLD_MS,
            aec_enabled: true,
            noise_suppression_enabled: true,
            agc_enabled: true,
            master_output_gain: DEFAULT_MASTER_OUTPUT_GAIN,
            opus_bitrate_bps: DEFAULT_OPUS_BITRATE_BPS,
            opus_frame_ms: DEFAULT_OPUS_FRAME_MS,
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
    vad_hold_ms: u32,
    aec_enabled: bool,
    noise_suppression_enabled: bool,
    agc_enabled: bool,
    master_output_gain: f32,
    opus_bitrate_bps: u32,
    opus_frame_ms: u16,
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
            vad_hold_ms: d.vad_hold_ms,
            aec_enabled: d.aec_enabled,
            noise_suppression_enabled: d.noise_suppression_enabled,
            agc_enabled: d.agc_enabled,
            master_output_gain: d.master_output_gain,
            opus_bitrate_bps: d.opus_bitrate_bps,
            opus_frame_ms: d.opus_frame_ms,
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
            vad_hold_ms: raw.vad_hold_ms,
            aec_enabled: raw.aec_enabled,
            noise_suppression_enabled: raw.noise_suppression_enabled,
            agc_enabled: raw.agc_enabled,
            master_output_gain: raw.master_output_gain,
            opus_bitrate_bps: raw.opus_bitrate_bps,
            opus_frame_ms: raw.opus_frame_ms,
        };
        settings.validate()?;
        Ok(settings)
    }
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
            vad_hold_ms: self.vad_hold_ms.min(MAX_VAD_HOLD_MS),
            aec_enabled: self.aec_enabled,
            noise_suppression_enabled: self.noise_suppression_enabled,
            agc_enabled: self.agc_enabled,
            master_output_gain: clamp_master_output_gain(self.master_output_gain)?,
            opus_bitrate_bps: self
                .opus_bitrate_bps
                .clamp(MIN_OPUS_BITRATE_BPS, MAX_OPUS_BITRATE_BPS),
            opus_frame_ms: self.opus_frame_ms,
        };
        out.validate()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_partial_serde_roundtrip() {
        let def = AudioSettings::default();
        assert_eq!(def.transmission_mode, TransmissionMode::PushToTalk);
        assert_eq!(def.input_device_id, None);
        assert_eq!(def.output_device_id, None);
        assert_eq!(def.ptt_shortcut, None);
        assert_eq!(def.ptt_release_delay_ms, 150);
        assert_eq!(def.vad_threshold_db, -40.0);
        assert_eq!(def.vad_hold_ms, 250);
        assert!(def.aec_enabled);
        assert!(def.noise_suppression_enabled);
        assert!(def.agc_enabled);
        assert_eq!(def.master_output_gain, 1.0);
        assert_eq!(def.opus_bitrate_bps, 40_000);
        assert_eq!(def.opus_frame_ms, 20);
        def.validate().expect("default audio settings valid");

        // Partial TOML fills missing fields and ignores unknown fields.
        let partial: AudioSettings = toml::from_str(
            "transmission_mode = \"vad\"\nopus_frame_ms = 10\nfuture_toggle = true\n",
        )
        .expect("partial audio toml");
        assert_eq!(partial.transmission_mode, TransmissionMode::Vad);
        assert_eq!(partial.opus_frame_ms, 10);
        assert_eq!(partial.master_output_gain, 1.0);
        assert!(partial.aec_enabled);

        let full = AudioSettings {
            input_device_id: Some("mic-usb-1".to_owned()),
            output_device_id: Some("headphones-1".to_owned()),
            transmission_mode: TransmissionMode::Continuous,
            ptt_shortcut: Some("Ctrl+Alt+Space".to_owned()),
            ptt_release_delay_ms: 0,
            vad_threshold_db: 0.0,
            vad_hold_ms: MAX_VAD_HOLD_MS,
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            master_output_gain: 2.0,
            opus_bitrate_bps: MAX_OPUS_BITRATE_BPS,
            opus_frame_ms: 10,
        };
        let toml_text = toml::to_string_pretty(&full).expect("toml ser");
        let decoded_toml: AudioSettings = toml::from_str(&toml_text).expect("toml de");
        assert_eq!(decoded_toml, full);

        let json_text = serde_json::to_string(&full).expect("json ser");
        let decoded_json: AudioSettings = serde_json::from_str(&json_text).expect("json de");
        assert_eq!(decoded_json, full);
    }

    #[test]
    fn validation_rejects_nan_infinity_and_out_of_range_and_clamped_helper() {
        let mut s = AudioSettings::default();
        for bad_gain in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            s.master_output_gain = bad_gain;
            assert!(matches!(s.validate(), Err(EmumbleError::Validation(_))));
            assert!(s.clamped().is_err());
            assert!(clamp_master_output_gain(bad_gain).is_err());
        }
        for bad_gain in [-0.01_f32, 2.01_f32] {
            s.master_output_gain = bad_gain;
            assert!(matches!(s.validate(), Err(EmumbleError::Validation(_))));
        }
        assert_eq!(clamp_master_output_gain(-0.5).expect("clamp low"), 0.0);
        assert_eq!(clamp_master_output_gain(5.0).expect("clamp high"), 2.0);
        s.master_output_gain = 1.0;

        for bad_vad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -96.1, 0.1] {
            s.vad_threshold_db = bad_vad;
            assert!(s.validate().is_err());
        }
        s.vad_threshold_db = -120.0;
        assert_eq!(s.clamped().expect("clamp vad").vad_threshold_db, -96.0);
        s.vad_threshold_db = -40.0;

        s.ptt_release_delay_ms = MAX_PTT_RELEASE_DELAY_MS + 1;
        assert!(s.validate().is_err());
        assert_eq!(
            s.clamped().expect("clamp ptt").ptt_release_delay_ms,
            MAX_PTT_RELEASE_DELAY_MS
        );
        s.ptt_release_delay_ms = 150;

        s.vad_hold_ms = MAX_VAD_HOLD_MS + 1;
        assert!(s.validate().is_err());
        s.vad_hold_ms = 250;

        for bad_bitrate in [MIN_OPUS_BITRATE_BPS - 1, MAX_OPUS_BITRATE_BPS + 1] {
            s.opus_bitrate_bps = bad_bitrate;
            assert!(s.validate().is_err());
        }
        s.opus_bitrate_bps = 1_000;
        assert_eq!(
            s.clamped().expect("clamp bitrate").opus_bitrate_bps,
            MIN_OPUS_BITRATE_BPS
        );
        s.opus_bitrate_bps = DEFAULT_OPUS_BITRATE_BPS;

        for bad_frame in [0_u16, 5, 15, 40, 60] {
            s.opus_frame_ms = bad_frame;
            assert!(s.validate().is_err());
            assert!(s.clamped().is_err());
        }
        s.opus_frame_ms = 20;

        for bad_text in ["", "   ", "dev\n1", "dev\0"] {
            s.input_device_id = Some(bad_text.to_owned());
            assert!(s.validate().is_err());
            s.input_device_id = None;
            s.output_device_id = Some(bad_text.to_owned());
            assert!(s.validate().is_err());
            s.output_device_id = None;
            s.ptt_shortcut = Some(bad_text.to_owned());
            assert!(s.validate().is_err());
            s.ptt_shortcut = None;
        }

        // TOML nan / inf / out-of-range rejected on deserialize.
        for bad_toml in [
            "master_output_gain = nan\n",
            "master_output_gain = inf\n",
            "master_output_gain = -inf\n",
            "master_output_gain = 2.5\n",
            "vad_threshold_db = nan\n",
            "opus_frame_ms = 15\n",
        ] {
            assert!(
                toml::from_str::<AudioSettings>(bad_toml).is_err(),
                "expected rejection for {bad_toml:?}"
            );
        }
    }
}
