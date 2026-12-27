//! Editable form state for creating and customizing JSON themes inside Settings.

use std::fmt;

use emumble_core::config::{
    ACCENT_COUNT, CURRENT_THEME_SCHEMA_VERSION, CustomTheme, ThemeAppearance, ThemeColors,
};

use super::super::theme;
use super::shell_fields::FieldBuffer;

/// In-place editor state for a new or existing custom theme.
#[derive(Clone)]
pub struct ThemeEditorState {
    pub original_id: Option<String>,
    pub id: String,
    pub name: String,
    pub appearance: ThemeAppearance,
    pub colors: ThemeColors,
    pub accents: Vec<String>,
    pub error: Option<String>,
    pub(crate) name_buf: FieldBuffer,
    pub(crate) color_bufs: Vec<FieldBuffer>,
    pub(crate) accent_bufs: Vec<FieldBuffer>,
}

impl ThemeEditorState {
    /// Opens an editor initialized from a built-in appearance template.
    pub fn new(name: impl Into<String>, appearance: ThemeAppearance) -> Self {
        let name = name.into();
        let template = theme::template_theme("new-theme", name.clone(), appearance);
        Self::from_theme(None, &template)
    }

    /// Opens an editor for an existing custom theme, preserving its id on save.
    pub fn from_custom(theme: &CustomTheme) -> Self {
        Self::from_theme(Some(theme.id.clone()), theme)
    }

    fn from_theme(original_id: Option<String>, theme: &CustomTheme) -> Self {
        let color_bufs = ThemeColors::FIELDS
            .iter()
            .map(|(key, _)| FieldBuffer::new(theme.colors.get(key).unwrap_or_default()))
            .collect();
        let accent_bufs = (0..ACCENT_COUNT)
            .map(|idx| FieldBuffer::new(theme.accents.get(idx).cloned().unwrap_or_default()))
            .collect();
        Self {
            original_id,
            id: theme.id.clone(),
            name: theme.name.clone(),
            appearance: theme.appearance,
            colors: theme.colors.clone(),
            accents: theme.accents.clone(),
            error: None,
            name_buf: FieldBuffer::new(theme.name.clone()),
            color_bufs,
            accent_bufs,
        }
    }

    pub(crate) fn sync_name(&mut self) {
        self.name_buf.sync_to(&mut self.name);
    }

    pub(crate) fn sync_color(&mut self, idx: usize) {
        if let (Some(buf), Some(&(key, _))) =
            (self.color_bufs.get_mut(idx), ThemeColors::FIELDS.get(idx))
            && let Some(slot) = self.colors.get_mut(key)
        {
            buf.sync_to(slot);
        }
    }

    pub(crate) fn sync_accent(&mut self, idx: usize) {
        if let (Some(buf), Some(slot)) = (self.accent_bufs.get_mut(idx), self.accents.get_mut(idx))
        {
            buf.sync_to(slot);
        }
    }

    pub(crate) fn sync_all(&mut self) {
        self.name_buf.reconcile(&mut self.name);
        for (idx, &(key, _)) in ThemeColors::FIELDS.iter().enumerate() {
            if let (Some(buf), Some(slot)) =
                (self.color_bufs.get_mut(idx), self.colors.get_mut(key))
            {
                buf.reconcile(slot);
            }
        }
        while self.accents.len() < ACCENT_COUNT {
            self.accents.push(String::new());
        }
        for idx in 0..ACCENT_COUNT {
            if let (Some(buf), Some(slot)) =
                (self.accent_bufs.get_mut(idx), self.accents.get_mut(idx))
            {
                buf.reconcile(slot);
            }
        }
    }

    /// Builds a validated theme using the existing id or a unique slug from the name.
    pub fn build_theme(&self, existing: &[CustomTheme]) -> Result<CustomTheme, String> {
        let id = self.original_id.clone().unwrap_or_else(|| {
            unique_theme_id(&self.name, existing.iter().map(|theme| theme.id.as_str()))
        });
        let theme = CustomTheme {
            schema_version: CURRENT_THEME_SCHEMA_VERSION,
            id,
            name: self.name.trim().to_owned(),
            appearance: self.appearance,
            colors: self.colors.clone(),
            accents: self.accents.iter().map(|c| c.trim().to_owned()).collect(),
        };
        theme.validate().map_err(|err| err.to_string())?;
        Ok(theme)
    }
}

impl PartialEq for ThemeEditorState {
    fn eq(&self, other: &Self) -> bool {
        self.original_id == other.original_id
            && self.id == other.id
            && self.name == other.name
            && self.appearance == other.appearance
            && self.colors == other.colors
            && self.accents == other.accents
            && self.error == other.error
    }
}

impl Eq for ThemeEditorState {}

impl fmt::Debug for ThemeEditorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThemeEditorState")
            .field("original_id", &self.original_id)
            .field("id", &self.id)
            .field("name", &self.name)
            .field("appearance", &self.appearance)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;

/// Generates a unique lowercase slug id from a theme display name.
pub fn unique_theme_id<'a>(name: &str, existing: impl Iterator<Item = &'a str>) -> String {
    let mut base = String::new();
    let mut pending_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !base.is_empty() {
                base.push('-');
            }
            pending_dash = false;
            base.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    while base.len() > 40 {
        base.pop();
    }
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        base.push_str("custom-theme");
    }
    let taken: Vec<&str> = existing.collect();
    if !taken.contains(&base.as_str()) {
        return base;
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !taken.contains(&candidate.as_str()) {
            return candidate;
        }
        suffix += 1;
    }
}
