//! Start Screen Share picker popup with display selection, quality, and optional advanced fields.

mod advanced;
mod quality;
mod sources;

use super::super::super::theme;
use rune::tok;
use rune::{El, ScrollSpec, col, row};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{
    button, button_enabled, choice_button, line, popup_shell, primary_button_enabled,
};

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.share_picker.open {
        return None;
    }
    let picker = &s.share_picker;
    let show_advanced = picker.show_advanced || s.settings.ui.show_advanced_screen_share;
    let native_selector = picker.has_native_display_selector;
    let mut body = Vec::new();
    if let Some(err) = &picker.error {
        body.push(line("share-picker-error", err.clone(), false));
    }

    if native_selector {
        body.push(line(
            "share-picker-native-selector-note",
            "Your system's display selector will open when sharing starts.",
            true,
        ));
    } else {
        if picker.loading {
            body.push(line(
                "share-picker-loading",
                "Finding displays and windows...",
                true,
            ));
        }
        let mut source_list = col()
            .key("share-picker-sources")
            .w_full()
            .gap(4.0)
            .max_h(if show_advanced { 160.0 } else { 220.0 })
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        if picker.sources.is_empty() && !picker.loading {
            source_list = source_list.child(line(
                "share-picker-empty",
                "No displays or windows found. Try refreshing.",
                true,
            ));
        }
        for source in &picker.sources {
            source_list = source_list.child(sources::render_source(s, source, show_advanced));
        }
        body.push(source_list);
        if show_advanced {
            body.push(line(
                "share-picker-selected",
                format!(
                    "Selected Source: {}",
                    picker.selected_source.as_deref().unwrap_or("(none)")
                ),
                false,
            ));
        }
    }

    quality::render_quality(s, &mut body);

    body.push(choice_button(
        "share-picker-system-audio",
        if picker.include_system_audio {
            "Share Desktop Audio: On"
        } else {
            "Share Desktop Audio: Off"
        },
        picker.include_system_audio,
        UiAction::ToggleShareSystemAudio,
    ));

    if !s.settings.ui.show_advanced_screen_share {
        body.push(button(
            "share-picker-advanced-toggle",
            if picker.show_advanced {
                "Hide Advanced Options"
            } else {
                "Advanced Options"
            },
            UiAction::ToggleSharePickerAdvanced,
        ));
    }

    if show_advanced {
        advanced::render_advanced(s, &mut body);
    }

    let mut actions = row()
        .key("share-picker-actions")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .flex_wrap()
        .child(primary_button_enabled(
            "share-start-button",
            "Start Sharing",
            UiAction::StartSharing,
            native_selector || picker.selected_source.is_some(),
        ));
    if s.has_active_local_share() {
        actions = actions.child(button(
            "share-stop-button",
            "Stop Sharing",
            UiAction::StopSharing,
        ));
    }
    if !native_selector {
        actions = actions.child(button_enabled(
            "share-picker-refresh",
            "Refresh Displays",
            UiAction::RefreshCaptureSources,
            !picker.loading,
        ));
    }
    actions = actions.child(button(
        "share-picker-close",
        "Cancel",
        UiAction::CloseSharePicker,
    ));
    body.push(actions);
    Some(popup_shell(
        "share-picker-modal",
        "Share Screen",
        body,
        UiAction::CloseSharePicker,
        "share-screen-button",
    ))
}
