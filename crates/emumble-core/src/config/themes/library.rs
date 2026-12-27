//! In-memory catalog of custom themes loaded from a directory of JSON files.

use std::io;
use std::path::{Path, PathBuf};

use super::model::CustomTheme;
use crate::error::{EmumbleError, Result};

/// Sorted collection of validated custom themes keyed by their unique `id`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeLibrary {
    themes: Vec<CustomTheme>,
}

impl ThemeLibrary {
    /// Loads every `*.json` theme file in `dir`. A missing directory yields an empty library.
    pub fn load_from_dir(dir: &Path) -> Result<Self> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(EmumbleError::storage_io(dir, err)),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|err| EmumbleError::storage_io(dir, err))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("json") && path.is_file() {
                paths.push(path);
            }
        }
        paths.sort();

        let mut library = Self::default();
        for path in paths {
            let raw = std::fs::read_to_string(&path)
                .map_err(|err| EmumbleError::storage_io(&path, err))?;
            let theme = CustomTheme::from_json_str(&raw, &path)?;
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| {
                    EmumbleError::config_parse(&path, "theme file name is not valid UTF-8")
                })?;
            if stem != theme.id {
                return Err(EmumbleError::config_parse(
                    &path,
                    format!(
                        "theme id {:?} does not match file name {:?}",
                        theme.id, stem
                    ),
                ));
            }
            if library.get(&theme.id).is_some() {
                return Err(EmumbleError::validation(format!(
                    "duplicate custom theme id '{}'",
                    theme.id
                )));
            }
            library.themes.push(theme);
        }
        library.sort();
        Ok(library)
    }

    pub fn themes(&self) -> &[CustomTheme] {
        &self.themes
    }

    pub fn get(&self, id: &str) -> Option<&CustomTheme> {
        self.themes.iter().find(|theme| theme.id == id)
    }

    /// Validates and inserts (or replaces) `theme`, keeping themes sorted by display name.
    pub fn upsert(&mut self, theme: CustomTheme) -> Result<()> {
        theme.validate()?;
        if let Some(existing) = self.themes.iter_mut().find(|item| item.id == theme.id) {
            *existing = theme;
        } else {
            self.themes.push(theme);
        }
        self.sort();
        Ok(())
    }

    /// Removes a theme by id, returning it when present.
    pub fn remove(&mut self, id: &str) -> Option<CustomTheme> {
        let pos = self.themes.iter().position(|theme| theme.id == id)?;
        Some(self.themes.remove(pos))
    }

    fn sort(&mut self) {
        self.themes.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

/// Returns the canonical JSON path for a validated theme id inside `dir`.
pub fn theme_file_path(dir: &Path, id: &str) -> Result<PathBuf> {
    super::model::validate_theme_id(id)?;
    Ok(dir.join(format!("{id}.json")))
}
