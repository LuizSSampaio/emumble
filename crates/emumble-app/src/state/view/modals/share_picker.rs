//! Start Screen Share picker popup with enumerated sources, label, password, and quality controls.

mod sources;

use super::super::super::theme;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use rune::tok;
use rune::{El, ScrollSpec, col, row};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, input_row, line, popup_shell, text_field};

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.share_picker.open {
        return None;
    }
    let picker = &s.share_picker;
    let mut body = Vec::new();
    if picker.loading {
        body.push(line(
            "share-picker-loading",
            "Enumerating monitors and windows...",
            true,
        ));
    }
    if let Some(err) = &picker.error {
        body.push(line("share-picker-error", err.clone(), false));
    }
    let mut source_list = col()
        .key("share-picker-sources")
        .w_full()
        .gap(4.0)
        .max_h(220.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if picker.sources.is_empty() && !picker.loading {
        source_list = source_list.child(line(
            "share-picker-empty",
            "No capture sources found. On Wayland, choose a source in the portal picker.",
            true,
        ));
    }
    for source in &picker.sources {
        source_list = source_list.child(sources::render_source(s, source));
    }
    body.push(source_list);
    body.push(line(
        "share-picker-selected",
        format!(
            "Selected Source: {}",
            picker.selected_source.as_deref().unwrap_or("(none)")
        ),
        false,
    ));
    let label_input = text_field(
        "share-picker-label",
        &picker.label_buf.edit,
        "Stream label",
        "Screen Share",
        false,
    )
    .on_edit(|s: &mut AppState| &mut s.share_picker.label_buf.edit)
    .on_input_change(|s: &mut AppState, _tx| {
        s.share_picker.sync_label();
    });
    body.push(input_row("share-picker-label", "Stream Label", label_input));

    let mut presets = row()
        .key("share-picker-presets")
        .gap(theme::current_space(tok::space::S1));
    for (preset, label, key) in [
        (VdoPreset::P720_30, "720p30", "720p30"),
        (VdoPreset::P720_60, "720p60", "720p60"),
        (VdoPreset::P1080_30, "1080p30", "1080p30"),
        (VdoPreset::P1080_60, "1080p60", "1080p60"),
        (VdoPreset::Source, "Source", "source"),
    ] {
        presets = presets.child(button(
            &format!("share-preset-{key}"),
            label,
            UiAction::SetSharePreset(preset),
        ));
    }
    body.push(line(
        "share-picker-quality",
        format!("Quality Preset: {:?}", picker.preset),
        true,
    ));
    body.push(presets);

    let mut encoders = row()
        .key("share-picker-encoders")
        .gap(theme::current_space(tok::space::S1));
    for (encoder, label, key) in [
        (VdoEncoderPreference::Auto, "Auto HW", "auto"),
        (VdoEncoderPreference::Nvenc, "NVENC", "nvenc"),
        (VdoEncoderPreference::Vaapi, "VAAPI", "vaapi"),
        (
            VdoEncoderPreference::MediaFoundation,
            "MediaFoundation",
            "mediafoundation",
        ),
        (VdoEncoderPreference::Software, "Software", "software"),
    ] {
        encoders = encoders.child(button(
            &format!("share-encoder-{key}"),
            label,
            UiAction::SetShareEncoder(encoder),
        ));
    }
    body.push(line(
        "share-picker-encoder",
        format!("Preferred Encoder: {:?}", picker.encoder),
        true,
    ));
    body.push(encoders);
    body.push(button(
        "share-picker-system-audio",
        if picker.include_system_audio {
            "Include System Audio: ON"
        } else {
            "Include System Audio: OFF"
        },
        UiAction::ToggleShareSystemAudio,
    ));

    let password_input = text_field(
        "share-picker-password",
        &picker.password_buf.edit,
        "Stream password",
        "Optional password (leave empty for public)",
        false,
    )
    .on_edit(|s: &mut AppState| &mut s.share_picker.password_buf.edit)
    .on_input_change(|s: &mut AppState, _tx| {
        s.share_picker.sync_password();
    })
    .on_submit(|s: &mut AppState, _tx| {
        s.dispatch(UiAction::StartSharing);
    });
    body.push(input_row(
        "share-picker-password",
        "Stream Password (optional)",
        password_input,
    ));

    body.push(
        row()
            .key("share-picker-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "share-start-button",
                "Start Sharing",
                UiAction::StartSharing,
            ))
            .child(button(
                "share-stop-button",
                "Stop Sharing",
                UiAction::StopSharing,
            ))
            .child(button(
                "share-picker-refresh",
                "Refresh Sources",
                UiAction::RefreshCaptureSources,
            ))
            .child(button(
                "share-picker-close",
                "Cancel",
                UiAction::CloseSharePicker,
            )),
    );
    Some(popup_shell(
        "share-picker-modal",
        "Start Screen Share",
        body,
        UiAction::CloseSharePicker,
        "share-screen-button",
    ))
}
