use serde::{Deserialize, Serialize};

use super::audio_dto::AudioSettingsUpdateDto;
use crate::config::{AppConfig, AudioSettings, SoundSettings, UiSettings, VdoSettings};
use crate::error::Result;

/// Complete settings snapshot exchanged between the UI and backend.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettingsSnapshot {
    #[serde(default)]
    pub audio: AudioSettingsUpdateDto,
    #[serde(default)]
    pub vdo: VdoSettings,
    #[serde(default)]
    pub ui: UiSettings,
    #[serde(default)]
    pub sounds: SoundSettings,
}

impl AppSettingsSnapshot {
    pub fn from_config(config: &AppConfig) -> Result<Self> {
        Ok(Self {
            audio: AudioSettingsUpdateDto::try_from(&config.audio)?,
            vdo: config.vdo.clone(),
            ui: config.ui.clone(),
            sounds: config.sounds.clone(),
        })
    }

    pub fn to_audio_settings(&self) -> Result<AudioSettings> {
        self.audio.to_audio_settings()
    }

    pub fn validate(&self) -> Result<()> {
        let _ = self.to_audio_settings()?;
        self.vdo.validate()?;
        self.ui.validate()?;
        self.sounds.validate()?;
        Ok(())
    }
}

/// Kind of capturable screen source exposed to the share picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSourceKindDto {
    #[default]
    Monitor,
    Window,
}

/// Preview thumbnail for a capturable monitor or window.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureThumbnailDto {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rgba8: Vec<u8>,
}

impl std::fmt::Debug for CaptureThumbnailDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureThumbnailDto")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes_len", &self.rgba8.len())
            .finish()
    }
}

/// Metadata for one monitor or window in the share picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureSourceDto {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: CaptureSourceKindDto,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<CaptureThumbnailDto>,
}
