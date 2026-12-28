//! Editable form state for creating and customizing JSON color schemes inside Settings.

use std::fmt;

use emumble_core::config::{
    ACCENT_COUNT, CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ColorScheme, ThemeColors, ThemeVariant,
    ThemeVariantKind, builtin_color_schemes,
};

mod colors;
mod tools;
mod unique;

pub use colors::contrast_report;
pub use unique::unique_color_scheme_id;

use super::super::theme;
use super::shell_fields::FieldBuffer;

/// In-place editor state for a new or existing color scheme.
#[derive(Clone)]
pub struct ColorSchemeEditorState {
    pub original_id: Option<String>,
    pub id: String,
    pub name: String,
    pub variant: ThemeVariantKind,
    pub dark: ThemeVariant,
    pub light: ThemeVariant,
    pub error: Option<String>,
    pub(crate) name_buf: FieldBuffer,
    pub(crate) color_bufs: Vec<FieldBuffer>,
    pub(crate) accent_bufs: Vec<FieldBuffer>,
}

impl ColorSchemeEditorState {
    /// Opens an editor initialized from built-in dark and light template palettes.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let template = theme::template_color_scheme("new-scheme", name);
        Self::from_scheme(None, &template)
    }

    /// Opens an editor for an existing color scheme, preserving its id on save.
    pub fn from_custom(scheme: &ColorScheme) -> Self {
        Self::from_scheme(Some(scheme.id.clone()), scheme)
    }

    fn from_scheme(original_id: Option<String>, scheme: &ColorScheme) -> Self {
        let mut editor = Self {
            original_id,
            id: scheme.id.clone(),
            name: scheme.name.clone(),
            variant: ThemeVariantKind::Dark,
            dark: scheme.dark.clone(),
            light: scheme.light.clone(),
            error: None,
            name_buf: FieldBuffer::new(scheme.name.clone()),
            color_bufs: Vec::new(),
            accent_bufs: Vec::new(),
        };
        editor.load_buffers();
        editor
    }

    pub(crate) fn active_variant(&self) -> &ThemeVariant {
        match self.variant {
            ThemeVariantKind::Dark => &self.dark,
            ThemeVariantKind::Light => &self.light,
        }
    }

    fn load_buffers(&mut self) {
        let (color_bufs, accent_bufs) = {
            let variant = self.active_variant();
            let color_bufs = ThemeColors::FIELDS
                .iter()
                .map(|(key, _)| FieldBuffer::new(variant.colors.get(key).unwrap_or_default()))
                .collect();
            let accent_bufs = (0..ACCENT_COUNT)
                .map(|idx| FieldBuffer::new(variant.accents.get(idx).cloned().unwrap_or_default()))
                .collect();
            (color_bufs, accent_bufs)
        };
        self.color_bufs = color_bufs;
        self.accent_bufs = accent_bufs;
    }

    pub(crate) fn sync_name(&mut self) {
        self.name_buf.sync_to(&mut self.name);
    }

    pub(crate) fn sync_color(&mut self, idx: usize) {
        let Some(&(key, _)) = ThemeColors::FIELDS.get(idx) else {
            return;
        };
        let variant = match self.variant {
            ThemeVariantKind::Dark => &mut self.dark,
            ThemeVariantKind::Light => &mut self.light,
        };
        if let (Some(buf), Some(slot)) = (self.color_bufs.get_mut(idx), variant.colors.get_mut(key))
        {
            buf.sync_to(slot);
        }
    }

    pub(crate) fn sync_accent(&mut self, idx: usize) {
        while self.accent_bufs.len() < ACCENT_COUNT {
            self.accent_bufs.push(FieldBuffer::new(String::new()));
        }
        let variant = match self.variant {
            ThemeVariantKind::Dark => &mut self.dark,
            ThemeVariantKind::Light => &mut self.light,
        };
        while variant.accents.len() < ACCENT_COUNT {
            variant.accents.push(String::new());
        }
        if let (Some(buf), Some(slot)) =
            (self.accent_bufs.get_mut(idx), variant.accents.get_mut(idx))
        {
            buf.sync_to(slot);
        }
    }

    pub(crate) fn sync_all(&mut self) {
        self.name_buf.reconcile(&mut self.name);
        while self.color_bufs.len() < ThemeColors::FIELDS.len() {
            self.color_bufs.push(FieldBuffer::new(String::new()));
        }
        while self.accent_bufs.len() < ACCENT_COUNT {
            self.accent_bufs.push(FieldBuffer::new(String::new()));
        }
        let variant = match self.variant {
            ThemeVariantKind::Dark => &mut self.dark,
            ThemeVariantKind::Light => &mut self.light,
        };
        for (idx, &(key, _)) in ThemeColors::FIELDS.iter().enumerate() {
            if let (Some(buf), Some(slot)) =
                (self.color_bufs.get_mut(idx), variant.colors.get_mut(key))
            {
                buf.reconcile(slot);
            }
        }
        while variant.accents.len() < ACCENT_COUNT {
            variant.accents.push(String::new());
        }
        for idx in 0..ACCENT_COUNT {
            if let (Some(buf), Some(slot)) =
                (self.accent_bufs.get_mut(idx), variant.accents.get_mut(idx))
            {
                buf.reconcile(slot);
            }
        }
    }

    /// Switches the editor to the dark or light variant, keeping buffered edits.
    pub(crate) fn set_variant(&mut self, kind: ThemeVariantKind) -> bool {
        if self.variant == kind {
            return false;
        }
        self.sync_all();
        self.variant = kind;
        self.error = None;
        self.load_buffers();
        true
    }

    /// Builds a validated scheme using the existing id or a unique slug from the name.
    pub fn build_scheme(&self, existing: &[ColorScheme]) -> Result<ColorScheme, String> {
        let id = self.original_id.clone().unwrap_or_else(|| {
            let builtin_ids = builtin_color_schemes()
                .iter()
                .map(|scheme| scheme.id.as_str());
            unique_color_scheme_id(
                &self.name,
                existing
                    .iter()
                    .map(|scheme| scheme.id.as_str())
                    .chain(builtin_ids),
            )
        });
        let mut dark = self.dark.clone();
        let mut light = self.light.clone();
        for variant in [&mut dark, &mut light] {
            variant.accents = variant
                .accents
                .iter()
                .map(|c| c.trim().to_owned())
                .collect();
        }
        let scheme = ColorScheme {
            schema_version: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
            id,
            name: self.name.trim().to_owned(),
            dark,
            light,
        };
        scheme.validate().map_err(|err| err.to_string())?;
        Ok(scheme)
    }
}

impl PartialEq for ColorSchemeEditorState {
    fn eq(&self, other: &Self) -> bool {
        self.original_id == other.original_id
            && self.id == other.id
            && self.name == other.name
            && self.variant == other.variant
            && self.dark == other.dark
            && self.light == other.light
            && self.error == other.error
    }
}

impl Eq for ColorSchemeEditorState {}

impl fmt::Debug for ColorSchemeEditorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ColorSchemeEditorState")
            .field("original_id", &self.original_id)
            .field("id", &self.id)
            .field("name", &self.name)
            .field("variant", &self.variant)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
