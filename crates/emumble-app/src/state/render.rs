//! Pure `rune` view rendering for [`AppState`].

use rune::{Cx, El};

use super::{AppState, VideoFramePresenter};

/// Renders [`AppState`] without attached decoded video frames.
pub fn render(s: &AppState) -> El {
    render_with_frames(s, None)
}

/// Renders [`AppState`] and optional latest-frame shared pixel handles into a `rune` tree.
pub fn render_with_frames(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    super::theme::activate(s.settings.ui.theme, s.settings.ui.density);
    super::view::view_with_frames(s, frames)
}

/// Standard `rune` view callback delegating to [`render`].
pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    render(s)
}
