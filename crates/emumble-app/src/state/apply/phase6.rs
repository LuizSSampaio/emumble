//! Phase 6 bookmarks, settings, capture sources, and chat routing reducers.

use emumble_core::AppEvent;

use super::super::AppState;

pub(super) fn apply_phase6_event(state: &mut AppState, event: AppEvent) -> bool {
    match event {
        AppEvent::BookmarksUpdated(list) => {
            if state.bookmarks == list {
                false
            } else {
                state.bookmarks = list;
                true
            }
        }
        AppEvent::SettingsUpdated(settings) => {
            let prev_paused = state.is_local_preview_effectively_paused();
            let changed = state.settings != settings;
            state.settings = settings.clone();
            if !state.settings_panel.dirty {
                state.settings_panel.draft = settings;
            }
            let next_paused = state.is_local_preview_effectively_paused();
            if prev_paused != next_paused {
                state.queue_command(emumble_core::BackendCommand::SetLocalSharePreviewPaused(
                    next_paused,
                ));
            }
            changed
        }
        AppEvent::ColorSchemesUpdated(schemes) => {
            if state.color_schemes == schemes {
                false
            } else {
                state.color_schemes = schemes;
                true
            }
        }
        AppEvent::UpdateStatusChanged(status) => {
            if state.update_status == status {
                false
            } else {
                state.update_status = status;
                true
            }
        }
        AppEvent::CaptureSourcesUpdated {
            sources,
            has_native_display_selector,
        } => state.apply_capture_sources_update(sources, has_native_display_selector),
        AppEvent::CaptureThumbnailUpdated {
            source_id,
            thumbnail,
        } => {
            let mut changed = false;
            for source in state
                .capture_sources
                .iter_mut()
                .chain(state.share_picker.sources.iter_mut())
            {
                if source.id == source_id && source.thumbnail.as_ref() != Some(&thumbnail) {
                    source.thumbnail = Some(thumbnail.clone());
                    changed = true;
                }
            }
            changed
        }
        _ => false,
    }
}
