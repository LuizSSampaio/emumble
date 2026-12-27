//! Start Screen Share picker modal with enumerated monitors/windows and quality controls.

use super::super::super::theme;
use emumble_core::CaptureSourceDto;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use rune::tok;
use rune::{El, Pixels, SurfaceFit, col, el, row};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{badge, button, line, modal_shell};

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
    let mut sources = col().key("share-picker-sources").w_full().gap(4.0);
    if picker.sources.is_empty() && !picker.loading {
        sources = sources.child(line(
            "share-picker-empty",
            "No capture sources found. On Wayland, choose a source in the portal picker.",
            true,
        ));
    }
    for source in &picker.sources {
        sources = sources.child(render_source(s, source));
    }
    body.push(sources);
    body.push(line(
        "share-picker-selected",
        format!(
            "Selected Source: {}",
            picker.selected_source.as_deref().unwrap_or("(none)")
        ),
        false,
    ));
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
    body.push(line(
        "share-picker-password",
        format!(
            "Stream Password: {}",
            if picker.password.is_empty() {
                "(none)".to_owned()
            } else {
                "*".repeat(picker.password.chars().count())
            }
        ),
        true,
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
    Some(modal_shell(
        "share-picker-modal",
        "Start Screen Share",
        body,
        UiAction::CloseSharePicker,
    ))
}

fn render_source(s: &AppState, source: &CaptureSourceDto) -> El {
    let t = theme::current_theme();
    let selected = s.share_picker.selected_source.as_deref() == Some(source.id.as_str());
    let mut card = row()
        .key(format!("capture-source-{}", source.id))
        .w_full()
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(
            1.0,
            if selected {
                theme::current_accent(4)
            } else {
                t.card_border
            },
        );
    if let Some(thumb) = &source.thumbnail
        && !thumb.rgba8.is_empty()
    {
        let pixels = Pixels::from_shared(
            thumb.width,
            thumb.height,
            std::sync::Arc::from(thumb.rgba8.clone()),
        );
        card = card.child(
            el().key(format!("capture-source-thumb-{}", source.id))
                .size(160.0, 90.0)
                .radius(tok::radius::SM)
                .pixels_fit(&pixels, SurfaceFit::Fit),
        );
    }
    card = card
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(line(
                    &format!("capture-source-title-{}", source.id),
                    source.title.clone(),
                    false,
                ))
                .child(line(
                    &format!("capture-source-meta-{}", source.id),
                    format!(
                        "{:?} | {}x{} | {}",
                        source.kind, source.width, source.height, source.id
                    ),
                    true,
                )),
        )
        .child(badge(
            &format!("capture-source-kind-{}", source.id),
            if selected { "Selected" } else { "Select" },
            theme::current_accent(4),
            t.card,
        ))
        .child(button(
            &format!("capture-source-select-{}", source.id),
            "Use Source",
            UiAction::SelectShareSource(source.id.clone()),
        ));
    card
}
