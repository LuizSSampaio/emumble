//! Appearance preview, color scheme editor, and JSON scheme library actions.

use emumble_core::config::ColorScheme;
use emumble_core::{BackendCommand, NoticeLevel};

use super::super::super::models::ColorSchemeEditorState;
use super::super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::PreviewAppearance(choice) => {
            if state.appearance_preview.as_ref() == Some(&choice) {
                return false;
            }
            state.appearance_preview = Some(choice);
            true
        }
        UiAction::ClearAppearancePreview(choice) => {
            if state.appearance_preview.as_ref() != Some(&choice) {
                return false;
            }
            state.appearance_preview = None;
            true
        }
        UiAction::OpenNewColorSchemeEditor => {
            state.color_scheme_editor = Some(ColorSchemeEditorState::new("New Color Scheme"));
            state.appearance_preview = None;
            state.settings_panel.search.clear();
            state.settings_panel.save_error = None;
            true
        }
        UiAction::OpenColorSchemeEditor(id) => {
            let Some(scheme) = state
                .color_schemes
                .iter()
                .find(|scheme| scheme.id == id)
                .cloned()
            else {
                return false;
            };
            state.color_scheme_editor = Some(ColorSchemeEditorState::from_custom(&scheme));
            state.appearance_preview = None;
            state.settings_panel.search.clear();
            state.settings_panel.save_error = None;
            true
        }
        UiAction::CloseColorSchemeEditor => state.color_scheme_editor.take().is_some(),
        UiAction::SetColorSchemeEditorVariant(kind) => {
            let Some(editor) = state.color_scheme_editor.as_mut() else {
                return false;
            };
            editor.set_variant(kind)
        }
        UiAction::ColorSchemeEditorCopyOtherVariant => state
            .color_scheme_editor
            .as_mut()
            .is_some_and(ColorSchemeEditorState::copy_other_variant),
        UiAction::ColorSchemeEditorResetVariant => state
            .color_scheme_editor
            .as_mut()
            .is_some_and(ColorSchemeEditorState::reset_variant),
        UiAction::ColorSchemeEditorApplyPreset(preset_id) => state
            .color_scheme_editor
            .as_mut()
            .is_some_and(|editor| editor.apply_preset(&preset_id)),
        UiAction::SaveColorScheme => save_scheme(state),
        UiAction::DeleteColorScheme(id) => delete_scheme(state, &id),
        _ => unreachable!("non-color-scheme action routed to settings::color_schemes"),
    }
}

fn save_scheme(state: &mut AppState) -> bool {
    let Some(active) = state.color_scheme_editor.as_mut() else {
        return false;
    };
    active.sync_all();
    let editor = active.clone();
    let scheme = match editor.build_scheme(&state.color_schemes) {
        Ok(scheme) => scheme,
        Err(message) => {
            if let Some(active) = state.color_scheme_editor.as_mut() {
                active.error = Some(message);
            }
            return true;
        }
    };
    let id = scheme.id.clone();
    let name = scheme.name.clone();
    if let Some(existing) = state
        .color_schemes
        .iter_mut()
        .find(|item| item.id == scheme.id)
    {
        *existing = scheme.clone();
    } else {
        state.color_schemes.push(scheme.clone());
    }
    sort_schemes(&mut state.color_schemes);

    let mut next = state.settings_panel.draft.clone();
    next.ui.color_scheme = Some(id);
    state.settings_panel.draft = next;
    state.settings_panel.dirty = state.settings_panel.draft != state.settings;
    state.settings_panel.save_error = None;
    state.color_scheme_editor = None;
    state.appearance_preview = None;
    state.queue_command(BackendCommand::SaveColorScheme(Box::new(scheme)));
    state.push_notification(NoticeLevel::Info, format!("Saved color scheme '{name}'."));
    true
}

fn delete_scheme(state: &mut AppState, id: &str) -> bool {
    let Some(index) = state
        .color_schemes
        .iter()
        .position(|scheme| scheme.id == id)
    else {
        return false;
    };
    let removed = state.color_schemes.remove(index);
    if state
        .color_scheme_editor
        .as_ref()
        .is_some_and(|editor| editor.original_id.as_deref() == Some(id))
    {
        state.color_scheme_editor = None;
    }
    if state
        .appearance_preview
        .as_ref()
        .is_some_and(|preview| preview.color_scheme.as_deref() == Some(id))
    {
        state.appearance_preview = None;
    }
    let active_changed = state.settings.ui.color_scheme.as_deref() == Some(id);
    if active_changed {
        state.settings.ui.color_scheme = None;
    }
    if state.settings_panel.draft.ui.color_scheme.as_deref() == Some(id) {
        state.settings_panel.draft.ui.color_scheme = None;
        state.settings_panel.dirty = state.settings_panel.draft != state.settings;
    }
    state.queue_command(BackendCommand::DeleteColorScheme { id: id.to_owned() });
    if active_changed {
        let snapshot = state.settings.clone();
        state.queue_command(BackendCommand::ApplySettings(snapshot));
    }
    state.push_notification(
        NoticeLevel::Info,
        format!("Deleted color scheme '{}'.", removed.name),
    );
    true
}

fn sort_schemes(schemes: &mut [ColorScheme]) {
    schemes.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}
