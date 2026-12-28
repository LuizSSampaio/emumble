//! Chat composer with send/recall actions and server max-message-length warning.

use std::path::PathBuf;

use emumble_core::NoticeLevel;
use emumble_mumble::MAX_CHAT_IMAGE_BYTES;
use rune::file_dialog::FileDialogOptions;
use rune::tok::{self, type_};
use rune::{Align, Color, El, Tx, col, row, text_input};

use super::super::super::models::message_length_status;
use super::super::super::theme;
use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::{icon_hover_button, line};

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
        .child(emoji_button())
        .child(attach_image_button())
        .child(attach_gif_button())
        .child(icon_hover_button(
            "chat-send-button",
            "chat-send-button-icon",
            "Send",
            &icons::SEND,
            theme::current_accent(4),
            UiAction::SendChat,
        ));

    if too_long && let Some(limit) = max_length {
        composer = composer.child(line(
            "chat-length-warning",
            format!("{used}/{limit} characters — over limit"),
            false,
        ));
    }
    if s.chat.emoji_picker_open {
        return col()
            .key("chat-composer-area")
            .w_full()
            .gap(theme::current_space(tok::space::S1))
            .child(composer)
            .child(super::emoji::render_picker());
    }
    composer
}

fn emoji_button() -> El {
    icon_hover_button(
        "chat-emoji-button",
        "chat-emoji-button-icon",
        "Insert Emoji",
        &icons::SMILE,
        theme::current_accent(4),
        UiAction::ToggleEmojiPicker,
    )
}

fn attach_image_button() -> El {
    attach_media_button(
        "chat-attach-image-button",
        "Attach Image",
        "Send image to chat",
        "Images",
        &["png", "jpg", "jpeg", "gif", "webp"],
    )
}

fn attach_gif_button() -> El {
    attach_media_button(
        "chat-attach-gif-button",
        "Attach GIF",
        "Send GIF to chat",
        "GIFs",
        &["gif"],
    )
}

fn attach_media_button(
    key: &'static str,
    label: &'static str,
    title: &'static str,
    filter_name: &'static str,
    extensions: &'static [&'static str],
) -> El {
    let t = theme::current_theme();
    rune::el()
        .key(key)
        .px(theme::current_space(tok::space::S2))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .label(label)
        .help(label)
        .child(
            rune::icon(&icons::IMAGE, 14.0)
                .key(format!("{key}-icon"))
                .color(theme::current_accent(4)),
        )
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: title.to_owned(),
                ..Default::default()
            }
            .filter(filter_name, extensions);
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
