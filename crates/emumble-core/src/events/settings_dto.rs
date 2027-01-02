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
