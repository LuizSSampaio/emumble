//! Variant reset, cross-variant copy, and preset loading for the scheme editor.

use emumble_core::config::{ThemeVariantKind, builtin_color_scheme};

use super::ColorSchemeEditorState;
use crate::state::theme;

impl ColorSchemeEditorState {
    pub fn can_copy_other_variant(&self) -> bool {
        let (source, target) = match self.variant {
            ThemeVariantKind::Dark => (&self.light, &self.dark),
            ThemeVariantKind::Light => (&self.dark, &self.light),
        };
        *target != *source || self.error.is_some()
    }

    pub fn can_reset_variant(&self) -> bool {
        let template = theme::template_color_scheme("template", "Template");
        let reset = match self.variant {
            ThemeVariantKind::Dark => &template.dark,
            ThemeVariantKind::Light => &template.light,
        };
        let target = match self.variant {
            ThemeVariantKind::Dark => &self.dark,
            ThemeVariantKind::Light => &self.light,
        };
        *target != *reset || self.error.is_some()
    }

    pub fn can_apply_preset(&self, preset_id: &str) -> bool {
        let preset = if preset_id == "default" {
            theme::template_color_scheme("default", "Default")
        } else {
            let Some(scheme) = builtin_color_scheme(preset_id) else {
                return false;
            };
            scheme.clone()
        };
        self.dark != preset.dark || self.light != preset.light || self.error.is_some()
    }

    /// Copies the inactive variant's palette into the currently edited variant.
    pub(crate) fn copy_other_variant(&mut self) -> bool {
        self.sync_all();
        let (source, target) = match self.variant {
            ThemeVariantKind::Dark => (self.light.clone(), &mut self.dark),
            ThemeVariantKind::Light => (self.dark.clone(), &mut self.light),
        };
        let changed = *target != source || self.error.is_some();
        *target = source;
        self.error = None;
        self.load_buffers();
        changed
    }

    /// Restores the active variant to Rune's built-in default palette.
    pub(crate) fn reset_variant(&mut self) -> bool {
        let template = theme::template_color_scheme("template", "Template");
        let reset = match self.variant {
            ThemeVariantKind::Dark => template.dark,
            ThemeVariantKind::Light => template.light,
        };
        let target = match self.variant {
            ThemeVariantKind::Dark => &mut self.dark,
            ThemeVariantKind::Light => &mut self.light,
        };
        let changed = *target != reset || self.error.is_some();
        *target = reset;
        self.error = None;
        self.load_buffers();
        changed
    }

    /// Loads both variants from a built-in scheme id or `"default"`, keeping the name.
    pub(crate) fn apply_preset(&mut self, preset_id: &str) -> bool {
        let preset = if preset_id == "default" {
            theme::template_color_scheme("default", "Default")
        } else {
            let Some(scheme) = builtin_color_scheme(preset_id) else {
                return false;
            };
            scheme.clone()
        };
        let changed =
            self.dark != preset.dark || self.light != preset.light || self.error.is_some();
        self.dark = preset.dark;
        self.light = preset.light;
        self.error = None;
        self.load_buffers();
        changed
    }
}
