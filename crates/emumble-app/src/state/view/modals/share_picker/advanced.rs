//! Advanced label, encoder preference, and password fields for the Start Screen Share popup.

use emumble_core::config::VdoEncoderPreference;
use rune::tok;
use rune::{El, row};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::super::super::context_menu::attach_text_edit_menu;
use super::super::super::widgets::{choice_button, input_row, line, text_field};

pub(super) fn render_advanced(s: &AppState, body: &mut Vec<El>) {
    let picker = &s.share_picker;
    let label_input = attach_text_edit_menu(
        text_field(
            "share-picker-label",
            &picker.label_buf.edit,
            "Stream label",
            "Screen Share",
            false,
        )
        .on_edit(|s: &mut AppState| &mut s.share_picker.label_buf.edit)
        .on_input_change(|s: &mut AppState, _tx| {
            s.share_picker.sync_label();
        }),
        |s| Some(&mut s.share_picker.label_buf.edit),
        |s| s.share_picker.sync_label(),
    );
    body.push(input_row("share-picker-label", "Stream Label", label_input));

    let mut encoders = row()
        .key("share-picker-encoders")
        .gap(theme::current_space(tok::space::S1))
        .flex_wrap();
    for (encoder, label, key) in [
        (VdoEncoderPreference::Auto, "Auto HW", "auto"),
        (VdoEncoderPreference::Nvenc, "NVENC", "nvenc"),
        (VdoEncoderPreference::Vaapi, "VAAPI", "vaapi"),
        (VdoEncoderPreference::Qsv, "QSV", "qsv"),
        (VdoEncoderPreference::Amf, "AMF", "amf"),
        (
            VdoEncoderPreference::MediaFoundation,
            "MediaFoundation",
            "mediafoundation",
        ),
        (VdoEncoderPreference::Software, "Software", "software"),
    ] {
        encoders = encoders.child(choice_button(
            &format!("share-encoder-{key}"),
            label,
            picker.encoder == encoder,
            UiAction::SetShareEncoder(encoder),
        ));
    }
    body.push(line(
        "share-picker-encoder",
        format!("Preferred Encoder: {:?}", picker.encoder),
        true,
    ));
    body.push(encoders);

    let password_input = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.share_picker.password_buf.edit),
        |s| s.share_picker.sync_password(),
    );
    body.push(input_row(
        "share-picker-password",
        "Stream Password (optional)",
        password_input,
    ));
}
