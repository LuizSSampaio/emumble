//! Pure UI state models for the Phase 6 Rune shell.

mod chat;
mod color_scheme_editor;
mod context_menu;
mod image_viewer;
mod layout;
mod moderation;
mod notifications;
mod panels;
mod setup_wizard;
mod shell;
mod shell_fields;
mod stage;
mod tree;

pub use chat::{ChatState, ChatTab, message_length_status, message_tab, messages_for_tab};
pub use color_scheme_editor::{ColorSchemeEditorState, contrast_report, unique_color_scheme_id};
pub use context_menu::{ContextMenuState, ContextTarget, PopupMenuState, SummaryCardKind};
pub use image_viewer::{
    ChatImageViewerState, DEFAULT_IMAGE_VIEWER_ZOOM, IMAGE_VIEWER_DOUBLE_CLICK_ZOOM,
    IMAGE_VIEWER_ZOOM_STEP, ImageViewerAction, MAX_IMAGE_VIEWER_ZOOM, MIN_IMAGE_VIEWER_ZOOM,
};
pub use layout::{
    LAYOUT_PANEL_CATALOG, LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutAction, LayoutNode,
    LayoutOrientation, LayoutPanelSpec, LayoutSplit, LayoutState, PanelDock, SplitKind,
    default_layout_root, panel_label, panel_spec,
};
pub use moderation::{ChannelEditorState, KickBanDialog, ModerationState, MoveUserDialog};
pub use notifications::{MAX_NOTIFICATION_TOASTS, NotificationCenterState, NotificationToast};
pub use panels::{
    DEFAULT_PANEL_SIZE, MAX_PANEL_SIZE, MIN_PANEL_SIZE, PANEL_RESIZE_HANDLE_SUFFIX,
    PANEL_RESIZE_HANDLE_THICKNESS, PanelAxis, PanelLayoutState, panel_group_panel_space,
    panel_resize_handle_key, sanitize_panel_size,
};
pub use setup_wizard::{SetupWizardState, SetupWizardStep};
pub use shell::{
    BookmarkCredentialDraft, BookmarkEditor, IdentityManagerState, QuickConnectForm, SettingsGroup,
    SettingsPanelState, SettingsSearch, SettingsTab, UiEffect,
};
pub use stage::{
    SharePickerState, StageLayout, StreamControl, VideoStageState, WindowActivityState,
    grid_dimensions,
};
pub use tree::{ChannelTreeState, LocalUserControl};
