//! Emoji picker grid for inserting Unicode emoji into the chat composer.

use rune::tok::{self, type_};
use rune::{Color, El, col, el, icon, row, text};

use super::super::super::theme;
use super::super::super::{AppState, UiAction};
use super::super::icons;

const COLUMNS: usize = 8;
const PICKER_WIDTH: f32 = 320.0;

const EMOJIS: &[(&str, &str)] = &[
    ("smile", "😀"),
    ("joy", "😂"),
    ("smile-heart", "🥰"),
    ("cool", "😎"),
    ("wink", "😉"),
    ("thinking", "🤔"),
    ("cry", "😭"),
    ("party", "🎉"),
    ("heart", "❤️"),
    ("thumbs-up", "👍"),
    ("thumbs-down", "👎"),
    ("clap", "👏"),
    ("pray", "🙏"),
    ("fire", "🔥"),
    ("rocket", "🚀"),
    ("eyes", "👀"),
    ("wave", "👋"),
    ("hundred", "💯"),
    ("check", "✅"),
    ("cross", "❌"),
    ("rofl", "🤣"),
    ("heart-eyes", "😍"),
    ("sweat", "😅"),
    ("laugh", "😆"),
    ("wow", "😮"),
    ("sad", "😢"),
    ("angry", "😡"),
    ("handshake", "🤝"),
    ("star", "⭐"),
    ("sparkles", "✨"),
    ("tada", "🎊"),
    ("coffee", "☕"),
];

/// Renders the inline emoji picker shown above the composer while open.
pub(super) fn render_picker() -> El {
    let t = theme::current_theme();
    let mut picker = col()
        .key("chat-emoji-picker")
        .role("group")
        .label("Emoji picker")
        .w(PICKER_WIDTH)
        .max_w_full()
        .gap(theme::current_space(tok::space::S1))
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(8.0, 24.0, t.shadow)
        .on_escape(|s: &mut AppState, _tx| {
            if s.chat.emoji_picker_open {
                s.dispatch(UiAction::ToggleEmojiPicker);
            }
        })
        .child(picker_header());
    for chunk in EMOJIS.chunks(COLUMNS) {
        let mut grid_row = row()
            .key(format!("chat-emoji-row-{}", picker_row_key(chunk)))
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap();
        for &(name, emoji) in chunk {
            grid_row = grid_row.child(emoji_button(name, emoji));
        }
        picker = picker.child(grid_row);
    }
    picker
}

fn picker_header() -> El {
    let t = theme::current_theme();
    row()
        .key("chat-emoji-header")
        .w_full()
        .items_center()
        .justify_between()
        .gap(theme::current_space(tok::space::S1))
        .child(
            text("Emoji")
                .key("chat-emoji-title")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(close_button())
}

fn close_button() -> El {
    let t = theme::current_theme();
    el().key("chat-emoji-close")
        .role("button")
        .label("Close emoji picker")
        .help("Close emoji picker")
        .focusable(true)
        .w(24.0)
        .h(24.0)
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.press)
        .on_press(|s: &mut AppState| {
            s.dispatch(UiAction::ToggleEmojiPicker);
        })
        .child(
            icon(&icons::CLOSE, 12.0)
                .key("chat-emoji-close-icon")
                .color(theme::current_accent(2)),
        )
}

fn picker_row_key(chunk: &[(&'static str, &'static str)]) -> &'static str {
    chunk.first().map(|(name, _)| *name).unwrap_or("empty")
}

fn emoji_button(name: &'static str, emoji: &'static str) -> El {
    let t = theme::current_theme();
    el().key(format!("chat-emoji-{name}"))
        .role("button")
        .label(emoji)
        .help(format!("Insert {name}"))
        .focusable(true)
        .w(34.0)
        .h(30.0)
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.press)
        .child(text(emoji).font(type_::BODY).color(t.text))
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::InsertEmoji(emoji.to_owned()));
        })
}
