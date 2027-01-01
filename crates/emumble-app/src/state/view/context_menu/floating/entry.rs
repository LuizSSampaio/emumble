//! Data-driven entry types and row rendering for floating context menus.

use rune::tok::{self, type_};
use rune::{Color, El, Icon, Tx, el, icon, spacer, text};

use super::super::super::super::{AppState, UiAction, theme};
use super::super::super::icons;
use super::super::super::widgets::line;

pub(crate) type MenuPressFn = Box<dyn Fn(&mut AppState, &mut Tx)>;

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
    Item {
        key: String,
        label: String,
        glyph: &'static Icon,
        color: Color,
        enabled: bool,
        checked: bool,
        shortcut: Option<String>,
        on_press: Option<MenuPressFn>,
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

    /// Runs `on_press` with `&mut Tx` and closes the active app context menu afterward.
    pub fn action_tx(
        key: impl Into<String>,
        label: impl Into<String>,
        glyph: &'static Icon,
        color: Color,
        on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    ) -> Self {
        Self::item(
            key,
            label,
            glyph,
            color,
            true,
            false,
            None,
            Some(move |s: &mut AppState, tx: &mut Tx| {
                on_press(s, tx);
                s.dispatch(UiAction::CloseContextMenu);
            }),
        )
    }

    /// Copies plain text straight to the clipboard via `Tx::copy` and closes the menu.
    pub fn copy_text(
        key: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        let value = value.into();
        Self::action_tx(
            key,
            label,
            &icons::COPY,
            theme::current_accent(0),
            move |_s, tx| {
                tx.copy(value.clone());
            },
        )
    }

    /// Opens an external link via `Tx::open_url` and closes the menu.
    pub fn open_url(
        key: impl Into<String>,
        label: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        let url = url.into();
        Self::action_tx(
            key,
            label,
            &icons::EXTERNAL_LINK,
            theme::current_accent(0),
            move |_s, tx| {
                let _ = tx.open_url(&url);
            },
        )
    }

    /// General menu item supporting disabled state, checkmarks, shortcuts, and custom handlers.
    #[allow(clippy::too_many_arguments)]
    pub fn item(
        key: impl Into<String>,
        label: impl Into<String>,
        glyph: &'static Icon,
        color: Color,
        enabled: bool,
        checked: bool,
        shortcut: Option<String>,
        on_press: Option<impl Fn(&mut AppState, &mut Tx) + 'static>,
    ) -> Self {
        Self::Item {
            key: key.into(),
            label: label.into(),
            glyph,
            color,
            enabled,
            checked,
            shortcut,
            on_press: on_press.map(|f| Box::new(f) as MenuPressFn),
        }
    }

    pub fn custom(el: El) -> Self {
        Self::Custom(el)
    }

    pub fn divider(key: impl Into<String>) -> Self {
        Self::Divider(key.into())
    }

    pub(super) fn into_el(self) -> El {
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
            } => render_item(
                key,
                label,
                glyph,
                color,
                true,
                false,
                None,
                Some(Box::new(move |s: &mut AppState, _tx: &mut Tx| {
                    s.dispatch(action.clone());
                    s.dispatch(UiAction::CloseContextMenu);
                })),
            ),
            Self::Item {
                key,
                label,
                glyph,
                color,
                enabled,
                checked,
                shortcut,
                on_press,
            } => render_item(
                key, label, glyph, color, enabled, checked, shortcut, on_press,
            ),
            Self::Custom(el) => el,
            Self::Divider(key) => el()
                .key(key)
                .w_full()
                .h(1.0)
                .fill(theme::current_theme().card_border),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_item(
    key: String,
    label: String,
    glyph: &'static Icon,
    color: Color,
    enabled: bool,
    checked: bool,
    shortcut: Option<String>,
    on_press: Option<MenuPressFn>,
) -> El {
    let t = theme::current_theme();
    let active = enabled && on_press.is_some();
    let disabled_text = crate::state::view::widgets::disabled::text();
    let icon_color = if active { color } else { disabled_text };
    let text_color = if active { t.text } else { disabled_text };
    let fill = if active {
        t.control_track
    } else {
        crate::state::view::widgets::disabled::fill()
    };
    let border = if active {
        t.card_border
    } else {
        crate::state::view::widgets::disabled::border()
    };
    let mut item = el()
        .key(key.clone())
        .role("menuitem")
        .label(label.clone())
        .w_full()
        .min_w(0.0)
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .child(
            icon(glyph, 14.0)
                .key(format!("{key}-icon"))
                .color(icon_color)
                .shrink_by(0.0),
        )
        .child(
            text(label)
                .grow(1.0)
                .min_w(0.0)
                .font(type_::LABEL)
                .color(text_color)
                .truncate(),
        );
    if checked || shortcut.is_some() {
        item = item.child(spacer());
    }
    if checked {
        item = item.child(
            icon(&icons::CHECK, 12.0)
                .key(format!("{key}-check"))
                .color(theme::current_accent(4))
                .shrink_by(0.0),
        );
    }
    if let Some(hint) = shortcut {
        item = item.child(
            text(hint)
                .key(format!("{key}-shortcut"))
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary)
                .shrink_by(0.0),
        );
    }
    if let Some(handler) = on_press.filter(|_| enabled) {
        item = item
            .hover(t.hover)
            .press(t.press)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                handler(s, tx);
            });
    } else {
        item = item.disabled(true).grayscale(1.0).opacity(0.62);
    }
    item
}
