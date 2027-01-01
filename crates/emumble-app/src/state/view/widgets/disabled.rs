//! Disabled-control palette and grayscale treatment for Rune shell controls.

use rune::{Color, El};

use crate::state::theme;

/// Removes OKLCH chroma so a themed colour renders as a neutral gray.
pub(crate) fn grayscale(color: Color) -> Color {
    let [l, _, _, a] = color.to_oklab();
    Color::from_oklab([l, 0.0, 0.0, a])
}

/// Neutral track fill used by disabled controls.
pub(crate) fn fill() -> Color {
    grayscale(theme::current_theme().control_off)
}

/// Neutral border used by disabled controls.
pub(crate) fn border() -> Color {
    grayscale(theme::current_theme().card_border)
}

/// Neutral label/icon colour used by disabled controls.
pub(crate) fn text() -> Color {
    grayscale(theme::current_theme().text_secondary)
}

/// Grayscales an authored accent/icon colour while preserving its lightness and alpha.
pub(crate) fn color(color: Color) -> Color {
    grayscale(color)
}

/// Marks `el` disabled and applies grayscale/dimming to its rendered subtree.
pub(crate) fn apply(el: El, disabled: bool) -> El {
    if disabled {
        el.disabled(true).grayscale(1.0).opacity(0.62)
    } else {
        el
    }
}
