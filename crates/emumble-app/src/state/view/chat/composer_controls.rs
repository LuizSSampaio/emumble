//! Chat composer toolbar buttons and image attachment helpers.

use std::path::PathBuf;

use emumble_core::NoticeLevel;
use emumble_mumble::MAX_CHAT_IMAGE_BYTES;
use rune::file_dialog::FileDialogOptions;
use rune::tok;
use rune::{Color, El, Icon, Tx, icon};

use super::super::super::theme;
use super::super::super::{AppState, UiAction};
use super::super::icons;

fn tool_button_shell(
    key: &str,
    icon_key: &str,
    label: &str,
    help: &str,
    glyph: &'static Icon,
    active: bool,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let fill = if active {
        accent.alpha(0.2)
    } else {
        Color::TRANSPARENT
    };
    let border = if active { accent } else { Color::TRANSPARENT };
    let icon_color = if active { accent } else { t.text_secondary };
    let hover = if active { accent.alpha(0.3) } else { t.hover };
    let press = if active { accent.alpha(0.38) } else { t.press };
    rune::el()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .help(help.to_owned())
        .checked(active)
        .focusable(true)
        .w(30.0)
        .h(30.0)
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(hover)
        .press(press)
        .child(icon(glyph, 15.0).key(icon_key.to_owned()).color(icon_color))
}

pub(super) fn emoji_button(open: bool) -> El {
    let help = if open {
        "Close emoji picker"
    } else {
        "Insert emoji into message"
    };
    tool_button_shell(
        "chat-emoji-button",
        "chat-emoji-button-icon",
        "Insert Emoji",
        help,
        &icons::SMILE,
        open,
    )
    .on_press(|s: &mut AppState| {
        s.dispatch(UiAction::ToggleEmojiPicker);
    })
}

struct MediaPicker {
    title: &'static str,
    filter_name: &'static str,
    extensions: &'static [&'static str],
}

pub(super) fn attach_image_button() -> El {
    attach_media_button(
        "chat-attach-image-button",
        "chat-attach-image-button-icon",
        "Attach Image",
        "Send an image to chat",
        &icons::IMAGE,
        MediaPicker {
            title: "Send image to chat",
            filter_name: "Images",
            extensions: &["png", "jpg", "jpeg", "gif", "webp"],
        },
    )
}

pub(super) fn attach_gif_button() -> El {
    attach_media_button(
        "chat-attach-gif-button",
        "chat-attach-gif-button-icon",
        "Attach GIF",
        "Send a GIF to chat",
        &icons::GIF,
        MediaPicker {
            title: "Send GIF to chat",
            filter_name: "GIFs",
            extensions: &["gif"],
        },
    )
}

fn attach_media_button(
    key: &'static str,
    icon_key: &'static str,
    label: &'static str,
    help: &'static str,
    glyph: &'static Icon,
    picker: MediaPicker,
) -> El {
    tool_button_shell(key, icon_key, label, help, glyph, false).on_press(
        move |_s: &mut AppState, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: picker.title.to_owned(),
                ..Default::default()
            }
            .filter(picker.filter_name, picker.extensions);
            tx.open_file(options, |s: &mut AppState, result, _| match result {
                Ok(Some(path)) => send_image_path(s, path),
                Ok(None) => {}
                Err(err) => {
                    s.push_notification(NoticeLevel::Warning, format!("Image picker failed: {err}"))
                }
            });
        },
    )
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
