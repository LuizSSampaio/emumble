//! Shared controls, section cards, and search filtering for the Settings popup.

use std::cell::Cell;

use emumble_core::AppSettingsSnapshot;
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};

/// Case-insensitive multi-term filter over setting labels, descriptions, and keywords.
#[derive(Clone)]
pub(crate) struct Filter {
    terms: Vec<String>,
    matched: Cell<usize>,
}

impl Filter {
    pub(crate) fn new(query: &str) -> Self {
        Self {
            terms: query
                .split_whitespace()
                .map(|term| term.to_lowercase())
                .collect(),
            matched: Cell::new(0),
        }
    }

    pub(crate) fn match_all() -> Self {
        Self {
            terms: Vec::new(),
            matched: Cell::new(0),
        }
    }

    pub(crate) fn for_page(&self) -> Self {
        Self {
            terms: self.terms.clone(),
            matched: Cell::new(0),
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        !self.terms.is_empty()
    }

    pub(crate) fn matched_count(&self) -> usize {
        self.matched.get()
    }

    pub(crate) fn record_match(&self) {
        self.matched.set(self.matched.get() + 1);
    }

    pub(crate) fn matches(&self, parts: &[&str]) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        let haystack = parts.join(" ").to_lowercase();
        self.terms.iter().all(|term| haystack.contains(term))
    }
}

pub(crate) fn space(standard: f32) -> f32 {
    theme::current_space(standard)
}

pub(crate) fn section(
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
        .min_w(0.0)
        .padding(space(tok::space::S3))
        .gap(space(tok::space::S1))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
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

pub(crate) fn setting_row(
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
    filter.record_match();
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
                .color(t.text)
                .truncate(),
        );
    if !description.is_empty() {
        info = info.child(
            text(description.to_owned())
                .key(format!("{key}-description"))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    }
    Some(
        row()
            .key(key)
            .w_full()
            .min_w(0.0)
            .gap(space(tok::space::S2))
            .items_center()
            .justify_between()
            .flex_wrap()
            .px(space(tok::space::S1))
            .py(space(tok::space::S2))
            .child(info)
            .child(control),
    )
}

pub(crate) fn choice_button(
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
        .min_w(0.0)
        .px(space(tok::space::S3))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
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

pub(crate) fn update_choice(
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

pub(crate) fn update_button(key: &str, label: &str, next: AppSettingsSnapshot) -> El {
    update_choice(key, label, false, next)
}

pub(crate) fn primary_button(key: &str, label: &str, action: UiAction) -> El {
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

pub(crate) fn secondary_button(key: &str, label: &str, action: UiAction) -> El {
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

pub(crate) fn toggle_control(key: &str, label: &str, on: bool, next: AppSettingsSnapshot) -> El {
    toggle_control_action(
        key,
        label,
        on,
        UiAction::UpdateSettingsDraft(Box::new(next)),
    )
}

pub(crate) fn toggle_control_action(key: &str, label: &str, on: bool, action: UiAction) -> El {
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
            s.dispatch(action.clone());
        })
        .child(
            text(if on { "On" } else { "Off" })
                .font(type_::LABEL)
                .color(if on { accent } else { t.text_secondary }),
        )
}

pub(crate) fn value_text(key: &str, value: String) -> El {
    text(value)
        .key(key.to_owned())
        .font(type_::MONO_CAPTION.mono())
        .color(theme::current_theme().text)
}
