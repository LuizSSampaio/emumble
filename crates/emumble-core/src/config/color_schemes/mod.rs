//! JSON-backed color schemes stored under `<config_dir>/themes/<id>.json`.

mod builtin;
mod json;
mod library;
mod model;

#[cfg(test)]
mod tests;

pub use builtin::{builtin_color_scheme, builtin_color_schemes, is_builtin_color_scheme};
pub use library::{ColorSchemeLibrary, color_scheme_file_path};
pub use model::{
    ACCENT_COUNT, CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ColorScheme, ThemeColors, ThemeVariant,
    ThemeVariantKind, validate_hex_color, validate_theme_id,
};
