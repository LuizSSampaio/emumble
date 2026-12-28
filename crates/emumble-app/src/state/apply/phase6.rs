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
            let changed = state.settings != settings;
            state.settings = settings.clone();
            if !state.settings_panel.dirty {
                state.settings_panel.draft = settings;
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
        AppEvent::CaptureSourcesUpdated { sources } => state.apply_capture_sources(sources),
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
