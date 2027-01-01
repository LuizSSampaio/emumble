//! Pure UI state model and `rune` view rendering for the `emumble` application shell.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use emumble_core::{
    AppEvent, AppSettingsSnapshot, AudioDeviceDto, AudioEngineHealthDto, AudioMeterDto,
    AudioMixerTelemetryDto, BackendCommand, CaptureSourceDto, ClientIdentitySummary,
    ConnectionPhase, IdentityFormatDto, IdentityId, MumbleBanEntry, MumbleChannel,
    MumbleRegisteredUser, MumbleServerSnapshot, MumbleUser, MumbleUserStats, NoticeLevel,
    PttRegistrationStatusDto, SanitizedTextMessage, ServerBookmark, ServerEndpointKey,
    ServerPingSummary, TrustedServerCertSummary, UpdateStatusDto, VdoChannelStreamDto,
    VdoMetricsDto, VdoSignalingStateDto, VdoStreamInfoDto, VoiceLinkMetrics, VoiceTransportKind,
};

mod actions;
mod apply;
mod audio_views;
mod frames;
mod layout_methods;
mod methods;
mod models;
mod mumble_views;
mod render;
pub mod shortcuts;
pub mod theme;
mod vdo_views;
mod view;

pub use actions::UiAction;
pub use frames::VideoFramePresenter;
pub use models::{
    BookmarkCredentialDraft, BookmarkEditor, ChannelEditorState, ChannelTreeState,
    ChatImageViewerState, ChatState, ChatTab, ColorSchemeEditorState, ContextMenuState,
    ContextTarget, DEFAULT_IMAGE_VIEWER_ZOOM, DEFAULT_PANEL_SIZE, IMAGE_VIEWER_DOUBLE_CLICK_ZOOM,
    IMAGE_VIEWER_ZOOM_STEP, IdentityManagerState, ImageViewerAction, KickBanDialog,
    LAYOUT_PANEL_CATALOG, LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutAction, LayoutNode,
    LayoutOrientation, LayoutPanelSpec, LayoutSplit, LayoutState, LocalUserControl,
    MAX_IMAGE_VIEWER_ZOOM, MAX_NOTIFICATION_TOASTS, MAX_PANEL_SIZE, MIN_IMAGE_VIEWER_ZOOM,
    MIN_PANEL_SIZE, ModerationState, MoveUserDialog, NotificationCenterState, NotificationToast,
    PANEL_RESIZE_HANDLE_SUFFIX, PANEL_RESIZE_HANDLE_THICKNESS, PanelAxis, PanelDock,
    PanelLayoutState, PopupMenuState, QuickConnectForm, SettingsGroup, SettingsPanelState,
    SettingsSearch, SettingsTab, SetupWizardState, SetupWizardStep, SharePickerState, SplitKind,
    StageLayout, StreamControl, SummaryCardKind, UiEffect, VideoStageState, WindowActivityState,
    contrast_report, default_layout_root, panel_group_panel_space, panel_label,
    panel_resize_handle_key, panel_spec, sanitize_panel_size, unique_color_scheme_id,
};
pub use render::{render, render_with_frames, view};

/// Installs the Rune waker used for inline chat image decoding.
pub fn init_chat_images(waker: rune::Waker) {
    view::init_chat_images(waker);
}

/// Maximum number of recent notifications retained in [`AppState::notifications`].
pub const MAX_NOTIFICATIONS: usize = 100;

/// Maximum number of recent chat messages retained in [`AppState::chat_messages`].
pub const MAX_CHAT_MESSAGES: usize = 200;

/// Active TOFU certificate verification challenge awaiting a user decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTofuChallenge {
    pub endpoint: ServerEndpointKey,
    pub cert: TrustedServerCertSummary,
    pub previous_sha256: Option<String>,
}

/// Latest decoded video frame metadata and monotonic sequence counter for a subscribed stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VdoFrameInfo {
    pub width: u32,
    pub height: u32,
    pub pts_us: u64,
    pub seq: u64,
}

