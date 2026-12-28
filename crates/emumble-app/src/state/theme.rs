//! Runtime appearance resolution for the Rune shell (theme, accent, and density).

use std::cell::{Cell, RefCell};

use emumble_core::config::{
    ACCENT_COUNT, CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ColorScheme, ThemeColors, ThemeVariant,
    ThemeVariantKind, UiDensity, UiSettings, UiTheme, builtin_color_scheme,
};
use rune::tok::{self, Theme};
use rune::{Color, ColorScheme as NativeColorScheme};

use super::AppState;

#[derive(Clone, Copy)]
struct ActiveTheme {
    dark: bool,
    theme: Theme,
    accents: [Color; ACCENT_COUNT],
}

/// Previewed or persisted theme plus optional custom color scheme selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppearanceChoice {
    pub theme: UiTheme,
    pub color_scheme: Option<String>,
}

impl AppearanceChoice {
    pub fn from_ui(ui: &UiSettings) -> Self {
        Self {
            theme: ui.theme,
            color_scheme: ui.color_scheme.clone(),
        }
    }
}

thread_local! {
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(false) };
    static ACTIVE: RefCell<Option<ActiveTheme>> = const { RefCell::new(None) };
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
pub fn color_scheme_for(theme: UiTheme) -> NativeColorScheme {
    match theme {
        UiTheme::Dark => NativeColorScheme::Dark,
        UiTheme::Light => NativeColorScheme::Light,
        UiTheme::System => NativeColorScheme::System,
    }
}

/// Maps the active appearance settings to native window chrome.
pub fn color_scheme_for_selection(ui: &UiSettings) -> NativeColorScheme {
    color_scheme_for(ui.theme)
}

fn builtin_active(theme: UiTheme, system_dark: bool) -> ActiveTheme {
    let dark = resolve_dark(theme, system_dark);
    ActiveTheme {
        dark,
        theme: tok::theme(dark),
        accents: std::array::from_fn(|idx| tok::accent(idx, dark)),
    }
}

fn scheme_active(scheme: &ColorScheme, dark: bool) -> ActiveTheme {
    let kind = ThemeVariantKind::for_dark(dark);
    let variant = scheme.variant(kind);
    let fallback = tok::theme(dark);
    let color = |key: &str, default: Color| {
        variant
            .colors
            .get(key)
            .and_then(rune::hex)
            .unwrap_or(default)
    };
    let theme = Theme {
        bg: color("bg", fallback.bg),
        card: color("card", fallback.card),
        card_border: color("card_border", fallback.card_border),
        text: color("text", fallback.text),
        text_secondary: color("text_secondary", fallback.text_secondary),
        separator: color("separator", fallback.separator),
        control_track: color("control_track", fallback.control_track),
        control_off: color("control_off", fallback.control_off),
        indicator: color("indicator", fallback.indicator),
        knob: color("knob", fallback.knob),
        hover: color("hover", fallback.hover),
        press: color("press", fallback.press),
        shadow: color("shadow", fallback.shadow),
        shadow_soft: color("shadow_soft", fallback.shadow_soft),
        edge: color("edge", fallback.edge),
        knob_shadow: color("knob_shadow", fallback.knob_shadow),
    };
    let accents = std::array::from_fn(|idx| {
        variant
            .accents
            .get(idx)
            .and_then(|value| rune::hex(value))
            .unwrap_or_else(|| tok::accent(idx, dark))
    });
    ActiveTheme {
        dark,
        theme,
        accents,
    }
}

fn resolve_choice(
    choice: &AppearanceChoice,
    schemes: &[ColorScheme],
    system_dark: bool,
) -> ActiveTheme {
    let dark = resolve_dark(choice.theme, system_dark);
    let scheme = choice.color_scheme.as_deref().and_then(|id| {
        schemes
            .iter()
            .find(|scheme| scheme.id == id)
            .or_else(|| builtin_color_scheme(id))
    });
    match scheme {
        Some(scheme) => scheme_active(scheme, dark),
        None => builtin_active(choice.theme, system_dark),
    }
}

/// Activates the previewed or persisted appearance and density for the current render pass.
pub(super) fn activate(state: &AppState) -> bool {
    let system_dark = SYSTEM_DARK.with(Cell::get);
    let ui = &state.settings.ui;
    let choice = state
        .appearance_preview
        .clone()
        .unwrap_or_else(|| AppearanceChoice::from_ui(ui));
    let active = resolve_choice(&choice, &state.color_schemes, system_dark);
    let dark = active.dark;
    ACTIVE.with(|cell| *cell.borrow_mut() = Some(active));
    ACTIVE_DENSITY.with(|cell| cell.set(ui.density));
    dark
}

fn with_active<R>(f: impl FnOnce(ActiveTheme) -> R) -> R {
    ACTIVE.with(|cell| {
        let active = *cell.borrow();
        f(active.unwrap_or_else(|| builtin_active(UiTheme::Dark, false)))
    })
}

pub(crate) fn current_dark() -> bool {
    with_active(|active| active.dark)
}

/// Returns the active Rune theme tokens for the current render pass.
pub(crate) fn current_theme() -> Theme {
    with_active(|active| active.theme)
}

/// Returns an accent color resolved for the active theme.
pub(crate) fn current_accent(index: usize) -> Color {
    with_active(|active| active.accents[index % ACCENT_COUNT])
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

/// Builds a complete color scheme initialized from Rune's built-in palettes.
pub fn template_color_scheme(id: impl Into<String>, name: impl Into<String>) -> ColorScheme {
    ColorScheme {
        schema_version: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
        id: id.into(),
        name: name.into(),
        dark: builtin_variant(true),
        light: builtin_variant(false),
    }
}

fn builtin_variant(dark: bool) -> ThemeVariant {
    let t = tok::theme(dark);
    let mut colors = ThemeColors::default();
    let values = [
        ("bg", t.bg),
        ("card", t.card),
        ("card_border", t.card_border),
        ("text", t.text),
        ("text_secondary", t.text_secondary),
        ("separator", t.separator),
        ("control_track", t.control_track),
        ("control_off", t.control_off),
        ("indicator", t.indicator),
        ("knob", t.knob),
        ("hover", t.hover),
        ("press", t.press),
        ("shadow", t.shadow),
        ("shadow_soft", t.shadow_soft),
        ("edge", t.edge),
        ("knob_shadow", t.knob_shadow),
    ];
    for (key, color) in values {
        if let Some(slot) = colors.get_mut(key) {
            *slot = color.hex();
        }
    }
    ThemeVariant {
        colors,
        accents: (0..ACCENT_COUNT)
            .map(|idx| tok::accent(idx, dark).hex())
            .collect(),
    }
}

#[cfg(test)]
mod tests;
