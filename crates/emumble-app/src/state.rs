//! Pure UI state model and `rune` view rendering for the `emumble` application shell.

use emumble_core::{
    AppEvent, ConnectionPhase, NoticeLevel, ServerEndpointKey, TrustedServerCertSummary,
};

mod render;

pub use render::{render, view};

/// Maximum number of recent notifications retained in [`AppState::notifications`].
pub const MAX_NOTIFICATIONS: usize = 100;

/// Active TOFU certificate verification challenge awaiting a user decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTofuChallenge {
    pub endpoint: ServerEndpointKey,
    pub cert: TrustedServerCertSummary,
    pub previous_sha256: Option<String>,
}

/// Pure UI-thread state rendered by [`render`] / [`view`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppState {
    pub connection_phase: ConnectionPhase,
    pub pending_tofu: Option<PendingTofuChallenge>,
    pub notifications: Vec<(NoticeLevel, String)>,
    pub backend_ready: bool,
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
    pub fn push_notification(&mut self, level: NoticeLevel, message: String) {
        let excess = (self.notifications.len() + 1).saturating_sub(MAX_NOTIFICATIONS);
        if excess > 0 {
            self.notifications.drain(0..excess);
        }
        self.notifications.push((level, message));
    }

    /// Applies a single [`AppEvent`] and returns `true` when the UI should redraw.
    ///
    /// Note: [`AppEvent::Notification`] always appends via bounded FIFO eviction and returns
    /// `true`, even if the buffer was already full of identical entries.
    pub fn apply_event(&mut self, event: AppEvent) -> bool {
        match event {
            AppEvent::BackendReady => {
                if self.backend_ready {
                    false
                } else {
                    self.backend_ready = true;
                    true
                }
            }
            AppEvent::ConnectionStateChanged(phase) => {
                let phase_changed = self.connection_phase != phase;
                self.connection_phase = phase;
                let cleared_tofu = if phase != ConnectionPhase::TofuPromptRequired {
                    self.pending_tofu.take().is_some()
                } else {
                    false
                };
                phase_changed || cleared_tofu
            }
            AppEvent::TofuChallenge {
                endpoint,
                cert,
                previous_sha256,
            } => {
                let challenge = PendingTofuChallenge {
                    endpoint,
                    cert,
                    previous_sha256,
                };
                if self.connection_phase == ConnectionPhase::TofuPromptRequired
                    && self.pending_tofu.as_ref() == Some(&challenge)
                {
                    false
                } else {
                    self.connection_phase = ConnectionPhase::TofuPromptRequired;
                    self.pending_tofu = Some(challenge);
                    true
                }
            }
            AppEvent::Notification { level, message } => {
                self.push_notification(level, message);
                true
            }
        }
    }
}
