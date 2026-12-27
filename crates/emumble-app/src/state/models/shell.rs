mod forms;

pub use forms::{BookmarkCredentialDraft, BookmarkEditor, QuickConnectForm};

use emumble_core::{
    AppSettingsSnapshot, AudioDeviceDirectionDto, ClientCertAlgorithmDto, IdentityFormatDto,
    IdentityId,
};
use rune::TextEdit;

/// Tabs in the Settings modal/window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    #[default]
    AudioDevices,
    VoiceTransmission,
    ScreenShare,
    Interface,
    Updates,
}

impl SettingsTab {
    pub const ALL: [Self; 5] = [
        Self::AudioDevices,
        Self::VoiceTransmission,
        Self::ScreenShare,
        Self::Interface,
        Self::Updates,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AudioDevices => "Audio Devices",
            Self::VoiceTransmission => "Voice & DSP",
            Self::ScreenShare => "Screen Share & VDO.ninja",
            Self::Interface => "Interface",
            Self::Updates => "Updates",
        }
    }
}

/// Editable search field bound to the Settings popup filter.
#[derive(Clone, Default, PartialEq)]
pub struct SettingsSearch {
    edit: TextEdit,
}

impl SettingsSearch {
    pub fn text(&self) -> &str {
        &self.edit.text
    }

    pub fn edit(&self) -> &TextEdit {
        &self.edit
    }

    pub fn edit_mut(&mut self) -> &mut TextEdit {
        &mut self.edit
    }

    pub fn set(&mut self, value: impl Into<String>) {
        self.edit = TextEdit::new(value);
    }

    pub fn clear(&mut self) {
        self.edit = TextEdit::new("");
    }

    pub fn is_empty(&self) -> bool {
        self.edit.text.trim().is_empty()
    }
}

impl Eq for SettingsSearch {}

impl std::fmt::Debug for SettingsSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SettingsSearch")
            .field(&self.edit.text)
            .finish()
    }
}

/// UI-side settings editing state; `draft` is persisted on explicit save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsPanelState {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: AppSettingsSnapshot,
    pub search: SettingsSearch,
    pub dirty: bool,
    pub ptt_capture_active: bool,
    pub ptt_capture_value: Option<String>,
    pub audio_picker: Option<AudioDeviceDirectionDto>,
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
