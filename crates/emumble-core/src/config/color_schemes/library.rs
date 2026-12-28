//! In-memory catalog of color schemes loaded from a directory of JSON files.

use std::io;
use std::path::{Path, PathBuf};

use super::model::ColorScheme;
use crate::error::{EmumbleError, Result};

/// Sorted collection of validated color schemes keyed by their unique `id`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColorSchemeLibrary {
    schemes: Vec<ColorScheme>,
}

impl ColorSchemeLibrary {
    /// Loads every `*.json` scheme file in `dir`. A missing directory yields an empty library.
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
            let scheme = ColorScheme::from_json_str(&raw, &path)?;
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| {
                    EmumbleError::config_parse(&path, "scheme file name is not valid UTF-8")
                })?;
            if stem != scheme.id {
                return Err(EmumbleError::config_parse(
                    &path,
                    format!(
                        "color scheme id {:?} does not match file name {:?}",
                        scheme.id, stem
                    ),
                ));
            }
            if library.get(&scheme.id).is_some() {
                return Err(EmumbleError::validation(format!(
                    "duplicate color scheme id '{}'",
                    scheme.id
                )));
            }
            library.schemes.push(scheme);
        }
        library.sort();
        Ok(library)
    }

    pub fn schemes(&self) -> &[ColorScheme] {
        &self.schemes
    }

    pub fn get(&self, id: &str) -> Option<&ColorScheme> {
        self.schemes.iter().find(|scheme| scheme.id == id)
    }

    /// Validates and inserts (or replaces) `scheme`, keeping schemes sorted by display name.
    pub fn upsert(&mut self, scheme: ColorScheme) -> Result<()> {
        scheme.validate()?;
        if let Some(existing) = self.schemes.iter_mut().find(|item| item.id == scheme.id) {
            *existing = scheme;
        } else {
            self.schemes.push(scheme);
        }
        self.sort();
        Ok(())
    }

    /// Removes a scheme by id, returning it when present.
    pub fn remove(&mut self, id: &str) -> Option<ColorScheme> {
        let pos = self.schemes.iter().position(|scheme| scheme.id == id)?;
        Some(self.schemes.remove(pos))
    }

    fn sort(&mut self) {
        self.schemes.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

/// Returns the canonical JSON path for a validated color scheme id inside `dir`.
pub fn color_scheme_file_path(dir: &Path, id: &str) -> Result<PathBuf> {
    super::model::validate_theme_id(id)?;
    Ok(dir.join(format!("{id}.json")))
}