/// Pure UI-thread state rendered by [`render`] / [`view`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AppState {
    pub connection_phase: ConnectionPhase,
    pub pending_tofu: Option<PendingTofuChallenge>,
    pub notifications: Vec<(NoticeLevel, String)>,
    pub notification_center: NotificationCenterState,
    pub backend_ready: bool,
    pub pending_tofu_san: Vec<String>,
    pub ping_results: BTreeMap<ServerEndpointKey, ServerPingSummary>,
    pub server_snapshot: Option<MumbleServerSnapshot>,
    pub channels: BTreeMap<u32, MumbleChannel>,
    pub users: BTreeMap<u32, MumbleUser>,
    pub permissions: BTreeMap<u32, u32>,
    pub chat_messages: VecDeque<SanitizedTextMessage>,
    pub user_stats: BTreeMap<u32, MumbleUserStats>,
    pub registered_users: Vec<MumbleRegisteredUser>,
    pub ban_list: Vec<MumbleBanEntry>,
    pub voice_transport: Option<VoiceTransportKind>,
    pub speaking_sessions: BTreeSet<u32>,
    pub voice_metrics: Option<VoiceLinkMetrics>,
    pub client_identities: Vec<ClientIdentitySummary>,
    pub last_exported_identity: Option<(IdentityId, IdentityFormatDto, Vec<u8>)>,
    pub audio_inputs: Vec<AudioDeviceDto>,
    pub audio_outputs: Vec<AudioDeviceDto>,
    pub audio_meter: AudioMeterDto,
    pub audio_mixer: Option<AudioMixerTelemetryDto>,
    pub audio_health: Option<AudioEngineHealthDto>,
    pub ptt_status: PttRegistrationStatusDto,
    pub vdo_signaling_state: VdoSignalingStateDto,
    pub vdo_channel_streams: BTreeMap<u32, Vec<VdoChannelStreamDto>>,
    pub vdo_streams: BTreeMap<String, VdoStreamInfoDto>,
    pub vdo_metrics: BTreeMap<String, VdoMetricsDto>,
    pub vdo_frames: BTreeMap<String, VdoFrameInfo>,
    pub vdo_password_prompt_stream: Option<String>,
    pub bookmarks: Vec<ServerBookmark>,
    pub bookmarks_open: bool,
    pub bookmark_editor: Option<BookmarkEditor>,
    pub quick_connect: QuickConnectForm,
    pub settings: AppSettingsSnapshot,
    pub settings_panel: SettingsPanelState,
    pub setup_wizard: SetupWizardState,
    pub color_schemes: Vec<emumble_core::config::ColorScheme>,
    pub color_scheme_editor: Option<ColorSchemeEditorState>,
    pub appearance_preview: Option<theme::AppearanceChoice>,
    pub update_status: UpdateStatusDto,
    pub identity_manager: IdentityManagerState,
    pub channel_tree: ChannelTreeState,
    pub local_user_controls: BTreeMap<u32, LocalUserControl>,
    pub context_menu: Option<ContextMenuState>,
    pub popup_menu: Option<PopupMenuState>,
    pub moderation: ModerationState,
    pub chat: ChatState,
    pub stage: VideoStageState,
    pub share_picker: SharePickerState,
    pub capture_sources: Vec<CaptureSourceDto>,
    pub pending_commands: Vec<BackendCommand>,
    pub pending_effects: Vec<UiEffect>,
    pub self_muted: bool,
    pub self_deafened: bool,
    pub pending_identity_export_path: Option<std::path::PathBuf>,
    pub panels: PanelLayoutState,
    pub layout: LayoutState,
}

struct RedactedExport<'a>(&'a Option<(IdentityId, IdentityFormatDto, Vec<u8>)>);

impl fmt::Debug for RedactedExport<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("None"),
            Some((id, format, bytes)) => f
                .debug_struct("Some")
                .field("id", id)
                .field("format", format)
                .field("bytes_len", &bytes.len())
                .field("bytes", &"[REDACTED]")
                .finish(),
        }
    }
}

