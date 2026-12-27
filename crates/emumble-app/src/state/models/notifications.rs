//! Notification center open state and transient toast queue.

use emumble_core::NoticeLevel;

/// Maximum number of toast popups retained at once; the oldest are evicted first.
pub const MAX_NOTIFICATION_TOASTS: usize = 4;

/// A single transient toast popup mirrored from a newly arriving notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationToast {
    pub id: u64,
    pub level: NoticeLevel,
    pub message: String,
}

/// UI state for the bottom-bar notification center and its toast stack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationCenterState {
    pub open: bool,
    pub toasts: Vec<NotificationToast>,
    pub next_toast_id: u64,
}

impl NotificationCenterState {
    /// Toggles whether the notification center panel is visible.
    pub fn toggle(&mut self) -> bool {
        self.open = !self.open;
        true
    }

    /// Closes the notification center panel, returning whether it was open.
    pub fn close(&mut self) -> bool {
        let was_open = self.open;
        self.open = false;
        was_open
    }

    /// Appends a toast popup while enforcing [`MAX_NOTIFICATION_TOASTS`] with FIFO eviction.
    pub fn push_toast(&mut self, level: NoticeLevel, message: String) {
        let excess = (self.toasts.len() + 1).saturating_sub(MAX_NOTIFICATION_TOASTS);
        if excess > 0 {
            self.toasts.drain(0..excess);
        }
        self.next_toast_id = self.next_toast_id.wrapping_add(1).max(1);
        let id = self.next_toast_id;
        self.toasts.push(NotificationToast { id, level, message });
    }

    /// Dismisses the toast with `id`, returning whether one was removed.
    pub fn dismiss_toast(&mut self, id: u64) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|toast| toast.id != id);
        self.toasts.len() != before
    }

    /// Dismisses the newest remaining toast matching `level` and `message`.
    pub fn dismiss_toast_matching(&mut self, level: NoticeLevel, message: &str) -> bool {
        let Some(position) = self
            .toasts
            .iter()
            .rposition(|toast| toast.level == level && toast.message == message)
        else {
            return false;
        };
        self.toasts.remove(position);
        true
    }

    /// Clears all toasts, returning whether any were present.
    pub fn clear_toasts(&mut self) -> bool {
        let had = !self.toasts.is_empty();
        self.toasts.clear();
        had
    }
}
