use super::ConfigStore;
use crate::config::{ColorScheme, ColorSchemeLibrary, color_scheme_file_path};
use crate::error::Result;
use crate::storage::{self, FileSensitivity};

impl ConfigStore {
    /// Returns all loaded color schemes sorted by display name.
    pub fn color_schemes(&self) -> &[ColorScheme] {
        self.color_schemes.schemes()
    }

    pub fn color_scheme(&self, id: &str) -> Option<&ColorScheme> {
        self.color_schemes.get(id)
    }

    /// Validates, atomically writes `<schemes_dir>/<id>.json`, and updates the in-memory catalog.
    pub fn save_color_scheme(&mut self, scheme: ColorScheme) -> Result<()> {
        scheme.validate()?;
        let path = color_scheme_file_path(&self.paths.color_schemes_dir(), &scheme.id)?;
        let content = scheme.to_json_string()?;
        storage::write_atomic(&path, content.as_bytes(), FileSensitivity::Standard)?;
        self.color_schemes.upsert(scheme)
    }

    /// Deletes `<schemes_dir>/<id>.json`, returning `true` when a scheme was removed.
    pub fn delete_color_scheme(&mut self, id: &str) -> Result<bool> {
        let path = color_scheme_file_path(&self.paths.color_schemes_dir(), id)?;
        let existed = self.color_schemes.get(id).is_some();
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(crate::error::EmumbleError::storage_io(path, err)),
        }
        self.color_schemes.remove(id);
        Ok(existed)
    }

    /// Reloads the color scheme library from disk without touching other configuration.
    pub fn reload_color_schemes(&mut self) -> Result<()> {
        self.color_schemes = ColorSchemeLibrary::load_from_dir(&self.paths.color_schemes_dir())?;
        Ok(())
    }
}
