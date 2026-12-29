use super::ConfigStore;
use crate::config::{AppConfig, AudioSettings, SoundSettings, UiSettings, VdoSettings};
use crate::error::Result;

// -----------------------------------------------------------------------
// Unified AppConfig, Audio, VDO.ninja & UI Settings (F15, F17)
// -----------------------------------------------------------------------

impl ConfigStore {
    pub fn app_config(&self) -> &AppConfig {
        &self.config
    }

    pub fn set_app_config(&mut self, config: AppConfig) -> Result<()> {
        config.validate()?;
        self.config = config;
        Ok(())
    }

    pub fn audio_settings(&self) -> &AudioSettings {
        &self.config.audio
    }

    pub fn set_audio_settings(&mut self, settings: AudioSettings) -> Result<()> {
        settings.validate()?;
        self.config.audio = settings;
        Ok(())
    }

    pub fn vdo_settings(&self) -> &VdoSettings {
        &self.config.vdo
    }

    pub fn set_vdo_settings(&mut self, settings: VdoSettings) -> Result<()> {
        settings.validate()?;
        self.config.vdo = settings;
        Ok(())
    }

    pub fn ui_settings(&self) -> &UiSettings {
        &self.config.ui
    }

    pub fn set_ui_settings(&mut self, settings: UiSettings) -> Result<()> {
        settings.validate()?;
        self.config.ui = settings;
        Ok(())
    }

    pub fn sound_settings(&self) -> &SoundSettings {
        &self.config.sounds
    }

    pub fn set_sound_settings(&mut self, settings: SoundSettings) -> Result<()> {
        settings.validate()?;
        self.config.sounds = settings;
        Ok(())
    }
}
