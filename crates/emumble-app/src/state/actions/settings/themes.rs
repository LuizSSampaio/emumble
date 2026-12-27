//! Theme preview, editor, and custom theme library actions.

use emumble_core::config::{ThemeAppearance, ThemeChoice, UiTheme};
use emumble_core::{BackendCommand, NoticeLevel};

use super::super::super::models::ThemeEditorState;
use super::super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::PreviewTheme(choice) => {
            if state.theme_preview.as_ref() == Some(&choice) {
                return false;
            }
            state.theme_preview = Some(choice);
            true
        }
        UiAction::ClearThemePreview(choice) => {
            if state.theme_preview.as_ref() != Some(&choice) {
                return false;
            }
            state.theme_preview = None;
            true
        }
        UiAction::OpenNewThemeEditor => {
            let appearance = state
                .settings_panel
                .draft
                .ui
                .custom_theme
                .as_deref()
                .and_then(|id| state.custom_themes.iter().find(|theme| theme.id == id))
                .map(|theme| theme.appearance)
                .unwrap_or_else(|| {
                    if state.settings_panel.draft.ui.theme == UiTheme::Light {
                        ThemeAppearance::Light
                    } else {
                        ThemeAppearance::Dark
                    }
                });
            state.theme_editor = Some(ThemeEditorState::new("New Theme", appearance));
            state.theme_preview = None;
            state.settings_panel.search.clear();
            state.settings_panel.save_error = None;
            true
        }
        UiAction::OpenThemeEditor(id) => {
            let Some(theme) = state
                .custom_themes
                .iter()
                .find(|theme| theme.id == id)
                .cloned()
            else {
                return false;
            };
            state.theme_editor = Some(ThemeEditorState::from_custom(&theme));
            state.theme_preview = None;
            state.settings_panel.search.clear();
            state.settings_panel.save_error = None;
            true
        }
        UiAction::CloseThemeEditor => state.theme_editor.take().is_some(),
        UiAction::SetThemeEditorAppearance(appearance) => {
            let Some(editor) = state.theme_editor.as_mut() else {
                return false;
            };
            if editor.appearance == appearance {
                return false;
            }
            editor.appearance = appearance;
            editor.error = None;
            true
        }
        UiAction::SaveCustomTheme => save_theme(state),
        UiAction::DeleteCustomTheme(id) => delete_theme(state, &id),
        _ => unreachable!("non-theme action routed to settings::themes"),
    }
}

fn save_theme(state: &mut AppState) -> bool {
    let Some(active) = state.theme_editor.as_mut() else {
        return false;
    };
    active.sync_all();
    let editor = active.clone();
    let theme = match editor.build_theme(&state.custom_themes) {
        Ok(theme) => theme,
        Err(message) => {
            if let Some(active) = state.theme_editor.as_mut() {
                active.error = Some(message);
            }
            return true;
        }
    };
    let id = theme.id.clone();
    let name = theme.name.clone();
    if let Some(existing) = state
        .custom_themes
        .iter_mut()
        .find(|item| item.id == theme.id)
    {
        *existing = theme.clone();
    } else {
        state.custom_themes.push(theme.clone());
    }
    sort_themes(&mut state.custom_themes);

    let mut next = state.settings_panel.draft.clone();
    next.ui.custom_theme = Some(id);
    next.ui.theme = match theme.appearance {
        ThemeAppearance::Dark => UiTheme::Dark,
        ThemeAppearance::Light => UiTheme::Light,
    };
    state.settings_panel.draft = next;
    state.settings_panel.dirty = state.settings_panel.draft != state.settings;
    state.settings_panel.save_error = None;
    state.theme_editor = None;
    state.theme_preview = None;
    state.queue_command(BackendCommand::SaveCustomTheme(theme));
    state.push_notification(NoticeLevel::Info, format!("Saved custom theme '{name}'."));
    true
}

fn delete_theme(state: &mut AppState, id: &str) -> bool {
    let Some(index) = state.custom_themes.iter().position(|theme| theme.id == id) else {
        return false;
    };
    let removed = state.custom_themes.remove(index);
    if state
        .theme_editor
        .as_ref()
        .is_some_and(|editor| editor.original_id.as_deref() == Some(id))
    {
        state.theme_editor = None;
    }
    if matches!(&state.theme_preview, Some(ThemeChoice::Custom(preview)) if preview == id) {
        state.theme_preview = None;
    }
    let active_changed = state.settings.ui.custom_theme.as_deref() == Some(id);
    if active_changed {
        state.settings.ui.custom_theme = None;
    }
    if state.settings_panel.draft.ui.custom_theme.as_deref() == Some(id) {
        state.settings_panel.draft.ui.custom_theme = None;
        state.settings_panel.dirty = state.settings_panel.draft != state.settings;
    }
    state.queue_command(BackendCommand::DeleteCustomTheme { id: id.to_owned() });
    if active_changed {
        let snapshot = state.settings.clone();
        state.queue_command(BackendCommand::ApplySettings(snapshot));
    }
    state.push_notification(
        NoticeLevel::Info,
        format!("Deleted custom theme '{}'.", removed.name),
    );
    true
}

fn sort_themes(themes: &mut [emumble_core::config::CustomTheme]) {
    themes.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}