impl fmt::Debug for AppState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppState")
            .field("connection_phase", &self.connection_phase)
            .field("pending_tofu", &self.pending_tofu)
            .field("notifications", &self.notifications)
            .field("notification_center", &self.notification_center)
            .field("backend_ready", &self.backend_ready)
            .field("pending_tofu_san", &self.pending_tofu_san)
            .field("ping_results", &self.ping_results)
            .field("server_snapshot", &self.server_snapshot)
            .field("channels", &self.channels)
            .field("users", &self.users)
            .field("permissions", &self.permissions)
            .field("chat_messages", &self.chat_messages)
            .field("user_stats", &self.user_stats)
            .field("registered_users", &self.registered_users)
            .field("ban_list", &self.ban_list)
            .field("voice_transport", &self.voice_transport)
            .field("speaking_sessions", &self.speaking_sessions)
            .field("voice_metrics", &self.voice_metrics)
            .field("client_identities", &self.client_identities)
            .field(
                "last_exported_identity",
                &RedactedExport(&self.last_exported_identity),
            )
            .field("audio_inputs", &self.audio_inputs)
            .field("audio_outputs", &self.audio_outputs)
            .field("audio_meter", &self.audio_meter)
            .field("audio_mixer", &self.audio_mixer)
            .field("audio_health", &self.audio_health)
            .field("ptt_status", &self.ptt_status)
            .field("vdo_signaling_state", &self.vdo_signaling_state)
            .field("vdo_channel_streams", &self.vdo_channel_streams)
            .field("vdo_streams", &self.vdo_streams)
            .field("vdo_metrics", &self.vdo_metrics)
            .field("vdo_frames", &self.vdo_frames)
            .field(
                "vdo_password_prompt_stream",
                &self.vdo_password_prompt_stream,
            )
            .field("bookmarks", &self.bookmarks)
            .field("bookmarks_open", &self.bookmarks_open)
            .field("bookmark_editor", &self.bookmark_editor)
            .field("quick_connect", &self.quick_connect)
            .field("settings", &self.settings)
            .field("settings_panel", &self.settings_panel)
            .field("setup_wizard", &self.setup_wizard)
            .field("color_schemes", &self.color_schemes)
            .field("color_scheme_editor", &self.color_scheme_editor)
            .field("appearance_preview", &self.appearance_preview)
            .field("update_status", &self.update_status)
            .field("identity_manager", &self.identity_manager)
            .field("channel_tree", &self.channel_tree)
            .field("local_user_controls", &self.local_user_controls)
            .field("context_menu", &self.context_menu)
            .field("popup_menu", &self.popup_menu)
            .field("moderation", &self.moderation)
            .field("chat", &self.chat)
            .field("stage", &self.stage)
            .field("share_picker", &self.share_picker)
            .field("capture_sources", &self.capture_sources)
            .field("pending_commands", &self.pending_commands)
            .field("pending_effects", &self.pending_effects)
            .field("self_muted", &self.self_muted)
            .field("self_deafened", &self.self_deafened)
            .field(
                "pending_identity_export_path",
                &self.pending_identity_export_path,
            )
            .field("panels", &self.panels)
            .field("layout", &self.layout)
            .finish()
    }
}

impl AppState {
    /// Returns `true` only when the connection phase is [`ConnectionPhase::Connected`].
    pub fn is_connected(&self) -> bool {
        self.connection_phase == ConnectionPhase::Connected
    }

    /// Returns a concise human-readable label for the current [`ConnectionPhase`].
    pub fn status_label(&self) -> &'static str {
        match self.connection_phase {
            ConnectionPhase::Disconnected => "Disconnected",
            ConnectionPhase::Connecting => "Connecting",
            ConnectionPhase::TofuPromptRequired => "Certificate verification required",
            ConnectionPhase::Connected => "Connected",
            ConnectionPhase::Reconnecting => "Reconnecting",
            ConnectionPhase::Disconnecting => "Disconnecting",
        }
    }

    /// Appends a notification while enforcing [`MAX_NOTIFICATIONS`] with FIFO eviction.
    ///
    /// Honors `settings.ui.notifications_enabled` for collecting the entry and
    /// `settings.ui.toast_notifications` for mirroring it into a toast popup.
    pub fn push_notification(&mut self, level: NoticeLevel, message: String) {
        if !self.settings.ui.notifications_enabled {
            return;
        }
        let excess = (self.notifications.len() + 1).saturating_sub(MAX_NOTIFICATIONS);
        if excess > 0 {
            self.notifications.drain(0..excess);
        }
        self.notifications.push((level, message.clone()));
        if self.settings.ui.toast_notifications {
            self.notification_center.push_toast(level, message);
        }
    }

    /// Applies a single [`AppEvent`] and returns `true` when the UI should redraw.
    ///
    /// Note: [`AppEvent::Notification`] always appends via bounded FIFO eviction and returns
    /// `true`, even if the buffer was already full of identical entries.
    pub fn apply_event(&mut self, event: AppEvent) -> bool {
        apply::apply_event(self, event)
    }
}
