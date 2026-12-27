//! JSON-backed custom UI themes stored under `<config_dir>/themes/<id>.json`.

mod library;
mod model;

#[cfg(test)]
mod tests;

pub use library::{ThemeLibrary, theme_file_path};
pub use model::{
    ACCENT_COUNT, CURRENT_THEME_SCHEMA_VERSION, CustomTheme, ThemeAppearance, ThemeChoice,
    ThemeColors, validate_hex_color, validate_theme_id,
};
