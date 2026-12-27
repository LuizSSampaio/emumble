//! Chat composer with send/recall actions and server max-message-length warning.

use super::super::super::theme;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::models::message_length_status;
use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::{icon_action, icon_button, line};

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
            text(if s.chat.composer.is_empty() {
                "Type a message...".to_owned()
            } else {
                s.chat.composer.clone()
            })
            .key("chat-composer-text")
            .grow(1.0)
            .font(type_::BODY)
            .color(t.text),
        )
        .child(icon_action(
            "chat-recall-older",
            "chat-recall-older-icon",
            &icons::ARROW_UP,
            t.text_secondary,
            UiAction::RecallOlder,
        ))
        .child(icon_action(
            "chat-recall-newer",
            "chat-recall-newer-icon",
            &icons::ARROW_DOWN,
            t.text_secondary,
            UiAction::RecallNewer,
        ))
        .child(icon_button(
            "chat-send-button",
            "chat-send-button-icon",
            "Send",
            &icons::SEND,
            theme::current_accent(4),
            UiAction::SendChat,
        ));

    if let Some(limit) = max_length.filter(|&limit| limit > 0) {
        composer = composer.child(line(
            "chat-length-warning",
            format!(
                "{used}/{limit} characters{}",
                if too_long { " — over limit" } else { "" }
            ),
            !too_long,
        ));
    }
    composer
}
