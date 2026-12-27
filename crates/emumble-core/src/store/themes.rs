use super::ConfigStore;
use crate::config::{CustomTheme, ThemeLibrary, theme_file_path};
use crate::error::Result;
use crate::storage::{self, FileSensitivity};

impl ConfigStore {
    /// Returns all loaded custom themes sorted by display name.
    pub fn custom_themes(&self) -> &[CustomTheme] {
        self.themes.themes()
    }

    pub fn custom_theme(&self, id: &str) -> Option<&CustomTheme> {
        self.themes.get(id)
    }

    /// Validates, atomically writes `<themes_dir>/<id>.json`, and updates the in-memory catalog.
    pub fn save_custom_theme(&mut self, theme: CustomTheme) -> Result<()> {
        theme.validate()?;
        let path = theme_file_path(&self.paths.themes_dir(), &theme.id)?;
        let content = theme.to_json_string()?;
        storage::write_atomic(&path, content.as_bytes(), FileSensitivity::Standard)?;
        self.themes.upsert(theme)
    }

    /// Deletes `<themes_dir>/<id>.json`, returning `true` when a theme was removed.
    pub fn delete_custom_theme(&mut self, id: &str) -> Result<bool> {
        let path = theme_file_path(&self.paths.themes_dir(), id)?;
        let existed = self.themes.get(id).is_some();
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(crate::error::EmumbleError::storage_io(path, err)),
        }
        self.themes.remove(id);
        Ok(existed)
    }

    /// Reloads the custom theme library from disk without touching other configuration.
    pub fn reload_themes(&mut self) -> Result<()> {
        self.themes = ThemeLibrary::load_from_dir(&self.paths.themes_dir())?;
        Ok(())
    }
}
