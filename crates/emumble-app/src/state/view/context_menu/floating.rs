//! Reusable floating context-menu surface anchored to a pointer position.

use rune::tok::{self, type_};
use rune::{Align, El, Side, Tx, col, el, icon, row, text};

use super::super::super::{AppState, UiAction, theme};
use super::super::icons;

mod entry;

pub(crate) use entry::ContextMenuEntry;

const MENU_WIDTH: f32 = 246.0;
const WINDOW_MARGIN: f32 = 8.0;

/// Floating context menu positioned at a pointer anchor and clamped to the window.
pub(crate) struct FloatingContextMenu {
    key: String,
    title: String,
    position: [f32; 2],
    entries: Vec<ContextMenuEntry>,
}

impl FloatingContextMenu {
    pub fn new(key: impl Into<String>, title: impl Into<String>, position: [f32; 2]) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            position,
            entries: Vec::new(),
        }
    }

    pub fn push(&mut self, entry: ContextMenuEntry) {
        self.entries.push(entry);
    }

    pub fn into_el(self, close_action: UiAction) -> El {
        self.into_el_tx(move |s: &mut AppState, _tx: &mut Tx| {
            s.dispatch(close_action.clone());
        })
    }

    pub fn into_el_tx(self, on_close: impl Fn(&mut AppState, &mut Tx) + Clone + 'static) -> El {
        let t = theme::current_theme();
        let close_dismiss = on_close.clone();
        let close_escape = on_close.clone();
        let close_btn = el()
            .key(format!("{}-close", self.key))
            .role("button")
            .label("Close Menu")
            .help("Close Menu")
            .px(theme::current_space(tok::space::S1))
            .py(theme::current_space(tok::space::S1))
            .items_center()
            .justify_center()
            .radius(tok::radius::SM)
            .fill(t.control_track)
            .border(1.0, t.card_border)
            .hover(t.hover)
            .press(t.press)
            .on_press(move |s: &mut AppState, tx: &mut Tx| on_close(s, tx))
            .child(
                icon(&icons::CLOSE, 14.0)
                    .key(format!("{}-close-icon", self.key))
                    .color(theme::current_accent(2)),
            );
        let header = row()
            .key(format!("{}-header", self.key))
            .w_full()
            .min_w(0.0)
            .items_center()
            .justify_between()
            .gap(theme::current_space(tok::space::S1))
            .child(
                text(self.title.clone())
                    .key(format!("{}-title", self.key))
                    .grow(1.0)
                    .min_w(0.0)
                    .font(type_::SECTION)
                    .color(t.text_secondary)
                    .truncate(),
            )
            .child(close_btn);
        let mut menu = col()
            .key(self.key)
            .role("menu")
            .label(self.title)
            .anchored_rect(
                [self.position[0], self.position[1], 0.0, 0.0],
                Side::Bottom,
                Align::Start,
                0.0,
            )
            .anchored_margin(WINDOW_MARGIN)
            .w(MENU_WIDTH)
            .max_w_frac(0.95)
            .padding(theme::current_space(tok::space::S2))
            .gap(theme::current_space(tok::space::S1))
            .radius(tok::radius::MD)
            .clip_rounded(tok::radius::MD)
            .fill(t.card)
            .border(1.0, t.card_border)
            .shadow(14.0, 36.0, t.shadow)
            .shadow(2.0, 8.0, t.shadow_soft)
            .modal_tx(true, move |s: &mut AppState, tx: &mut Tx| {
                close_dismiss(s, tx);
            })
            .modal_secondary_repost(true)
            .on_escape(move |s: &mut AppState, tx: &mut Tx| {
                close_escape(s, tx);
            })
            .child(header);
        for entry in self.entries {
            menu = menu.child(entry.into_el());
        }
        menu
    }
}

#[cfg(test)]
#[path = "floating/tests.rs"]
mod tests;
