mod forms;

pub use forms::{BookmarkCredentialDraft, BookmarkEditor, QuickConnectForm};

use emumble_core::{
    AppSettingsSnapshot, AudioDeviceDirectionDto, ClientCertAlgorithmDto, IdentityFormatDto,
    IdentityId,
};
use rune::TextEdit;

/// Sidebar sections that group related Settings pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsGroup {
    AudioVideo,
    App,
    System,
}

impl SettingsGroup {
    pub const ALL: [Self; 3] = [Self::AudioVideo, Self::App, Self::System];

    pub const fn key(self) -> &'static str {
        match self {
            Self::AudioVideo => "audio-video",
            Self::App => "app",
            Self::System => "system",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AudioVideo => "Audio & Video",
            Self::App => "Application",
            Self::System => "System",
        }
    }
}

/// Pages in the Settings modal, grouped by [`SettingsGroup`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    #[default]
    VoiceAudio,
    ScreenShare,
    Appearance,
    Layout,
    Notifications,
    Sounds,
    Keybinds,
    General,
    Updates,
    Advanced,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 11] = [
        Self::VoiceAudio,
        Self::ScreenShare,
        Self::Appearance,
        Self::Layout,
        Self::Notifications,
        Self::Sounds,
        Self::Keybinds,
        Self::General,
        Self::Updates,
        Self::Advanced,
        Self::About,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::VoiceAudio => "voice-audio",
            Self::ScreenShare => "screen-share",
            Self::Appearance => "appearance",
            Self::Layout => "layout",
            Self::Notifications => "notifications",
            Self::Sounds => "sounds",
            Self::Keybinds => "keybinds",
            Self::General => "general",
            Self::Updates => "updates",
            Self::Advanced => "advanced",
            Self::About => "about",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VoiceAudio => "Voice & Audio",
            Self::ScreenShare => "Screen Share",
            Self::Appearance => "Appearance",
            Self::Layout => "Layout",
            Self::Notifications => "Notifications",
            Self::Sounds => "Sounds",
            Self::Keybinds => "Keybinds",
            Self::General => "General",
            Self::Updates => "Updates",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::VoiceAudio => {
                "Choose your microphone and speakers, how you transmit, and how your voice is processed."
            }
            Self::ScreenShare => {
                "Stream quality, encoder choice, desktop audio, and network relays."
            }
            Self::Appearance => "Theme mode, color schemes, and layout density.",
            Self::Layout => "Move, dock, split, add, and remove panels.",
            Self::Notifications => "Control the notification center and toast alerts.",
            Self::Sounds => {
                "Personalize UI sound effects for connecting, voice controls, and other users."
            }
            Self::Keybinds => "Keyboard shortcuts for call controls and push-to-talk.",
            Self::General => "Window behavior and tools for revisiting first-time setup.",
            Self::Updates => "Automatic update checks and manual release installs.",
            Self::Advanced => "Certificates, diagnostics, and developer-oriented panels.",
            Self::About => {
                "Version, build details, project links, and local application data locations."
            }
        }
    }

    pub const fn group(self) -> SettingsGroup {
        match self {
            Self::VoiceAudio | Self::ScreenShare => SettingsGroup::AudioVideo,
            Self::Appearance
            | Self::Layout
            | Self::Notifications
            | Self::Sounds
            | Self::Keybinds
            | Self::General => SettingsGroup::App,
            Self::Updates | Self::Advanced | Self::About => SettingsGroup::System,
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
