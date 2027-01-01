//! Capture source row card renderer for the Start Screen Share picker popup.

use emumble_core::{CaptureSourceDto, CaptureSourceKindDto};
use rune::tok;
use rune::{El, Pixels, SurfaceFit, col, el, row};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::super::super::widgets::{badge, button_enabled, line};

pub(super) fn render_source(s: &AppState, source: &CaptureSourceDto, show_advanced: bool) -> El {
    let t = theme::current_theme();
    let selected = s.share_picker.selected_source.as_deref() == Some(source.id.as_str());
    let kind_label = match source.kind {
        CaptureSourceKindDto::Monitor => "Display",
        CaptureSourceKindDto::Window => "Window",
    };
    let meta = if show_advanced {
        format!(
            "{kind_label} · {}x{} · {}",
            source.width, source.height, source.id
        )
    } else {
        format!("{kind_label} · {}x{}", source.width, source.height)
    };
    let mut card = row()
        .key(format!("capture-source-{}", source.id))
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .flex_wrap()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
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
                .w(160.0)
                .max_w_full()
                .h(90.0)
                .radius(tok::radius::SM)
                .clip_rounded(tok::radius::SM)
                .pixels_fit(&pixels, SurfaceFit::Fit),
        );
    }
    card.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(line(
                &format!("capture-source-title-{}", source.id),
                source.title.clone(),
                false,
            ))
            .child(line(
                &format!("capture-source-meta-{}", source.id),
                meta,
                true,
            )),
    )
    .child(badge(
        &format!("capture-source-kind-{}", source.id),
        if selected { "Selected" } else { "Select" },
        theme::current_accent(4),
        t.card,
    ))
    .child(button_enabled(
        &format!("capture-source-select-{}", source.id),
        "Use",
        UiAction::SelectShareSource(source.id.clone()),
        !selected,
    ))
}
