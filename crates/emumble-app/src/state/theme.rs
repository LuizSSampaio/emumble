//! Runtime appearance resolution for the Rune shell (theme, accent, and density).

use std::cell::Cell;

use emumble_core::config::{UiDensity, UiTheme};
use rune::tok::{self, Theme};
use rune::{Color, ColorScheme};

thread_local! {
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(false) };
    static ACTIVE_DARK: Cell<bool> = const { Cell::new(true) };
    static ACTIVE_DENSITY: Cell<UiDensity> = const { Cell::new(UiDensity::Standard) };
}

/// Records the host OS dark-mode preference used for [`UiTheme::System`].
pub fn set_system_dark(dark: bool) {
    SYSTEM_DARK.with(|cell| cell.set(dark));
}

/// Resolves a persisted [`UiTheme`] against the host OS dark-mode preference.
pub fn resolve_dark(theme: UiTheme, system_dark: bool) -> bool {
    match theme {
        UiTheme::Dark => true,
        UiTheme::Light => false,
        UiTheme::System => system_dark,
    }
}

/// Maps a persisted [`UiTheme`] to Rune's native window color scheme override.
pub fn color_scheme_for(theme: UiTheme) -> ColorScheme {
    match theme {
        UiTheme::Dark => ColorScheme::Dark,
        UiTheme::Light => ColorScheme::Light,
        UiTheme::System => ColorScheme::System,
    }
}

/// Activates the resolved theme and density for the duration of a render pass.
pub(super) fn activate(theme: UiTheme, density: UiDensity) -> bool {
    let dark = resolve_dark(theme, SYSTEM_DARK.with(Cell::get));
    ACTIVE_DARK.with(|cell| cell.set(dark));
    ACTIVE_DENSITY.with(|cell| cell.set(density));
    dark
}

pub(crate) fn current_dark() -> bool {
    ACTIVE_DARK.with(Cell::get)
}

/// Returns the active Rune theme tokens for the current render pass.
pub(crate) fn current_theme() -> Theme {
    tok::theme(current_dark())
}

/// Returns an accent color resolved for the active theme.
pub(crate) fn current_accent(index: usize) -> Color {
    tok::accent(index, current_dark())
}

/// Scales a standard spacing token by the active [`UiDensity`].
pub(crate) fn current_space(standard: f32) -> f32 {
    scale_space(ACTIVE_DENSITY.with(Cell::get), standard)
}

/// Scales a standard spacing token for an explicit density.
pub fn scale_space(density: UiDensity, standard: f32) -> f32 {
    match density {
        UiDensity::Standard => standard,
        UiDensity::Compact => (standard * 0.6).max(2.0),
    }
}

/// Parses a persisted shortcut string into a Rune shortcut, if valid.
pub fn parse_shortcut(raw: &str) -> Option<rune::Shortcut> {
    raw.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_theme_darkness_native_scheme_density_and_shortcuts() {
        assert!(resolve_dark(UiTheme::Dark, false));
        assert!(!resolve_dark(UiTheme::Light, true));
        assert!(resolve_dark(UiTheme::System, true));
        assert!(!resolve_dark(UiTheme::System, false));
        assert_eq!(color_scheme_for(UiTheme::Dark), ColorScheme::Dark);
        assert_eq!(color_scheme_for(UiTheme::Light), ColorScheme::Light);
        assert_eq!(color_scheme_for(UiTheme::System), ColorScheme::System);
        assert!(scale_space(UiDensity::Compact, 12.0) < scale_space(UiDensity::Standard, 12.0));
        assert_eq!(scale_space(UiDensity::Standard, 12.0), 12.0);
        assert!(parse_shortcut("Ctrl+Shift+P").is_some());
        assert!(parse_shortcut("definitely not a key").is_none());
    }
}
