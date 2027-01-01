//! Bottom-bar notification center panel and corner toast popups.

use emumble_core::NoticeLevel;
use rune::tok::{self, type_};
use rune::{Color, El, Icon, ScrollSpec, col, icon, row, text};

use super::super::theme;
use super::super::{AppState, UiAction};
use super::icons;
use super::widgets::{button, icon_hover_button};

fn level_style(level: NoticeLevel, t: tok::Theme) -> (&'static Icon, Color, &'static str) {
    match level {
        NoticeLevel::Info => (&icons::INFO, t.text_secondary, "INFO"),
        NoticeLevel::Warning => (&icons::WARNING, theme::current_accent(3), "WARN"),
        NoticeLevel::Error => (&icons::ERROR, theme::current_accent(2), "ERROR"),
    }
}

pub(super) fn render_center(s: &AppState) -> Option<El> {
    if !s.notification_center.open {
        return None;
    }
    let t = theme::current_theme();
    let mut actions = row()
        .key("notification-center-actions")
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .flex_wrap();
    if !s.notifications.is_empty() {
        actions = actions.child(button(
            "notification-center-clear",
            "Clear all",
            UiAction::ClearNotifications,
        ));
    }
    actions = actions.child(icon_hover_button(
        "notification-center-close",
        "notification-center-close-icon",
        "Close",
        &icons::CLOSE,
        t.text_secondary,
        UiAction::CloseNotificationCenter,
    ));

    let mut title = row()
        .key("notification-center-title-row")
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .child(
            icon(&icons::BELL, 16.0)
                .key("notification-center-panel-icon")
                .color(theme::current_accent(3)),
        )
        .child(
            text("Notifications")
                .key("notification-center-title")
                .font(type_::SECTION)
                .color(t.text)
                .truncate(),
        );
    if !s.notifications.is_empty() {
        title = title.child(
            text(s.notifications.len().to_string())
                .key("notification-center-count")
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary)
                .shrink_by(0.0),
        );
    }

    let mut list = col()
        .key("notification-center-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(theme::current_space(tok::space::S1))
        .scroll(ScrollSpec::default())
        .selection_group(true);
    if s.notifications.is_empty() {
        list = list.child(
            text("No notifications")
                .key("notification-center-empty")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    } else {
        for (idx, (level, message)) in s.notifications.iter().enumerate().rev() {
            let (glyph, color, prefix) = level_style(*level, t);
            let msg_el = super::context_menu::attach_copyable_selection_menu(
                text(message.clone())
                    .key(format!("notification-center-message-{idx}"))
                    .font(type_::LABEL)
                    .color(t.text)
                    .wrap_anywhere()
                    .selectable(true),
                "Copy Notification",
                message.clone(),
            );
            list = list.child(super::context_menu::attach(
                row()
                    .key(format!("notification-center-item-{idx}"))
                    .w_full()
                    .min_w(0.0)
                    .gap(theme::current_space(tok::space::S2))
                    .items_start()
                    .padding(theme::current_space(tok::space::S2))
                    .radius(tok::radius::SM)
                    .clip_rounded(tok::radius::SM)
                    .fill(t.control_track)
                    .border(1.0, t.card_border)
                    .child(
                        icon(glyph, 14.0)
                            .key(format!("notification-center-item-{idx}-icon"))
                            .color(color),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(prefix).font(type_::MONO_CAPTION.mono()).color(color))
                            .child(msg_el),
                    )
                    .child(icon_hover_button(
                        &format!("notification-center-dismiss-{idx}"),
                        &format!("notification-center-dismiss-{idx}-icon"),
                        "Dismiss",
                        &icons::CLOSE,
                        t.text_secondary,
                        UiAction::DismissNotification(idx),
                    )),
                super::super::ContextTarget::Notification(idx),
            ));
        }
    }

    Some(
        col()
            .key("notification-center-panel")
            .pin(None, None, Some(16.0), Some(64.0))
            .w(360.0)
            .max_w_frac(0.95)
            .h(420.0)
            .max_h_frac(0.7)
            .min_w(0.0)
            .padding(theme::current_space(tok::space::S3))
            .gap(theme::current_space(tok::space::S2))
            .radius(tok::radius::MD)
            .clip_rounded(tok::radius::MD)
            .fill(t.card)
            .border(1.0, t.card_border)
            .shadow(14.0, 36.0, t.shadow)
            .shadow(2.0, 8.0, t.shadow_soft)
            .child(
                row()
                    .key("notification-center-header")
                    .w_full()
                    .min_w(0.0)
                    .gap(theme::current_space(tok::space::S2))
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(title)
                    .child(actions),
            )
            .child(list),
    )
}

pub(super) fn render_toasts(s: &AppState) -> Option<El> {
    if s.notification_center.toasts.is_empty() {
        return None;
    }
    let t = theme::current_theme();
    let mut stack = col()
        .key("notification-toast-stack")
        .pin(None, Some(16.0), Some(16.0), None)
        .w(340.0)
        .max_w_frac(0.95)
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_end();
    for toast in s.notification_center.toasts.iter().rev() {
        let (glyph, color, prefix) = level_style(toast.level, t);
        let id = toast.id;
        stack = stack.child(super::context_menu::attach(
            row()
                .key(format!("notification-toast-{id}"))
                .w_full()
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S2))
                .items_start()
                .padding(theme::current_space(tok::space::S2))
                .radius(tok::radius::MD)
                .clip_rounded(tok::radius::MD)
                .fill(t.card)
                .border(1.0, color)
                .shadow(12.0, 28.0, t.shadow)
                .shadow(2.0, 8.0, t.shadow_soft)
                .child(
                    icon(glyph, 16.0)
                        .key(format!("notification-toast-{id}-icon"))
                        .color(color),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(prefix).font(type_::MONO_CAPTION.mono()).color(color))
                        .child(
                            text(toast.message.clone())
                                .key(format!("notification-toast-message-{id}"))
                                .font(type_::LABEL)
                                .color(t.text)
                                .wrap_anywhere(),
                        ),
                )
                .child(icon_hover_button(
                    &format!("notification-toast-{id}-dismiss"),
                    &format!("notification-toast-{id}-dismiss-icon"),
                    "Dismiss",
                    &icons::CLOSE,
                    t.text_secondary,
                    UiAction::DismissToast(id),
                )),
            super::super::ContextTarget::Toast(id),
        ));
    }
    Some(stack)
}
