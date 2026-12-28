//! Reusable floating context-menu surface and its data-driven entries.

use rune::tok::{self, type_};
use rune::{Align, Color, El, Icon, Side, col, el, row, text};

use super::super::super::{AppState, UiAction, theme};
use super::super::icons;
use super::super::widgets::{icon_button, icon_hover_button, line};

const MENU_WIDTH: f32 = 246.0;
const WINDOW_MARGIN: f32 = 8.0;

/// One entry in a floating context menu, independent of the menu's owning domain.
pub(crate) enum ContextMenuEntry {
    Header {
        key: String,
        label: String,
        secondary: bool,
    },
    Action {
        key: String,
        label: String,
        glyph: &'static Icon,
        color: Color,
        action: UiAction,
    },
    Custom(El),
    Divider(String),
}

impl ContextMenuEntry {
    pub fn header(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Header {
            key: key.into(),
            label: label.into(),
            secondary: false,
        }
    }

    pub fn secondary(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Header {
            key: key.into(),
            label: label.into(),
            secondary: true,
        }
    }

    pub fn action(
        key: impl Into<String>,
        label: impl Into<String>,
        glyph: &'static Icon,
        color: Color,
        action: UiAction,
    ) -> Self {
        Self::Action {
            key: key.into(),
            label: label.into(),
            glyph,
            color,
            action,
        }
    }

    pub fn custom(el: El) -> Self {
        Self::Custom(el)
    }

    pub fn divider(key: impl Into<String>) -> Self {
        Self::Divider(key.into())
    }

    fn into_el(self) -> El {
        match self {
            Self::Header {
                key,
                label,
                secondary,
            } => line(&key, label, secondary),
            Self::Action {
                key,
                label,
                glyph,
                color,
                action,
            } => icon_button(&key, &format!("{key}-icon"), label, glyph, color, action).w_full(),
            Self::Custom(el) => el,
            Self::Divider(key) => el()
                .key(key)
                .w_full()
                .h(1.0)
                .fill(theme::current_theme().card_border),
        }
    }
}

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
        let t = theme::current_theme();
        let close_for_dismiss = close_action.clone();
        let close_for_escape = close_action.clone();
        let header = row()
            .key(format!("{}-header", self.key))
            .w_full()
            .items_center()
            .justify_between()
            .gap(theme::current_space(tok::space::S1))
            .child(
                text(self.title.clone())
                    .key(format!("{}-title", self.key))
                    .font(type_::SECTION)
                    .color(t.text_secondary),
            )
            .child(icon_hover_button(
                &format!("{}-close", self.key),
                &format!("{}-close-icon", self.key),
                "Close Menu",
                &icons::CLOSE,
                theme::current_accent(2),
                close_action,
            ));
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
            .fill(t.card)
            .border(1.0, t.card_border)
            .shadow(14.0, 36.0, t.shadow)
            .shadow(2.0, 8.0, t.shadow_soft)
            .modal(true, move |s: &mut AppState| {
                s.dispatch(close_for_dismiss.clone());
            })
            .on_escape(move |s: &mut AppState, _tx| {
                s.dispatch(close_for_escape.clone());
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
