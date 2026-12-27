mod forms;

pub use forms::{BookmarkCredentialDraft, BookmarkEditor, QuickConnectForm};

use emumble_core::{AppSettingsSnapshot, ClientCertAlgorithmDto, IdentityFormatDto, IdentityId};

/// Tabs in the Settings modal/window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    #[default]
    AudioDevices,
    VoiceTransmission,
    ScreenShare,
    Interface,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [
        Self::AudioDevices,
        Self::VoiceTransmission,
        Self::ScreenShare,
        Self::Interface,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AudioDevices => "Audio Devices",
            Self::VoiceTransmission => "Voice & DSP",
            Self::ScreenShare => "Screen Share & VDO.ninja",
            Self::Interface => "Interface",
        }
    }
}

/// UI-side settings editing state; `draft` is persisted on explicit save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsPanelState {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: AppSettingsSnapshot,
    pub dirty: bool,
    pub ptt_capture_active: bool,
    pub ptt_capture_value: Option<String>,
    pub save_error: Option<String>,
}

/// Modal state for the client certificate manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityManagerState {
    pub open: bool,
    pub selected: Option<IdentityId>,
    pub label: String,
    pub common_name: String,
    pub algorithm: ClientCertAlgorithmDto,
    pub passphrase: String,
    pub export_format: IdentityFormatDto,
    pub status_message: Option<String>,
}

impl Default for IdentityManagerState {
    fn default() -> Self {
        Self {
            open: false,
            selected: None,
            label: "emumble".to_owned(),
            common_name: "emumble".to_owned(),
            algorithm: ClientCertAlgorithmDto::EcdsaP256,
            passphrase: String::new(),
            export_format: IdentityFormatDto::Pem,
            status_message: None,
        }
    }
}

/// Side effects requested by pure state actions and executed by the Rune shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEffect {
    CopyText(String),
    OpenUrl(String),
    SetFullscreen(bool),
    ShowWindow,
    HideWindow,
    Quit,
}
