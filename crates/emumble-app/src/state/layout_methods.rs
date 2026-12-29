//! [`AppState`] accessors that resolve the customizable layout with runtime settings.

use super::{AppState, LayoutSplit, LayoutState};

impl AppState {
    /// Returns the layout tree with settings-enabled optional panels merged in.
    pub fn resolved_layout_root(&self) -> LayoutSplit {
        self.layout.resolved_root(&[
            ("audio-panel-card", self.settings.ui.show_audio_voice_panel),
            (
                "mumble-summary-card",
                self.settings.ui.show_mumble_session_summary,
            ),
            ("vdo-summary-card", self.settings.ui.show_vdo_debug_panel),
        ])
    }

    /// Resets the customizable layout tree to its built-in default.
    pub fn reset_layout(&mut self) -> bool {
        self.layout.reset()
    }

    /// Replaces the layout state, mainly for tests and startup restoration.
    pub fn set_layout(&mut self, layout: LayoutState) {
        self.layout = layout;
    }
}
