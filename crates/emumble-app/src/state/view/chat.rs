//! Chat tabs, rich-text log, interactive VDO.ninja stream cards, and composer.

use super::super::theme;
mod cards;
mod composer;
mod composer_controls;
mod emoji;
mod images;
mod messages;
mod selection;

pub(super) fn init_images(waker: rune::Waker) {
    images::init(waker);
}

pub(super) fn viewer_image_with_bytes(src: &str) -> Option<(rune::Image, std::sync::Arc<[u8]>)> {
    images::viewer_image_with_bytes(src)
}

pub(super) use composer_controls::handle_image_paste;

use emumble_core::SanitizedTextMessage;
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use super::super::models::messages_for_tab;
use super::super::{AppState, ChatTab, ContextTarget, UiAction};
use super::icons;
use super::widgets::badge;

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let mut panel = col()
        .key("chat-panel")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .padding(theme::current_space(tok::space::S3))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(
                    icon(&icons::CHAT, 14.0)
                        .key("chat-title-icon")
                        .color(theme::current_accent(4)),
                )
                .child(
                    text("Chat")
                        .key("chat-title")
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                ),
        )
        .child(render_tabs(s));

    if let Some(strip) = cards::live_stream_strip(s) {
        panel = panel.child(strip);
    }
    panel = panel.child(render_message_list(s));
    for stream in cards::current_channel_streams(s) {
        panel = panel.child(cards::render_stream_card(s, stream));
    }
    panel.child(composer::render_composer(s))
}

fn render_tabs(s: &AppState) -> El {
    let t = theme::current_theme();
    let mut tabs = row()
        .key("chat-tabs")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .flex_wrap();
    for tab in s.available_chat_tabs() {
        let label = tab_label(s, &tab);
        let unread = s.chat.unread_for(&tab);
        let tab_for_press = tab.clone();
        let key = tab_key(&tab);
        let active = s.chat.active_tab == tab;
        let (tab_glyph, tab_color) = match &tab {
            ChatTab::Channel(_) => (&icons::CHAT, theme::current_accent(4)),
            ChatTab::Server => (&icons::GLOBE, theme::current_accent(0)),
            ChatTab::Private(_) => (&icons::USER, theme::current_accent(1)),
        };
        let tab_for_menu = tab.clone();
        let mut chip = super::context_menu::attach(
            row()
                .key(format!("chat-tab-{key}"))
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .padding(theme::current_space(tok::space::S1))
                .radius(tok::radius::SM)
                .clip_rounded(tok::radius::SM)
                .fill(if active { t.control_track } else { t.card })
                .border(
                    1.0,
                    if active {
                        theme::current_accent(4)
                    } else {
                        t.card_border
                    },
                )
                .child(
                    icon(tab_glyph, 12.0)
                        .key(format!("chat-tab-{key}-icon"))
                        .color(tab_color),
                )
                .child(text(label).font(type_::LABEL).color(t.text).truncate())
                .on_press(move |s: &mut AppState| {
                    s.dispatch(UiAction::SwitchChatTab(tab_for_press.clone()));
                }),
            ContextTarget::ChatTab(tab_for_menu),
        );
        if unread > 0 {
            chip = chip.child(badge(
                &format!("chat-unread-{key}"),
                format!("{unread}"),
                theme::current_accent(2),
                t.card,
            ));
        }
        tabs = tabs.child(chip);
    }
    tabs
}

fn render_message_list(s: &AppState) -> El {
    let t = theme::current_theme();
    let mut messages = super::context_menu::attach(
        col()
            .key("chat-messages")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .gap(theme::current_space(tok::space::S1))
            .scroll(rune::ScrollSpec::stick_bottom())
            .selection_group(true)
            .selection_copy(selection::copy_message_text),
        ContextTarget::ChatArea,
    )
    .child(
        text(format!("Conversation: {}", s.chat.active_tab.label()))
            .key("chat-active-tab")
            .font(type_::SECTION)
            .color(t.text_secondary),
    );
    let active_tab = s.chat.active_tab.clone();
    let scoped: Vec<&SanitizedTextMessage> = messages_for_tab(s.chat_messages.iter(), &active_tab);
    if scoped.is_empty() {
        messages = messages.child(
            text("No messages in this conversation")
                .key("chat-empty")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    } else {
        for (idx, msg) in scoped.iter().enumerate() {
            messages = messages.child(messages::render_message(s, msg, idx));
        }
    }
    messages
}

fn tab_label(s: &AppState, tab: &ChatTab) -> String {
    match tab {
        ChatTab::Channel(id) => s
            .channels
            .get(id)
            .map(|ch| format!("Channel: {}", ch.name))
            .unwrap_or_else(|| tab.label()),
        ChatTab::Server => "Server Messages".to_owned(),
        ChatTab::Private(session) => s
            .users
            .get(session)
            .map(|user| format!("DM: {}", user.name))
            .unwrap_or_else(|| tab.label()),
    }
}

fn tab_key(tab: &ChatTab) -> String {
    match tab {
        ChatTab::Channel(id) => format!("channel-{id}"),
        ChatTab::Server => "server".to_owned(),
        ChatTab::Private(session) => format!("private-{session}"),
    }
}
