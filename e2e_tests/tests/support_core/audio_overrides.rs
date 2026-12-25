use emumble_core::config::{AudioSettings, TransmissionMode, UserLocalOverride};
use emumble_core::{ConfigStore, EmumbleError, Result, UserOverrideKey};

// ---------------------------------------------------------------------------
// Audio Settings Adapter (F15)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTxMode {
    PushToTalk,
    Vad,
    Continuous,
}

impl From<AudioTxMode> for TransmissionMode {
    fn from(mode: AudioTxMode) -> Self {
        match mode {
            AudioTxMode::PushToTalk => TransmissionMode::PushToTalk,
            AudioTxMode::Vad => TransmissionMode::Vad,
            AudioTxMode::Continuous => TransmissionMode::Continuous,
        }
    }
}

impl From<TransmissionMode> for AudioTxMode {
    fn from(mode: TransmissionMode) -> Self {
        match mode {
            TransmissionMode::PushToTalk => AudioTxMode::PushToTalk,
            TransmissionMode::Vad => AudioTxMode::Vad,
            TransmissionMode::Continuous => AudioTxMode::Continuous,
        }
    }
}

pub fn audio_settings(store: &ConfigStore) -> &AudioSettings {
    store.audio_settings()
}

pub fn set_audio_settings(store: &mut ConfigStore, settings: AudioSettings) -> Result<()> {
    store.set_audio_settings(settings)
}

pub fn set_audio_tx_mode(settings: &mut AudioSettings, mode: AudioTxMode) {
    settings.transmission_mode = mode.into();
}

pub fn audio_tx_mode(settings: &AudioSettings) -> AudioTxMode {
    settings.transmission_mode.into()
}

// ---------------------------------------------------------------------------
// Per-User Local Overrides Adapter (F16)
// ---------------------------------------------------------------------------

pub fn get_user_override(store: &ConfigStore, key: &UserOverrideKey) -> (f32, bool) {
    store.effective_user_override(key)
}

pub fn get_user_override_entry<'a>(
    store: &'a ConfigStore,
    key: &UserOverrideKey,
) -> Option<&'a UserLocalOverride> {
    store.user_override(key)
}

pub fn set_user_override(
    store: &mut ConfigStore,
    key: UserOverrideKey,
    volume: f32,
    muted: bool,
) -> Result<()> {
    store.set_user_override_values(key, volume, muted)
}

pub fn remove_user_override(store: &mut ConfigStore, key: &UserOverrideKey) -> Result<()> {
    store
        .remove_user_override(key)
        .map(|_| ())
        .ok_or_else(|| EmumbleError::not_found(format!("user override '{key}'")))
}
