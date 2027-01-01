//! Small pure accessors on [`AppState`] used by views and tests.

use emumble_core::config::{DEFAULT_MUMBLE_PORT, VdoPreset};
use emumble_core::{
    AppSettingsSnapshot, CaptureSourceDto, CaptureSourceKindDto, ConnectionPhase,
    SanitizedTextMessage, ServerEndpointKey, ServerId,
};

use super::models::{ChatTab, message_tab};
use super::{AppState, ChatState, MAX_CHAT_MESSAGES, SettingsTab, SharePickerState};

impl AppState {
    /// Returns whether `session` is actively speaking, including local capture for the own user.
    pub fn is_session_speaking(&self, session: u32) -> bool {
        self.speaking_sessions.contains(&session)
            || (self.audio_meter.transmitting
                && self
                    .server_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.own_session == session))
    }

    /// Returns the connected channel id derived from the own user, falling back to active channel.
    pub fn current_channel_id(&self) -> Option<u32> {
        if let Some(snapshot) = &self.server_snapshot
            && let Some(user) = self.users.get(&snapshot.own_session)
        {
            return Some(user.channel_id);
        }
        self.channel_tree.active_channel
    }

    /// Appends a chat message with bounded retention and unread-tab accounting.
    pub fn push_chat_message(&mut self, msg: SanitizedTextMessage) {
        let excess = (self.chat_messages.len() + 1).saturating_sub(MAX_CHAT_MESSAGES);
        if excess > 0 {
            self.chat_messages.drain(0..excess);
        }
        let tab = message_tab(&msg);
        if tab != self.chat.active_tab {
            self.chat.record_incoming(&tab);
        }
        self.chat_messages.push_back(msg);
    }

    pub fn current_channel_tab(&self) -> ChatTab {
        ChatTab::Channel(self.current_channel_id().unwrap_or(0))
    }

    pub fn active_chat_tab(&self) -> ChatTab {
        self.chat.active_tab.clone()
    }

    pub fn open_count(&self) -> usize {
        let mut n = 0;
        n += usize::from(self.bookmarks_open);
        n += usize::from(self.settings_panel.open);
        n += usize::from(self.setup_wizard.open);
        n += usize::from(self.identity_manager.open);
        n += usize::from(self.moderation.kick_ban.is_some());
        n += usize::from(self.moderation.channel_editor.is_some());
        n += usize::from(self.moderation.ban_list_open);
        n += usize::from(self.share_picker.open);
        n += usize::from(self.pending_tofu.is_some());
        n += usize::from(self.chat.image_viewer.is_some());
        n
    }

    pub fn has_modal_open(&self) -> bool {
        self.open_count() > 0
    }

    pub fn close_all_modals(&mut self) -> bool {
        let had = self.has_modal_open() || self.context_menu.is_some() || self.popup_menu.is_some();
        self.bookmarks_open = false;
        self.bookmark_editor = None;
        self.settings_panel.open = false;
        self.settings_panel.ptt_capture_active = false;
        self.setup_wizard.close();
        self.identity_manager.open = false;
        self.moderation.kick_ban = None;
        self.moderation.channel_editor = None;
        self.moderation.ban_list_open = false;
        self.share_picker.open = false;
        self.chat.image_viewer = None;
        self.context_menu = None;
        self.channel_tree.context_menu = None;
        if let Some(old) = self.popup_menu.take() {
            old.discard();
        }
        had
    }

    pub fn default_quick_connect_port(&self) -> u16 {
        DEFAULT_MUMBLE_PORT
    }

    pub fn default_share_picker_state(&self) -> SharePickerState {
        SharePickerState::default()
    }

    pub fn default_settings_tab(&self) -> SettingsTab {
        SettingsTab::default()
    }

    pub fn default_chat_state(&self) -> ChatState {
        ChatState::default()
    }

    pub fn default_app_settings(&self) -> AppSettingsSnapshot {
        AppSettingsSnapshot::default()
    }

    pub fn bookmark_endpoint(&self, id: &ServerId) -> Option<ServerEndpointKey> {
        self.bookmarks
            .iter()
            .find(|bookmark| &bookmark.id == id)
            .and_then(|bookmark| ServerEndpointKey::new(&bookmark.host, bookmark.port).ok())
    }

    /// Replaces available capture sources and updates native display selector detection.
    pub(crate) fn apply_capture_sources_update(
        &mut self,
        sources: Vec<CaptureSourceDto>,
        has_native_display_selector: bool,
    ) -> bool {
        let selector_changed =
            self.share_picker.has_native_display_selector != has_native_display_selector;
        self.share_picker.has_native_display_selector = has_native_display_selector;
        let sources_changed = self.apply_capture_sources(sources);
        selector_changed || sources_changed
    }

    /// Replaces available capture sources in both shared state and the share picker.
    pub(crate) fn apply_capture_sources(&mut self, sources: Vec<CaptureSourceDto>) -> bool {
        let changed = self.capture_sources != sources || self.share_picker.sources != sources;
        self.capture_sources = sources.clone();
        self.share_picker.sources = sources;
        self.share_picker.loading = false;
        if let Some(selected) = self.share_picker.selected_source.as_deref()
            && !self
                .share_picker
                .sources
                .iter()
                .any(|source| source.id == selected)
            && !(self.share_picker.has_native_display_selector && selected == "wayland-portal")
        {
            self.share_picker.selected_source = None;
        }
        if self.share_picker.selected_source.is_none() {
            if let Some(first) = self.share_picker.sources.first() {
                self.share_picker.selected_source = Some(first.id.clone());
            } else if self.share_picker.has_native_display_selector {
                self.share_picker.selected_source = Some("wayland-portal".to_owned());
            }
        }
        changed
    }

    pub fn selected_source_is_window(&self) -> bool {
        let Some(selected) = self.share_picker.selected_source.as_deref() else {
            return false;
        };
        self.share_picker
            .sources
            .iter()
            .find(|src| src.id == selected)
            .is_some_and(|src| src.kind == CaptureSourceKindDto::Window)
    }

    /// Returns the active local published screen-share stream id, if any.
    pub fn active_local_share_id(&self) -> Option<&str> {
        self.vdo_streams
            .values()
            .find(|stream| {
                stream.role == emumble_core::VdoRoleDto::Publish
                    && !matches!(
                        stream.state,
                        emumble_core::VdoStreamStateDto::Stopped
                            | emumble_core::VdoStreamStateDto::Failed
                    )
            })
            .map(|stream| stream.stream_id.as_str())
    }

    pub fn has_active_local_share(&self) -> bool {
        self.active_local_share_id().is_some()
    }

    /// Returns `true` when the active local share preview is paused solely due to backgrounding.
    pub fn is_local_preview_auto_paused(&self) -> bool {
        self.has_active_local_share()
            && !self.stage.local_preview_paused
            && self.settings.vdo.auto_pause_preview_in_background
            && self.stage.window_activity.is_background()
    }

    /// Returns `true` when local preview rendering should currently be paused (manual or auto).
    pub fn is_local_preview_effectively_paused(&self) -> bool {
        self.stage.local_preview_paused
            || (self.settings.vdo.auto_pause_preview_in_background
                && self.stage.window_activity.is_background())
    }

    pub fn has_active_remote_streams(&self) -> bool {
        self.vdo_streams.values().any(|stream| {
            stream.role == emumble_core::VdoRoleDto::Subscribe
                && matches!(
                    stream.state,
                    emumble_core::VdoStreamStateDto::Active
                        | emumble_core::VdoStreamStateDto::Negotiating
                )
        })
    }

    pub fn selected_share_preset(&self) -> VdoPreset {
        self.share_picker.preset.clone()
    }

    pub fn server_connection_label(&self) -> String {
        if let (Some(endpoint), ConnectionPhase::Connected) =
            (self.connected_endpoint(), &self.connection_phase)
        {
            return format!("Connected: {endpoint}");
        }
        self.status_label().to_owned()
    }

    pub fn connected_endpoint(&self) -> Option<ServerEndpointKey> {
        self.ping_results.keys().next().cloned()
    }

    /// Returns the ACL permission mask for `channel_id`, falling back to root permissions.
    pub fn channel_permissions(&self, channel_id: u32) -> u32 {
        self.permissions
            .get(&channel_id)
            .or_else(|| self.permissions.get(&0))
            .copied()
            .unwrap_or(0)
    }

    /// Returns the rendered size of any panel, defaulting new panels automatically.
    pub fn panel_size(&self, panel_id: &str) -> f32 {
        self.panels.size(panel_id)
    }

    /// Every panel id, including newly created ones, is resizable by default.
    pub fn is_panel_resizable(&self, panel_id: &str) -> bool {
        self.panels.is_resizable(panel_id)
    }

    /// Sets a panel's size in logical points, clamping to shared bounds.
    pub fn resize_panel(&mut self, panel_id: &str, size: f32) -> bool {
        self.panels.set_size(panel_id, size)
    }

    /// Records the laid-out extent of a resizable panel group.
    pub fn set_panel_group_extent(&mut self, group_key: &str, extent: f32) -> bool {
        self.panels.set_group_extent(group_key, extent)
    }

    /// Returns the last recorded extent of a resizable panel group.
    pub fn panel_group_extent(&self, group_key: &str) -> Option<f32> {
        self.panels.group_extent(group_key)
    }

    /// Moves the divisor between adjacent panel group members by `delta` points.
    pub fn resize_panel_divider(
        &mut self,
        group_key: &str,
        panel_ids: &[String],
        divider_index: usize,
        start_a: f32,
        start_b: f32,
        delta: f32,
    ) -> bool {
        self.panels
            .resize_divider(group_key, panel_ids, divider_index, start_a, start_b, delta)
    }

    /// Resizes a panel by a relative delta from its current size.
    pub fn resize_panel_by(&mut self, panel_id: &str, delta: f32) -> bool {
        self.panels.resize_by(panel_id, delta)
    }

    /// Resets a panel to its default size.
    pub fn reset_panel_size(&mut self, panel_id: &str) -> bool {
        self.panels.reset(panel_id)
    }
}
