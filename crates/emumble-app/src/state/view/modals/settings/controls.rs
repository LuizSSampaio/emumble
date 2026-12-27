//! Shared controls, section cards, and search filtering for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};

/// Case-insensitive multi-term filter over setting labels, descriptions, and keywords.
pub(super) struct Filter {
    terms: Vec<String>,
}

impl Filter {
    pub(super) fn new(query: &str) -> Self {
        Self {
            terms: query
                .split_whitespace()
                .map(|term| term.to_lowercase())
                .collect(),
        }
    }

    pub(super) fn is_active(&self) -> bool {
        !self.terms.is_empty()
    }

    pub(super) fn matches(&self, parts: &[&str]) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        let haystack = parts.join(" ").to_lowercase();
        self.terms.iter().all(|term| haystack.contains(term))
    }
}

pub(super) fn space(standard: f32) -> f32 {
    theme::current_space(standard)
}

pub(super) fn section(
    key: &str,
    title: &str,
    rows: impl IntoIterator<Item = Option<El>>,
) -> Option<El> {
    let visible: Vec<El> = rows.into_iter().flatten().collect();
    if visible.is_empty() {
        return None;
    }
    let t = theme::current_theme();
    let mut card = col()
        .key(key)
        .w_full()
        .padding(space(tok::space::S3))
        .gap(space(tok::space::S1))
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text(title.to_owned())
                .key(format!("{key}-title"))
                .font(type_::SECTION)
                .color(t.text_secondary),
        );
    for (idx, item) in visible.into_iter().enumerate() {
        if idx > 0 {
            card = card.child(
                el().key(format!("{key}-divider-{idx}"))
                    .w_full()
                    .h(1.0)
                    .fill(t.separator)
                    .a11y_hidden(),
            );
        }
        card = card.child(item);
    }
    Some(card)
}

pub(super) fn setting_row(
    key: &str,
    filter: &Filter,
    label: &str,
    description: &str,
    keywords: &[&str],
    control: El,
) -> Option<El> {
    let mut haystack: Vec<&str> = Vec::with_capacity(keywords.len() + 2);
    haystack.push(label);
    haystack.push(description);
    haystack.extend_from_slice(keywords);
    if !filter.matches(&haystack) {
        return None;
    }
    let t = theme::current_theme();
    let mut info = col()
        .key(format!("{key}-info"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label.to_owned())
                .key(format!("{key}-label"))
                .font(type_::LABEL)
                .color(t.text),
        );
    if !description.is_empty() {
        info = info.child(
            text(description.to_owned())
                .key(format!("{key}-description"))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap(),
        );
    }
    Some(
        row()
            .key(key)
            .w_full()
            .gap(space(tok::space::S2))
            .items_center()
            .justify_between()
            .px(space(tok::space::S1))
            .py(space(tok::space::S2))
            .child(info)
            .child(control),
    )
}

pub(super) fn choice_button(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let label = label.into();
    el().key(key.to_owned())
        .role("button")
        .label(label.clone())
        .px(space(tok::space::S3))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(if selected { accent } else { t.control_track })
        .border(1.0, if selected { accent } else { t.card_border })
        .hover(if selected { accent } else { t.hover })
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if selected { Color::WHITE } else { t.text }),
        )
}

pub(super) fn update_choice(
    key: &str,
    label: &str,
    selected: bool,
    next: AppSettingsSnapshot,
) -> El {
    choice_button(
        key,
        label,
        selected,
        UiAction::UpdateSettingsDraft(Box::new(next)),
    )
}

pub(super) fn update_button(key: &str, label: &str, next: AppSettingsSnapshot) -> El {
    update_choice(key, label, false, next)
}

pub(super) fn primary_button(key: &str, label: &str, action: UiAction) -> El {
    let accent = theme::current_accent(4);
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .px(space(tok::space::S6))
        .py(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(accent)
        .border(1.0, accent)
        .hover(accent)
        .press(accent)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(Color::WHITE),
        )
}

pub(super) fn secondary_button(key: &str, label: &str, action: UiAction) -> El {
    let t = theme::current_theme();
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .px(space(tok::space::S3))
        .py(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(text(label.to_owned()).font(type_::LABEL).color(t.text))
}

pub(super) fn toggle_control(key: &str, label: &str, on: bool, next: AppSettingsSnapshot) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    el().key(key.to_owned())
        .role("switch")
        .label(format!("{label}: {}", if on { "On" } else { "Off" }))
        .checked(on)
        .focusable(true)
        .px(space(tok::space::S2))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(if on {
            accent.alpha(0.22)
        } else {
            t.control_off
        })
        .border(1.0, if on { accent } else { t.card_border })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::UpdateSettingsDraft(Box::new(next.clone())));
        })
        .child(
            text(if on { "On" } else { "Off" })
                .font(type_::LABEL)
                .color(if on { accent } else { t.text_secondary }),
        )
}

pub(super) fn value_text(key: &str, value: String) -> El {
    text(value)
        .key(key.to_owned())
        .font(type_::MONO_CAPTION.mono())
        .color(theme::current_theme().text)
}
