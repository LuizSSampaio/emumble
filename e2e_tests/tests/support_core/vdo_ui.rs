use emumble_core::config::{
    TurnServerConfig, UiDensity, UiSettings, UiTheme, VdoEncoderPreference, VdoPreset, VdoSettings,
};
use emumble_core::{ConfigStore, Result};

// ---------------------------------------------------------------------------
// VDO.ninja & UI Settings Adapter (F17)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VdoPresetKind {
    P720_30,
    P720_60,
    P1080_30,
    P1080_60,
    Source,
    Custom { bitrate_kbps: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VdoEncoderKind {
    Auto,
    Nvenc,
    Vaapi,
    Qsv,
    Amf,
    MediaFoundation,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiThemeKind {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDensityKind {
    Compact,
    Standard,
}

impl From<VdoPresetKind> for VdoPreset {
    fn from(kind: VdoPresetKind) -> Self {
        match kind {
            VdoPresetKind::P720_30 => VdoPreset::P720_30,
            VdoPresetKind::P720_60 => VdoPreset::P720_60,
            VdoPresetKind::P1080_30 => VdoPreset::P1080_30,
            VdoPresetKind::P1080_60 => VdoPreset::P1080_60,
            VdoPresetKind::Source => VdoPreset::Source,
            VdoPresetKind::Custom { bitrate_kbps } => VdoPreset::Custom { bitrate_kbps },
        }
    }
}

impl From<VdoPreset> for VdoPresetKind {
    fn from(preset: VdoPreset) -> Self {
        match preset {
            VdoPreset::P720_30 => VdoPresetKind::P720_30,
            VdoPreset::P720_60 => VdoPresetKind::P720_60,
            VdoPreset::P1080_30 => VdoPresetKind::P1080_30,
            VdoPreset::P1080_60 => VdoPresetKind::P1080_60,
            VdoPreset::Source => VdoPresetKind::Source,
            VdoPreset::Custom { bitrate_kbps } => VdoPresetKind::Custom { bitrate_kbps },
        }
    }
}

impl From<VdoEncoderKind> for VdoEncoderPreference {
    fn from(enc: VdoEncoderKind) -> Self {
        match enc {
            VdoEncoderKind::Auto => VdoEncoderPreference::Auto,
            VdoEncoderKind::Nvenc => VdoEncoderPreference::Nvenc,
            VdoEncoderKind::Vaapi => VdoEncoderPreference::Vaapi,
            VdoEncoderKind::Qsv => VdoEncoderPreference::Qsv,
            VdoEncoderKind::Amf => VdoEncoderPreference::Amf,
            VdoEncoderKind::MediaFoundation => VdoEncoderPreference::MediaFoundation,
            VdoEncoderKind::Software => VdoEncoderPreference::Software,
        }
    }
}

impl From<VdoEncoderPreference> for VdoEncoderKind {
    fn from(enc: VdoEncoderPreference) -> Self {
        match enc {
            VdoEncoderPreference::Auto => VdoEncoderKind::Auto,
            VdoEncoderPreference::Nvenc => VdoEncoderKind::Nvenc,
            VdoEncoderPreference::Vaapi => VdoEncoderKind::Vaapi,
            VdoEncoderPreference::Qsv => VdoEncoderKind::Qsv,
            VdoEncoderPreference::Amf => VdoEncoderKind::Amf,
            VdoEncoderPreference::MediaFoundation => VdoEncoderKind::MediaFoundation,
            VdoEncoderPreference::Software => VdoEncoderKind::Software,
        }
    }
}

impl From<UiThemeKind> for UiTheme {
    fn from(theme: UiThemeKind) -> Self {
        match theme {
            UiThemeKind::Dark => UiTheme::Dark,
            UiThemeKind::Light => UiTheme::Light,
            UiThemeKind::System => UiTheme::System,
        }
    }
}

impl From<UiTheme> for UiThemeKind {
    fn from(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Dark => UiThemeKind::Dark,
            UiTheme::Light => UiThemeKind::Light,
            UiTheme::System => UiThemeKind::System,
        }
    }
}

impl From<UiDensityKind> for UiDensity {
    fn from(density: UiDensityKind) -> Self {
        match density {
            UiDensityKind::Compact => UiDensity::Compact,
            UiDensityKind::Standard => UiDensity::Standard,
        }
    }
}

impl From<UiDensity> for UiDensityKind {
    fn from(density: UiDensity) -> Self {
        match density {
            UiDensity::Compact => UiDensityKind::Compact,
            UiDensity::Standard => UiDensityKind::Standard,
        }
    }
}

pub fn vdo_settings(store: &ConfigStore) -> &VdoSettings {
    store.vdo_settings()
}

pub fn set_vdo_settings(store: &mut ConfigStore, settings: VdoSettings) -> Result<()> {
    store.set_vdo_settings(settings)
}

pub fn make_turn_server(url: &str, username: &str, credential: &str) -> TurnServerConfig {
    TurnServerConfig {
        url: url.to_owned(),
        username: Some(username.to_owned()),
        credential: Some(credential.to_owned()),
    }
}

pub fn set_vdo_preset(settings: &mut VdoSettings, preset: VdoPresetKind) {
    settings.default_preset = preset.into();
}

pub fn vdo_preset(settings: &VdoSettings) -> VdoPresetKind {
    settings.default_preset.clone().into()
}

pub fn set_vdo_encoder(settings: &mut VdoSettings, encoder: VdoEncoderKind) {
    settings.preferred_encoder = encoder.into();
}

pub fn vdo_encoder(settings: &VdoSettings) -> VdoEncoderKind {
    settings.preferred_encoder.into()
}

pub fn ui_settings(store: &ConfigStore) -> &UiSettings {
    store.ui_settings()
}

pub fn set_ui_settings(store: &mut ConfigStore, settings: UiSettings) -> Result<()> {
    store.set_ui_settings(settings)
}

pub fn set_ui_theme(settings: &mut UiSettings, theme: UiThemeKind) {
    settings.theme = theme.into();
}

pub fn ui_theme(settings: &UiSettings) -> UiThemeKind {
    settings.theme.into()
}

pub fn set_ui_density(settings: &mut UiSettings, density: UiDensityKind) {
    settings.density = density.into();
}

pub fn ui_density(settings: &UiSettings) -> UiDensityKind {
    settings.density.into()
}
