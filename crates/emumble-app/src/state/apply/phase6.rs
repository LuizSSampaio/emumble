//! Phase 6 bookmarks, settings, capture sources, and chat routing reducers.

use emumble_core::{AppEvent, SanitizedTextMessage};

use super::super::models::message_tab;
use super::super::{AppState, ChatTab};

pub(super) fn classify_chat_tab(msg: &SanitizedTextMessage) -> ChatTab {
    message_tab(msg)
}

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
        AppEvent::CaptureSourcesUpdated { sources } => {
            let changed = state.capture_sources != sources || state.share_picker.sources != sources;
            state.capture_sources = sources.clone();
            state.share_picker.sources = sources;
            state.share_picker.loading = false;
            if let Some(selected) = state.share_picker.selected_source.as_deref()
                && !state
                    .share_picker
                    .sources
                    .iter()
                    .any(|source| source.id == selected)
            {
                state.share_picker.selected_source = None;
            }
            changed
        }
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
