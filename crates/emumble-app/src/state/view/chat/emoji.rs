//! Emoji picker grid for inserting Unicode emoji into the chat composer.

use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use super::super::super::theme;
use super::super::super::{AppState, UiAction};

const COLUMNS: usize = 8;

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

/// Renders the inline emoji picker shown beneath the composer while open.
pub(super) fn render_picker() -> El {
    let t = theme::current_theme();
    let mut picker = col()
        .key("chat-emoji-picker")
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.card)
        .border(1.0, t.card_border);
    for chunk in EMOJIS.chunks(COLUMNS) {
        let mut grid_row = row()
            .key(format!("chat-emoji-row-{}", picker_row_key(chunk)))
            .gap(theme::current_space(tok::space::S1));
        for &(name, emoji) in chunk {
            grid_row = grid_row.child(emoji_button(name, emoji));
        }
        picker = picker.child(grid_row);
    }
    picker
}

fn picker_row_key(chunk: &[(&'static str, &'static str)]) -> &'static str {
    chunk.first().map(|(name, _)| *name).unwrap_or("empty")
}

fn emoji_button(name: &'static str, emoji: &'static str) -> El {
    let t = theme::current_theme();
    el().key(format!("chat-emoji-{name}"))
        .w(30.0)
        .h(28.0)
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .label(emoji)
        .help(emoji)
        .child(text(emoji).font(type_::BODY).color(t.text))
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::InsertEmoji(emoji.to_owned()));
        })
}
