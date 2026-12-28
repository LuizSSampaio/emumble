//! Bundled read-only color schemes available without user JSON files.

use std::path::Path;
use std::sync::OnceLock;

use super::model::ColorScheme;

const BUNDLED: &[(&str, &str)] = &[
    ("catppuccin", include_str!("builtin/catppuccin.json")),
    ("gruvbox", include_str!("builtin/gruvbox.json")),
    ("nord", include_str!("builtin/nord.json")),
    ("rose-pine", include_str!("builtin/rose-pine.json")),
    ("solarized", include_str!("builtin/solarized.json")),
];

/// Returns all built-in color schemes in display order.
pub fn builtin_color_schemes() -> &'static [ColorScheme] {
    static SCHEMES: OnceLock<Vec<ColorScheme>> = OnceLock::new();
    SCHEMES.get_or_init(|| {
        BUNDLED
            .iter()
            .map(|(id, raw)| {
                let path = Path::new("builtin").join(format!("{id}.json"));
                ColorScheme::from_json_str(raw, &path)
                    .unwrap_or_else(|err| panic!("invalid bundled color scheme '{id}': {err}"))
            })
            .collect()
    })
}

/// Returns one built-in color scheme by id.
pub fn builtin_color_scheme(id: &str) -> Option<&'static ColorScheme> {
    builtin_color_schemes()
        .iter()
        .find(|scheme| scheme.id == id)
}

/// Returns whether `id` names a bundled color scheme.
pub fn is_builtin_color_scheme(id: &str) -> bool {
    builtin_color_scheme(id).is_some()
}
