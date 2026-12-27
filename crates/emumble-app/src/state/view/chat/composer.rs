//! Chat composer with send/recall actions and server max-message-length warning.

use std::path::PathBuf;

use emumble_core::NoticeLevel;
use emumble_mumble::MAX_CHAT_IMAGE_BYTES;
use rune::file_dialog::FileDialogOptions;
use rune::tok::{self, type_};
use rune::{Align, Color, El, Tx, row, text_input};

use super::super::super::models::message_length_status;
use super::super::super::theme;
use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::{icon_action, icon_button, line};

pub(super) fn render_composer(s: &AppState) -> El {
    let t = theme::current_theme();
    let max_length = s
        .server_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.config.message_length);
    let (used, too_long) = message_length_status(&s.chat.composer, max_length);
    let mut composer = row()
        .key("chat-composer")
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(
            1.0,
            if too_long {
                theme::current_accent(2)
            } else {
                t.card_border
            },
        )
        .child(
            text_input(s.chat.composer_edit(), type_::BODY)
                .key("chat-composer-text")
                .placeholder("Type a message...", t.text_secondary)
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .align_y(Align::Center)
                .fill(Color::TRANSPARENT)
                .color(t.text)
                .on_edit(|s: &mut AppState| s.chat.composer_edit_mut())
                .on_input_change(|s: &mut AppState, _tx| {
                    s.chat.sync_composer_from_edit();
                })
                .on_input_paste(|s: &mut AppState, content, _tx| handle_image_paste(s, content))
                .on_submit(|s: &mut AppState, _tx| {
                    s.dispatch(UiAction::SendChat);
                }),
        )
        .child(attach_image_button())
        .child(icon_action(
            "chat-recall-older",
            "chat-recall-older-icon",
            &icons::ARROW_UP,
            t.text_secondary,
            UiAction::RecallOlder,
        ))
        .child(icon_action(
            "chat-recall-newer",
            "chat-recall-newer-icon",
            &icons::ARROW_DOWN,
            t.text_secondary,
            UiAction::RecallNewer,
        ))
        .child(icon_button(
            "chat-send-button",
            "chat-send-button-icon",
            "Send",
            &icons::SEND,
            theme::current_accent(4),
            UiAction::SendChat,
        ));

    if let Some(limit) = max_length.filter(|&limit| limit > 0) {
        composer = composer.child(line(
            "chat-length-warning",
            format!(
                "{used}/{limit} characters{}",
                if too_long { " — over limit" } else { "" }
            ),
            !too_long,
        ));
    }
    composer
}

fn attach_image_button() -> El {
    let t = theme::current_theme();
    rune::el()
        .key("chat-attach-image-button")
        .px(theme::current_space(tok::space::S2))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .label("Attach Image")
        .help("Attach Image")
        .child(
            rune::icon(&icons::IMAGE, 14.0)
                .key("chat-attach-image-button-icon")
                .color(theme::current_accent(4)),
        )
        .on_press(|_s: &mut AppState, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Send image to chat".to_owned(),
                ..Default::default()
            }
            .filter("Images", &["png", "jpg", "jpeg", "gif", "webp"]);
            tx.open_file(options, |s: &mut AppState, result, _| match result {
                Ok(Some(path)) => send_image_path(s, path),
                Ok(None) => {}
                Err(err) => {
                    s.push_notification(NoticeLevel::Warning, format!("Image picker failed: {err}"))
                }
            });
        })
}

pub(crate) fn handle_image_paste(state: &mut AppState, content: &rune::ClipboardContent) -> bool {
    let Some(image) = content.image() else {
        return false;
    };
    state.dispatch(UiAction::SendChatImage {
        bytes: image.png().to_vec(),
    });
    true
}

fn send_image_path(state: &mut AppState, path: PathBuf) {
    let too_large = std::fs::metadata(&path)
        .ok()
        .is_some_and(|meta| meta.len() > MAX_CHAT_IMAGE_BYTES as u64);
    if too_large {
        state.push_notification(
            NoticeLevel::Warning,
            "Image is empty or exceeds the maximum supported size.".to_owned(),
        );
        return;
    }
    match std::fs::read(&path) {
        Ok(bytes) => {
            state.dispatch(UiAction::SendChatImage { bytes });
        }
        Err(err) => state.push_notification(
            NoticeLevel::Error,
            format!("Failed to read image {}: {err}", path.display()),
        ),
    }
}
