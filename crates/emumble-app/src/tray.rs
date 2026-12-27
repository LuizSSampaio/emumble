//! System tray status, menu, icon, and Rune [`Tray`] integration.

use rune::tray::{Tray, TrayError, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::state::{AppState, UiAction};

pub const MENU_SHOW_WINDOW: &str = "show-window";
pub const MENU_HIDE_WINDOW: &str = "hide-window";
pub const MENU_TOGGLE_MUTE: &str = "toggle-mute";
pub const MENU_TOGGLE_DEAFEN: &str = "toggle-deafen";
pub const MENU_STOP_SHARE: &str = "stop-screen-share";
pub const MENU_DISCONNECT: &str = "disconnect";
pub const MENU_QUIT: &str = "quit";

/// Status-aware tray icon/menu state derived from [`AppState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrayStatus {
    Disconnected,
    Connected,
    Muted,
    Deafened,
    Transmitting,
    Sharing,
}

impl TrayStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connected => "Connected",
            Self::Muted => "Muted",
            Self::Deafened => "Deafened",
            Self::Transmitting => "Transmitting",
            Self::Sharing => "Sharing Screen",
        }
    }

    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Disconnected => "emumble — Disconnected",
            Self::Connected => "emumble — Connected",
            Self::Muted => "emumble — Muted",
            Self::Deafened => "emumble — Deafened",
            Self::Transmitting => "emumble — Transmitting",
            Self::Sharing => "emumble — Sharing Screen",
        }
    }
}

impl AppState {
    /// Derives the status-aware tray state from the current UI state.
    pub fn tray_status(&self) -> TrayStatus {
        if self.has_active_local_share() {
            TrayStatus::Sharing
        } else if self.self_deafened {
            TrayStatus::Deafened
        } else if self.self_muted {
            TrayStatus::Muted
        } else if self.audio_meter.transmitting {
            TrayStatus::Transmitting
        } else if self.is_connected() {
            TrayStatus::Connected
        } else {
            TrayStatus::Disconnected
        }
    }
}

/// Builds the tray context menu for the current state.
pub fn tray_menu(state: &AppState) -> Vec<TrayItem> {
    let status = state.tray_status();
    vec![
        TrayItem::action(MENU_SHOW_WINDOW, "Show Window"),
        TrayItem::action(MENU_HIDE_WINDOW, "Hide Window"),
        TrayItem::Separator,
        TrayItem::check(MENU_TOGGLE_MUTE, "Mute", state.self_muted),
        TrayItem::check(MENU_TOGGLE_DEAFEN, "Deafen", state.self_deafened),
        TrayItem::action(MENU_STOP_SHARE, "Stop Screen Share")
            .enabled(status == TrayStatus::Sharing),
        TrayItem::Separator,
        TrayItem::action(MENU_DISCONNECT, "Disconnect").enabled(
            state.is_connected()
                || state.connection_phase != emumble_core::ConnectionPhase::Disconnected,
        ),
        TrayItem::action(MENU_QUIT, "Quit"),
    ]
}

/// Maps a tray menu item id or primary activation to the corresponding pure UI action.
pub fn action_for_tray_event(event: &TrayEvent) -> Option<UiAction> {
    match event {
        TrayEvent::Activate { .. } => Some(UiAction::ShowWindow),
        TrayEvent::Menu(id) => action_for_menu_id(id),
        _ => None,
    }
}

pub fn action_for_menu_id(id: &str) -> Option<UiAction> {
    match id {
        MENU_SHOW_WINDOW => Some(UiAction::ShowWindow),
        MENU_HIDE_WINDOW => Some(UiAction::HideWindow),
        MENU_TOGGLE_MUTE => Some(UiAction::ToggleSelfMute),
        MENU_TOGGLE_DEAFEN => Some(UiAction::ToggleSelfDeaf),
        MENU_STOP_SHARE => Some(UiAction::StopSharing),
        MENU_DISCONNECT => Some(UiAction::Disconnect),
        MENU_QUIT => Some(UiAction::Quit),
        _ => None,
    }
}

/// Creates a 16x16 status-colored tray icon (color-coded per [`TrayStatus`]).
pub fn tray_icon(status: TrayStatus) -> TrayIcon {
    let (r, g, b) = match status {
        TrayStatus::Disconnected => (120u8, 120u8, 120u8),
        TrayStatus::Connected => (40, 180, 90),
        TrayStatus::Muted => (220, 170, 40),
        TrayStatus::Deafened => (220, 140, 40),
        TrayStatus::Transmitting => (70, 140, 240),
        TrayStatus::Sharing => (200, 70, 230),
    };
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let border = x == 0 || y == 0 || x == 15 || y == 15;
            if border {
                rgba.extend_from_slice(&[r, g, b, 255]);
            } else {
                rgba.extend_from_slice(&[r / 2, g / 2, b / 2, 255]);
            }
        }
    }
    TrayIcon::rgba(16, 16, rgba)
}

/// Owns the live OS [`Tray`] (when supported) and keeps its icon/menu synced with UI state.
pub struct TrayController {
    tray: Option<Tray>,
    last_signature: Option<TraySignature>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TraySignature {
    status: TrayStatus,
    muted: bool,
    deafened: bool,
    connected: bool,
}

impl Default for TrayController {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayController {
    pub fn new() -> Self {
        Self {
            tray: None,
            last_signature: None,
        }
    }

    /// Attempts to create the OS tray icon; returns `false` when unsupported/unavailable.
    pub fn install(
        &mut self,
        on_event: impl Fn(TrayEvent) + Send + Sync + 'static,
    ) -> Result<(), TrayError> {
        let icon = tray_icon(TrayStatus::Disconnected);
        let spec = TraySpec::new("emumble", "emumble", icon)
            .tooltip(TrayStatus::Disconnected.tooltip())
            .menu(tray_menu(&AppState::default()));
        let tray = Tray::new(spec, on_event)?;
        self.tray = Some(tray);
        self.last_signature = None;
        Ok(())
    }

    pub fn is_installed(&self) -> bool {
        self.tray.is_some()
    }

    /// Updates icon, tooltip, and menu when the visible tray state changed.
    pub fn sync(&mut self, state: &AppState) -> bool {
        let Some(tray) = &self.tray else {
            return false;
        };
        let status = state.tray_status();
        let signature = TraySignature {
            status,
            muted: state.self_muted,
            deafened: state.self_deafened,
            connected: state.is_connected(),
        };
        if self.last_signature == Some(signature) {
            return false;
        }
        let _ = tray.set_icon(tray_icon(status));
        tray.set_tooltip(status.tooltip());
        tray.set_title(status.label());
        tray.set_menu(tray_menu(state));
        self.last_signature = Some(signature);
        true
    }

    pub fn detach(&mut self) {
        self.tray = None;
        self.last_signature = None;
    }
}
